use crate::config::data_dir;
use crate::state::MinionSnapshot;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedMatch {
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
            serde_json::from_str::<MatchHistory>(&text).unwrap_or_default()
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
        let path = Self::path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create data dir: {e}"))?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize history: {e}"))?;
        fs::write(&path, text).map_err(|e| format!("write history: {e}"))?;
        Ok(())
    }

    pub fn record(&mut self, m: CompletedMatch) {
        self.matches.push(m);
        if self.matches.len() > 500 {
            let drain = self.matches.len() - 500;
            self.matches.drain(0..drain);
        }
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
                total: self.matches.len(),
                ..Default::default()
            };
        }
        let n = placed.len() as f64;
        let sum: f64 = placed.iter().map(|&p| p as f64).sum();
        let top4 = placed.iter().filter(|&&p| p <= 4).count() as f64;
        let wins = placed.iter().filter(|&&p| p == 1).count() as f64;
        HistorySummary {
            total: self.matches.len(),
            avg_placement: sum / n,
            top4_pct: top4 * 100.0 / n,
            win_pct: wins * 100.0 / n,
        }
    }
}
