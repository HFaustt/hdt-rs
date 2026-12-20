use crate::card_defs::CardDb;
use crate::history::MatchHistory;
use crate::state::GameTracker;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Tails the newest Hearthstone session log directory and feeds new lines to `GameTracker`.
pub struct LogTailer {
    logs_root: PathBuf,
    current_session_dir: Option<PathBuf>,
    power_offset: u64,
    loading_offset: u64,
}

impl LogTailer {
    pub fn new(logs_root: PathBuf) -> Self {
        Self {
            logs_root,
            current_session_dir: None,
            power_offset: 0,
            loading_offset: 0,
        }
    }

    pub fn poll(
        &mut self,
        tracker: &mut GameTracker,
        db: &CardDb,
        history: &mut MatchHistory,
    ) -> bool {
        let Some(latest) = find_latest_session_dir(&self.logs_root) else {
            return false;
        };

        let mut changed = false;
        if self.current_session_dir.as_ref() != Some(&latest) {
            self.current_session_dir = Some(latest.clone());
            self.power_offset = 0;
            self.loading_offset = 0;
            let session_name = latest
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            tracker.active_log_session = session_name.clone();

            let power_path = latest.join("Power.log");
            if power_path.exists() {
                if let Some(start_off) = find_last_create_game_offset(&power_path) {
                    self.power_offset = start_off;
                    tracker.set_current_match_key(Some(format!("{session_name}:{start_off}")));
                    tracker.status_message = format!("Attached to {session_name}");
                } else {
                    self.power_offset = 0;
                    tracker.set_current_match_key(None);
                }
            }
            changed = true;
        }

        let loading_path = latest.join("LoadingScreen.log");
        if loading_path.exists() {
            if let Ok(lines) = read_new_lines(&loading_path, &mut self.loading_offset) {
                for line in lines {
                    tracker.feed_loading_line(&line);
                    changed = true;
                }
            }
        }

        let power_path = latest.join("Power.log");
        if power_path.exists() {
            if let Ok(lines) = read_new_lines(&power_path, &mut self.power_offset) {
                for line in lines {
                    tracker.feed_power_line(&line, db, Some(history));
                    changed = true;
                }
            }
        }

        changed
    }
}

/// Scans `Power.log` backwards in 512 KB chunks to find the byte offset of the
/// beginning of the line containing the LAST `GameState.DebugPrintPower() - CREATE_GAME`.
/// Safely walks further back if no `\n` precedes the match inside the current chunk.
pub fn find_last_create_game_offset(path: &Path) -> Option<u64> {
    const NEEDLE: &[u8] = b"GameState.DebugPrintPower() - CREATE_GAME";
    const CHUNK: usize = 512 * 1024;

    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 {
        return None;
    }

    let mut end = len;
    let mut overlap = Vec::new();
    while end > 0 {
        let start = end.saturating_sub(CHUNK as u64);
        let to_read = (end - start) as usize;
        let mut buf = vec![0u8; to_read];
        file.seek(SeekFrom::Start(start)).ok()?;
        file.read_exact(&mut buf).ok()?;

        let mut search_buf = buf;
        if !overlap.is_empty() {
            search_buf.extend_from_slice(&overlap);
        }

        if let Some(pos) = find_last_subslice(&search_buf, NEEDLE) {
            let match_abs = start + pos as u64;
            if let Some(nl_rel) = search_buf[..pos].iter().rposition(|&b| b == b'\n') {
                return Some(start + nl_rel as u64 + 1);
            }
            if start == 0 {
                return Some(0);
            }
            return find_line_start_before(&mut file, match_abs);
        }

        let keep = search_buf.len().min(NEEDLE.len() + 128);
        overlap = search_buf[..keep].to_vec();
        end = start;
    }
    None
}

fn find_line_start_before(file: &mut File, abs_pos: u64) -> Option<u64> {
    const STEP: u64 = 4096;
    let mut cursor = abs_pos;
    while cursor > 0 {
        let start = cursor.saturating_sub(STEP);
        let len = (cursor - start) as usize;
        let mut buf = vec![0u8; len];
        file.seek(SeekFrom::Start(start)).ok()?;
        file.read_exact(&mut buf).ok()?;
        if let Some(nl) = buf.iter().rposition(|&b| b == b'\n') {
            return Some(start + nl as u64 + 1);
        }
        cursor = start;
    }
    Some(0)
}

fn find_last_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

fn find_latest_session_dir(root: &Path) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("Hearthstone_") {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, path));
        }
    }
    best.map(|(_, p)| p)
}

fn read_new_lines(path: &Path, offset: &mut u64) -> std::io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len < *offset {
        *offset = 0;
    }
    if len == *offset {
        return Ok(Vec::new());
    }
    file.seek(SeekFrom::Start(*offset))?;
    let mut reader = BufReader::new(file);
    let mut lines = Vec::new();
    let mut buf = String::new();
    loop {
        buf.clear();
        let n = reader.read_line(&mut buf)?;
        if n == 0 {
            break;
        }
        if !buf.ends_with('\n') {
            break;
        }
        *offset += n as u64;
        lines.push(buf.trim_end_matches(&['\r', '\n'][..]).to_string());
    }
    Ok(lines)
}

/// Replays an entire `Power.log` file offline (used by `--replay` CLI flag and verification).
pub fn replay_power_log(
    path: &Path,
    db: &CardDb,
    sim_iterations: usize,
) -> Result<(GameTracker, MatchHistory), String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let reader = BufReader::with_capacity(256 * 1024, file);
    let mut tracker = GameTracker::new(sim_iterations);
    let session = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    tracker.active_log_session = session.clone();
    let mut history = MatchHistory::in_memory();
    let mut line_idx: u64 = 0;

    for line in reader.lines() {
        let line = line.map_err(|e| format!("read line: {e}"))?;
        if line.contains("GameState.DebugPrintPower() - CREATE_GAME") {
            tracker.set_current_match_key(Some(format!("{session}:line{line_idx}")));
        }
        tracker.feed_power_line(&line, db, Some(&mut history));
        line_idx += 1;
    }

    Ok((tracker, history))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn finds_last_create_game_line_start() {
        let p = std::env::temp_dir().join(format!("hdt_rs_tailer_{}.log", std::process::id()));
        let mut f = File::create(&p).unwrap();
        writeln!(f, "D 10:00:00 GameState.DebugPrintPower() - CREATE_GAME").unwrap();
        writeln!(f, "D 10:00:01 GameState.DebugPrintPower() - tag=TURN value=1").unwrap();
        let expected = f.stream_position().unwrap();
        writeln!(f, "D 10:05:00 GameState.DebugPrintPower() - CREATE_GAME").unwrap();
        writeln!(f, "D 10:05:01 GameState.DebugPrintPower() - tag=TURN value=2").unwrap();
        drop(f);

        assert_eq!(find_last_create_game_offset(&p), Some(expected));
        let _ = fs::remove_file(&p);
    }
}
