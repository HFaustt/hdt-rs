use crate::config::data_dir;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtKind {
    Tile,     // horizontal bar PNG (tiles/<id>.png)
    Portrait, // 256x card art JPG (256x/<id>.jpg)
}

pub struct ArtReady {
    pub kind: ArtKind,
    pub card_id: String,
    pub path: PathBuf,
}

struct ArtRequest {
    kind: ArtKind,
    card_id: String,
}

pub struct ArtCache {
    root: PathBuf,
    req_tx: Sender<ArtRequest>,
    res_rx: Receiver<ArtReady>,
    in_flight: HashSet<(ArtKind, String)>,
    missing: HashSet<(ArtKind, String)>,
    resolved: HashMap<(ArtKind, String), PathBuf>,
}

impl ArtCache {
    pub fn new() -> Self {
        let root = data_dir().join("art");
        let _ = fs::create_dir_all(root.join("tiles"));
        let _ = fs::create_dir_all(root.join("portraits"));

        let (req_tx, req_rx) = mpsc::channel::<ArtRequest>();
        let (res_tx, res_rx) = mpsc::channel::<ArtReady>();
        let worker_root = root.clone();

        // Single background fetcher keeps network usage polite and avoids thread storms
        thread::spawn(move || {
            for req in req_rx {
                let path = local_path(&worker_root, req.kind, &req.card_id);
                if path.exists() {
                    let _ = res_tx.send(ArtReady {
                        kind: req.kind,
                        card_id: req.card_id,
                        path,
                    });
                    continue;
                }
                if download_art(req.kind, &req.card_id, &path).is_ok() {
                    let _ = res_tx.send(ArtReady {
                        kind: req.kind,
                        card_id: req.card_id,
                        path,
                    });
                }
            }
        });

        Self {
            root,
            req_tx,
            res_rx,
            in_flight: HashSet::new(),
            missing: HashSet::new(),
            resolved: HashMap::new(),
        }
    }

    /// Returns the cached local path if already on disk, or queues a background fetch.
    pub fn get_or_fetch(&mut self, kind: ArtKind, card_id: &str) -> Option<PathBuf> {
        if card_id.is_empty() {
            return None;
        }
        let key = (kind, card_id.to_string());
        if let Some(p) = self.resolved.get(&key) {
            return Some(p.clone());
        }
        let path = local_path(&self.root, kind, card_id);
        if path.exists() {
            self.resolved.insert(key, path.clone());
            return Some(path);
        }
        if self.missing.contains(&key) || self.in_flight.contains(&key) {
            return None;
        }
        self.in_flight.insert(key);
        let _ = self.req_tx.send(ArtRequest {
            kind,
            card_id: card_id.to_string(),
        });
        None
    }

    /// Drains newly downloaded art paths. Returns true if at least one new image arrived.
    pub fn poll_ready(&mut self) -> bool {
        let mut any = false;
        while let Ok(ready) = self.res_rx.try_recv() {
            let key = (ready.kind, ready.card_id);
            self.in_flight.remove(&key);
            self.resolved.insert(key, ready.path);
            any = true;
        }
        any
    }
}

fn sanitize_id(card_id: &str) -> String {
    card_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn local_path(root: &PathBuf, kind: ArtKind, card_id: &str) -> PathBuf {
    let clean = sanitize_id(card_id);
    match kind {
        ArtKind::Tile => root.join("tiles").join(format!("{clean}.png")),
        ArtKind::Portrait => root.join("portraits").join(format!("{clean}.jpg")),
    }
}

fn download_art(kind: ArtKind, card_id: &str, dest: &PathBuf) -> Result<(), String> {
    let base_id = card_id.strip_suffix("_G").unwrap_or(card_id);
    let candidates: Vec<String> = match kind {
        ArtKind::Tile => {
            if base_id != card_id {
                vec![
                    format!("https://art.hearthstonejson.com/v1/tiles/{card_id}.png"),
                    format!("https://art.hearthstonejson.com/v1/tiles/{base_id}.png"),
                ]
            } else {
                vec![format!(
                    "https://art.hearthstonejson.com/v1/tiles/{card_id}.png"
                )]
            }
        }
        ArtKind::Portrait => {
            if base_id != card_id {
                vec![
                    format!("https://art.hearthstonejson.com/v1/256x/{card_id}.jpg"),
                    format!("https://art.hearthstonejson.com/v1/256x/{base_id}.jpg"),
                ]
            } else {
                vec![format!(
                    "https://art.hearthstonejson.com/v1/256x/{card_id}.jpg"
                )]
            }
        }
    };

    let mut last_err = String::new();
    for url in candidates {
        match ureq::get(&url).call() {
            Ok(mut resp) => {
                let mut bytes = Vec::with_capacity(32 * 1024);
                if resp
                    .body_mut()
                    .as_reader()
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && bytes.len() > 256
                {
                    let tmp = dest.with_extension("tmp");
                    if fs::write(&tmp, &bytes).is_ok() && fs::rename(&tmp, dest).is_ok() {
                        return Ok(());
                    }
                    let _ = fs::remove_file(&tmp);
                }
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }
    Err(if last_err.is_empty() {
        format!("art not found for {card_id}")
    } else {
        last_err
    })
}
