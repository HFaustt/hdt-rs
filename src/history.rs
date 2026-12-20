use crate::config::{backup_corrupt_file, data_dir, write_atomic};
use crate::state::MinionSnapshot;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedMatch {
    #[serde(default)]
    pub match_key: Option<String>,
    pub timestamp_utc: String,
    pub hero_name: String,
    pub hero_card_id: String,
    pub placement: u8,
    pub turns: u32,
    pub is_duos: bool,
    pub final_board: Vec<MinionSnapshot>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MatchHistory {
    pub matches: Vec<CompletedMatch>,
    #[serde(skip)]
    persist: bool,
}

#[derive(Debug, Clone, Default)]
pub struct HistorySummary {
    pub total: usize,
    pub avg_placement: f64,
    pub top4_pct: f64,
    pub win_pct: f64,
}

impl MatchHistory {
    pub fn in_memory() -> Self {
        Self {
            matches: Vec::new(),
            persist: false,
        }
    }

    pub fn path() -> PathBuf {
        data_dir().join("history.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        let mut h = if let Ok(text) = fs::read_to_string(&path) {
            match serde_json::from_str::<MatchHistory>(&text) {
                Ok(parsed) => parsed,
                Err(e) => {
                    eprintln!("Warning: corrupt history ({e})");
                    backup_corrupt_file(&path);
                    Self::default()
                }
            }
        } else {
            Self::default()
        };
        h.persist = true;
        h
    }

    pub fn save(&self) -> Result<(), String> {
        if !self.persist {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize history: {e}"))?;
        write_atomic(&Self::path(), text.as_bytes())
    }

    #[cfg(test)]
    pub fn has_match_key(&self, key: &str) -> bool {
        self.matches
            .iter()
            .any(|m| m.match_key.as_deref() == Some(key))
    }

    /// Inserts or updates a match sharing the same `match_key` (prevents duplicates on restart!).
    pub fn record_or_update(&mut self, m: CompletedMatch) -> bool {
        if let Some(ref key) = m.match_key {
            if let Some(existing) = self
                .matches
                .iter_mut()
                .find(|x| x.match_key.as_deref() == Some(key.as_str()))
            {
                let mut changed = false;
                if existing.placement == 0 && m.placement > 0 {
                    existing.placement = m.placement;
                    changed = true;
                }
                if m.turns > existing.turns {
                    existing.turns = m.turns;
                    changed = true;
                }
                if !m.final_board.is_empty() && existing.final_board.is_empty() {
                    existing.final_board = m.final_board;
                    changed = true;
                }
                return changed;
            }
        }
        self.matches.push(m);
        if self.matches.len() > 500 {
            let drain = self.matches.len() - 500;
            self.matches.drain(0..drain);
        }
        true
    }

    pub fn summary(&self) -> HistorySummary {
        let placed: Vec<u8> = self
            .matches
            .iter()
            .map(|m| m.placement)
            .filter(|&p| p > 0)
            .collect();
        if placed.is_empty() {
            return HistorySummary {
                total: 0,
                ..Default::default()
            };
        }
        let n = placed.len() as f64;
        let sum: f64 = placed.iter().map(|&p| p as f64).sum();
        let top4 = placed.iter().filter(|&&p| p <= 4).count() as f64;
        let wins = placed.iter().filter(|&&p| p == 1).count() as f64;
        HistorySummary {
            total: placed.len(),
            avg_placement: sum / n,
            top4_pct: top4 * 100.0 / n,
            win_pct: wins * 100.0 / n,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedups_and_updates_placement_by_match_key() {
        let mut h = MatchHistory::in_memory();
        let m1 = CompletedMatch {
            match_key: Some("sess:123".into()),
            timestamp_utc: "2026-12-20T00:00:00Z".into(),
            hero_name: "Aranna".into(),
            hero_card_id: "TB_BaconShop_HERO_59t".into(),
            placement: 0,
            turns: 9,
            is_duos: false,
            final_board: vec![],
        };
        assert!(h.record_or_update(m1));
        assert_eq!(h.matches.len(), 1);
        assert_eq!(h.summary().total, 0);

        let mut m2 = h.matches[0].clone();
        m2.placement = 2;
        assert!(h.record_or_update(m2));
        assert_eq!(h.matches.len(), 1);
        assert_eq!(h.matches[0].placement, 2);
        assert_eq!(h.summary().avg_placement, 2.0);
    }
}
