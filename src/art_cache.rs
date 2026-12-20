use crate::config::data_dir;
use std::collections::VecDeque;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtKind {
    Tile,     // horizontal bar PNG (tiles/<id>.png)
    Portrait, // 256x card art JPG (256x/<id>.jpg)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtPriority {
    /// Hover popups, hero portraits, live opponent board.
    High,
    /// Minion pool browser cards / background preloading.
    Bulk,
}

#[derive(Debug)]
pub enum ArtOutcome {
    Ready(PathBuf),
    /// Permanent miss (404 / invalid image) — do not retry this session.
    NotFound,
    /// Transient failure (timeout / offline) — may retry later.
    RetryableError,
}

pub struct ArtEvent {
    pub kind: ArtKind,
    pub card_id: String,
    pub outcome: ArtOutcome,
}

struct ArtRequest {
    kind: ArtKind,
    card_id: String,
}

#[derive(Default)]
struct ArtQueues {
    high: VecDeque<ArtRequest>,
    bulk: VecDeque<ArtRequest>,
    closed: bool,
}

pub struct ArtCache {
    root: PathBuf,
    queues: Arc<(Mutex<ArtQueues>, Condvar)>,
    res_rx: Receiver<ArtEvent>,
    in_flight: std::collections::HashSet<(ArtKind, String)>,
    missing: std::collections::HashSet<(ArtKind, String)>,
    retries: std::collections::HashMap<(ArtKind, String), u8>,
    resolved: std::collections::HashMap<(ArtKind, String), PathBuf>,
}

const MAX_RETRIES: u8 = 2;

impl ArtCache {
    pub fn new() -> Self {
        let root = data_dir().join("art");
        let _ = fs::create_dir_all(root.join("tiles"));
        let _ = fs::create_dir_all(root.join("portraits"));

        let queues = Arc::new((Mutex::new(ArtQueues::default()), Condvar::new()));
        let (res_tx, res_rx) = mpsc::channel::<ArtEvent>();
        let worker_queues = Arc::clone(&queues);
        let worker_root = root.clone();

        thread::spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(10)))
                .timeout_connect(Some(Duration::from_secs(5)))
                .build()
                .into();

            loop {
                let req = {
                    let (lock, cv) = &*worker_queues;
                    let mut q = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    while q.high.is_empty() && q.bulk.is_empty() && !q.closed {
                        q = match cv.wait(q) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    if let Some(r) = q.high.pop_front() {
                        r
                    } else if let Some(r) = q.bulk.pop_front() {
                        r
                    } else if q.closed {
                        break;
                    } else {
                        continue;
                    }
                };
                process_request(&agent, &worker_root, req, &res_tx);
            }
        });

        Self {
            root,
            queues,
            res_rx,
            in_flight: std::collections::HashSet::new(),
            missing: std::collections::HashSet::new(),
            retries: std::collections::HashMap::new(),
            resolved: std::collections::HashMap::new(),
        }
    }

    /// Returns the cached local path if already on disk, or queues a background fetch.
    pub fn get_or_fetch_with_priority(
        &mut self,
        kind: ArtKind,
        card_id: &str,
        priority: ArtPriority,
    ) -> Option<PathBuf> {
        let clean = sanitize_id(card_id);
        if clean.is_empty() {
            return None;
        }
        let key = (kind, clean.clone());
        if let Some(p) = self.resolved.get(&key) {
            return Some(p.clone());
        }
        let path = local_path(&self.root, kind, &clean);
        if path.exists() {
            self.resolved.insert(key, path.clone());
            return Some(path);
        }
        if self.missing.contains(&key) || self.in_flight.contains(&key) {
            return None;
        }
        self.in_flight.insert(key);

        let (lock, cv) = &*self.queues;
        if let Ok(mut q) = lock.lock() {
            let req = ArtRequest {
                kind,
                card_id: clean,
            };
            match priority {
                ArtPriority::High => q.high.push_back(req),
                ArtPriority::Bulk => q.bulk.push_back(req),
            }
            cv.notify_one();
        }
        None
    }

    /// Drains newly completed fetches. Returns `(high_prio_ready, any_ready)` so the UI
    /// can refresh immediately for urgent art or debounce bulk pool-grid updates.
    pub fn poll_ready(&mut self) -> bool {
        let mut any_ready = false;
        while let Ok(ev) = self.res_rx.try_recv() {
            let key = (ev.kind, ev.card_id);
            self.in_flight.remove(&key);
            match ev.outcome {
                ArtOutcome::Ready(path) => {
                    self.retries.remove(&key);
                    self.missing.remove(&key);
                    self.resolved.insert(key, path);
                    any_ready = true;
                }
                ArtOutcome::NotFound => {
                    self.retries.remove(&key);
                    self.missing.insert(key);
                }
                ArtOutcome::RetryableError => {
                    let count = self.retries.entry(key.clone()).or_insert(0);
                    *count += 1;
                    if *count >= MAX_RETRIES {
                        self.missing.insert(key);
                    }
                }
            }
        }
        any_ready
    }
}

impl Drop for ArtCache {
    fn drop(&mut self) {
        let (lock, cv) = &*self.queues;
        if let Ok(mut q) = lock.lock() {
            q.closed = true;
            cv.notify_all();
        }
    }
}

fn process_request(agent: &ureq::Agent, root: &PathBuf, req: ArtRequest, res_tx: &Sender<ArtEvent>) {
    let path = local_path(root, req.kind, &req.card_id);
    if path.exists() {
        let _ = res_tx.send(ArtEvent {
            kind: req.kind,
            card_id: req.card_id,
            outcome: ArtOutcome::Ready(path),
        });
        return;
    }
    let outcome = match download_art(agent, req.kind, &req.card_id, &path) {
        Ok(()) => ArtOutcome::Ready(path),
        Err(DownloadErr::NotFound) => ArtOutcome::NotFound,
        Err(DownloadErr::Retryable) => ArtOutcome::RetryableError,
    };
    let _ = res_tx.send(ArtEvent {
        kind: req.kind,
        card_id: req.card_id,
        outcome,
    });
}

enum DownloadErr {
    NotFound,
    Retryable,
}

fn sanitize_id(card_id: &str) -> String {
    card_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn local_path(root: &PathBuf, kind: ArtKind, clean_id: &str) -> PathBuf {
    match kind {
        ArtKind::Tile => root.join("tiles").join(format!("{clean_id}.png")),
        ArtKind::Portrait => root.join("portraits").join(format!("{clean_id}.jpg")),
    }
}

fn is_valid_image_bytes(kind: ArtKind, bytes: &[u8]) -> bool {
    if bytes.len() <= 256 {
        return false;
    }
    match kind {
        ArtKind::Tile => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        ArtKind::Portrait => bytes.starts_with(b"\xFF\xD8\xFF") || bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
    }
}

fn download_art(
    agent: &ureq::Agent,
    kind: ArtKind,
    clean_id: &str,
    dest: &PathBuf,
) -> Result<(), DownloadErr> {
    let base_id = clean_id.strip_suffix("_G").unwrap_or(clean_id);
    let candidates: Vec<String> = match kind {
        ArtKind::Tile => {
            if base_id != clean_id {
                vec![
                    format!("https://art.hearthstonejson.com/v1/tiles/{clean_id}.png"),
                    format!("https://art.hearthstonejson.com/v1/tiles/{base_id}.png"),
                ]
            } else {
                vec![format!(
                    "https://art.hearthstonejson.com/v1/tiles/{clean_id}.png"
                )]
            }
        }
        ArtKind::Portrait => {
            if base_id != clean_id {
                vec![
                    format!("https://art.hearthstonejson.com/v1/256x/{clean_id}.jpg"),
                    format!("https://art.hearthstonejson.com/v1/256x/{base_id}.jpg"),
                ]
            } else {
                vec![format!(
                    "https://art.hearthstonejson.com/v1/256x/{clean_id}.jpg"
                )]
            }
        }
    };

    let mut saw_retryable = false;
    for url in candidates {
        match agent.get(&url).call() {
            Ok(mut resp) => {
                let mut bytes = Vec::with_capacity(32 * 1024);
                if resp
                    .body_mut()
                    .as_reader()
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && is_valid_image_bytes(kind, &bytes)
                {
                    let pid = std::process::id();
                    let tmp = dest.with_extension(format!("tmp.{pid}"));
                    if fs::write(&tmp, &bytes).is_ok() && fs::rename(&tmp, dest).is_ok() {
                        return Ok(());
                    }
                    let _ = fs::remove_file(&tmp);
                    saw_retryable = true;
                }
            }
            Err(ureq::Error::StatusCode(404)) | Err(ureq::Error::StatusCode(410)) => {}
            Err(_) => {
                saw_retryable = true;
            }
        }
    }
    if saw_retryable {
        Err(DownloadErr::Retryable)
    } else {
        Err(DownloadErr::NotFound)
    }
}
