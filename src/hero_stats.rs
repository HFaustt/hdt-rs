use crate::config::{data_dir, write_atomic};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CACHE_TTL_SECS: u64 = 6 * 3600;
const MIN_PICKED_SAMPLE: u64 = 50;

pub const MMR_PERCENTILES: &[(u8, &str)] = &[
    (100, "All MMR (Top 100%)"),
    (50, "Top 50% MMR"),
    (25, "Top 25% MMR"),
    (10, "Top 10% MMR"),
    (1, "Top 1% MMR"),
];

pub fn mmr_percentile_from_index(idx: u32) -> u8 {
    MMR_PERCENTILES
        .get(idx as usize)
        .map(|&(p, _)| p)
        .unwrap_or(50)
}

pub fn mmr_percentile_to_index(pct: u8) -> u32 {
    MMR_PERCENTILES
        .iter()
        .position(|&(p, _)| p == pct)
        .unwrap_or(1) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HeroTier {
    S,
    A,
    B,
    C,
    D,
}

impl HeroTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::S => "S",
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::S => "hero-tier-s",
            Self::A => "hero-tier-a",
            Self::B => "hero-tier-b",
            Self::C => "hero-tier-c",
            Self::D => "hero-tier-d",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeroStat {
    pub card_id: String,
    pub tier: HeroTier,
    pub avg_placement: f64,
    pub pick_rate_pct: f64,
    pub top4_pct: f64,
    pub win_pct: f64,
    pub data_points: u64,
    pub total_offered: u64,
    pub total_picked: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HeroStatsDb {
    pub mmr_percentile: u8,
    pub mmr_floor: Option<u32>,
    pub last_updated: String,
    pub fetched_at_unix: u64,
    pub by_card_id: HashMap<String, HeroStat>,
}

// Raw JSON shapes from ZeroToHeroes / Firestone static S3 feed
#[derive(Debug, Deserialize)]
struct RawOverview {
    #[serde(rename = "heroStats")]
    hero_stats: Vec<RawHeroStat>,
    #[serde(rename = "lastUpdateDate", default)]
    last_update_date: String,
    #[serde(rename = "mmrPercentiles", default)]
    mmr_percentiles: Vec<RawMmrPercentile>,
}

#[derive(Debug, Deserialize)]
struct RawMmrPercentile {
    percentile: u8,
    mmr: u32,
}

#[derive(Debug, Deserialize)]
struct RawHeroStat {
    #[serde(rename = "heroCardId")]
    hero_card_id: String,
    #[serde(rename = "dataPoints", default)]
    data_points: u64,
    #[serde(rename = "totalOffered", default)]
    total_offered: u64,
    #[serde(rename = "totalPicked", default)]
    total_picked: u64,
    #[serde(rename = "averagePosition", default)]
    average_position: f64,
    #[serde(rename = "placementDistribution", default)]
    placement_distribution: Vec<RawPlacement>,
}

#[derive(Debug, Deserialize)]
struct RawPlacement {
    rank: u8,
    #[serde(rename = "totalMatches", default)]
    total_matches: u64,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Strips cosmetic skin suffixes (`_SKIN_A`, `_SKIN_G`, etc.) so hero skins resolve to base stats.
pub fn base_hero_card_id(card_id: &str) -> &str {
    if let Some((base, _)) = card_id.split_once("_SKIN_") {
        base
    } else {
        card_id
    }
}

pub fn cache_path(mmr_percentile: u8) -> PathBuf {
    let pct = normalize_percentile(mmr_percentile);
    data_dir().join(format!("hero_stats_mmr_{pct}.json"))
}

pub fn normalize_percentile(pct: u8) -> u8 {
    if matches!(pct, 100 | 50 | 25 | 10 | 1) {
        pct
    } else {
        50
    }
}

impl HeroStatsDb {
    pub fn len(&self) -> usize {
        self.by_card_id.len()
    }

    pub fn is_stale(&self) -> bool {
        if self.by_card_id.is_empty() {
            return true;
        }
        now_unix().saturating_sub(self.fetched_at_unix) >= CACHE_TTL_SECS
    }

    pub fn lookup(&self, card_id: &str) -> Option<&HeroStat> {
        if card_id.is_empty() {
            return None;
        }
        if let Some(s) = self.by_card_id.get(card_id) {
            return Some(s);
        }
        let base = base_hero_card_id(card_id);
        self.by_card_id.get(base)
    }

    pub fn mmr_label(&self) -> String {
        match self.mmr_floor {
            Some(floor) if floor > 0 => format!("Top {}% ({floor}+)", self.mmr_percentile),
            _ if self.mmr_percentile > 0 => format!("Top {}%", self.mmr_percentile),
            _ => "Stats unavailable".into(),
        }
    }

    pub fn load_cached(mmr_percentile: u8) -> Option<Self> {
        let path = cache_path(mmr_percentile);
        let text = fs::read_to_string(&path).ok()?;
        let db: Self = serde_json::from_str(&text).ok()?;
        if db.by_card_id.is_empty() {
            None
        } else {
            Some(db)
        }
    }

    pub fn save_cached(&self) -> Result<(), String> {
        let path = cache_path(self.mmr_percentile);
        let bytes = serde_json::to_vec(self)
            .map_err(|e| format!("serialize hero stats: {e}"))?;
        write_atomic(&path, &bytes)
    }

    pub fn fetch_live(mmr_percentile: u8) -> Result<Self, String> {
        let pct = normalize_percentile(mmr_percentile);
        let url = format!(
            "https://static.zerotoheroes.com/api/bgs/hero-stats/mmr-{pct}/last-patch/overview-from-hourly.gz.json"
        );
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .timeout_connect(Some(Duration::from_secs(6)))
            .build()
            .into();

        let mut resp = agent
            .get(&url)
            .header("User-Agent", "hdt-rs/0.1")
            .call()
            .map_err(|e| format!("fetch hero stats: {e}"))?;

        let mut raw = Vec::with_capacity(256 * 1024);
        resp.body_mut()
            .as_reader()
            .read_to_end(&mut raw)
            .map_err(|e| format!("read hero stats body: {e}"))?;

        let db = parse_overview_bytes(pct, &raw, now_unix())?;
        let _ = db.save_cached();
        Ok(db)
    }

    pub fn load_or_fetch_sync(mmr_percentile: u8) -> Result<Self, String> {
        let pct = normalize_percentile(mmr_percentile);
        if let Some(cached) = Self::load_cached(pct) {
            if !cached.is_stale() {
                return Ok(cached);
            }
        }
        Self::fetch_live(pct).or_else(|e| {
            Self::load_cached(pct).ok_or(e)
        })
    }
}

pub fn parse_overview_bytes(
    mmr_percentile: u8,
    raw: &[u8],
    fetched_at_unix: u64,
) -> Result<HeroStatsDb, String> {
    let json_bytes: Vec<u8> = if raw.starts_with(&[0x1f, 0x8b]) {
        let mut dec = GzDecoder::new(raw);
        let mut out = Vec::with_capacity(raw.len().saturating_mul(4));
        dec.read_to_end(&mut out)
            .map_err(|e| format!("decompress hero stats gzip: {e}"))?;
        out
    } else {
        raw.to_vec()
    };

    let overview: RawOverview = serde_json::from_slice(&json_bytes)
        .map_err(|e| format!("parse hero stats json: {e}"))?;

    let mmr_floor = overview
        .mmr_percentiles
        .iter()
        .find(|p| p.percentile == mmr_percentile)
        .map(|p| p.mmr);

    let mut stats: Vec<HeroStat> = overview
        .hero_stats
        .into_iter()
        .filter(|h| !h.hero_card_id.is_empty() && h.total_picked >= MIN_PICKED_SAMPLE)
        .map(|h| {
            let total_matches: u64 = h
                .placement_distribution
                .iter()
                .map(|p| p.total_matches)
                .sum();
            let top4_matches: u64 = h
                .placement_distribution
                .iter()
                .filter(|p| p.rank >= 1 && p.rank <= 4)
                .map(|p| p.total_matches)
                .sum();
            let first_matches: u64 = h
                .placement_distribution
                .iter()
                .find(|p| p.rank == 1)
                .map(|p| p.total_matches)
                .unwrap_or(0);

            let pick_rate_pct = if h.total_offered > 0 {
                (h.total_picked as f64 * 100.0 / h.total_offered as f64).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let top4_pct = if total_matches > 0 {
                top4_matches as f64 * 100.0 / total_matches as f64
            } else {
                0.0
            };
            let win_pct = if total_matches > 0 {
                first_matches as f64 * 100.0 / total_matches as f64
            } else {
                0.0
            };

            HeroStat {
                card_id: h.hero_card_id,
                tier: HeroTier::B,
                avg_placement: h.average_position,
                pick_rate_pct,
                top4_pct,
                win_pct,
                data_points: h.data_points,
                total_offered: h.total_offered,
                total_picked: h.total_picked,
            }
        })
        .collect();

    if stats.is_empty() {
        return Err("hero stats feed contained no valid entries".into());
    }

    // Sort best → worst by avg placement and assign S/A/B/C/D percentile tiers
    stats.sort_by(|a, b| {
        a.avg_placement
            .partial_cmp(&b.avg_placement)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let total = stats.len() as f64;
    for (idx, s) in stats.iter_mut().enumerate() {
        let p = idx as f64 / total;
        s.tier = if p < 0.15 {
            HeroTier::S
        } else if p < 0.40 {
            HeroTier::A
        } else if p < 0.70 {
            HeroTier::B
        } else if p < 0.90 {
            HeroTier::C
        } else {
            HeroTier::D
        };
    }

    let by_card_id: HashMap<String, HeroStat> = stats
        .into_iter()
        .map(|s| (s.card_id.clone(), s))
        .collect();

    Ok(HeroStatsDb {
        mmr_percentile,
        mmr_floor,
        last_updated: overview.last_update_date,
        fetched_at_unix,
        by_card_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn sample_json() -> &'static str {
        r#"{
            "lastUpdateDate": "2026-12-20T12:00:00Z",
            "mmrPercentiles": [{"percentile": 50, "mmr": 5897}],
            "heroStats": [
                {
                    "heroCardId": "HERO_1",
                    "dataPoints": 1000,
                    "totalOffered": 2000,
                    "totalPicked": 1200,
                    "averagePosition": 3.50,
                    "placementDistribution": [
                        {"rank": 1, "totalMatches": 250},
                        {"rank": 2, "totalMatches": 200},
                        {"rank": 3, "totalMatches": 150},
                        {"rank": 4, "totalMatches": 100},
                        {"rank": 5, "totalMatches": 300}
                    ]
                },
                {
                    "heroCardId": "HERO_2",
                    "dataPoints": 800,
                    "totalOffered": 2000,
                    "totalPicked": 400,
                    "averagePosition": 4.90,
                    "placementDistribution": [
                        {"rank": 1, "totalMatches": 50},
                        {"rank": 8, "totalMatches": 450}
                    ]
                },
                {
                    "heroCardId": "HERO_TINY",
                    "dataPoints": 10,
                    "totalOffered": 20,
                    "totalPicked": 10,
                    "averagePosition": 1.0,
                    "placementDistribution": []
                }
            ]
        }"#
    }

    #[test]
    fn parses_gzip_calculates_rates_and_filters_low_sample() {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(sample_json().as_bytes()).unwrap();
        let gz = enc.finish().unwrap();

        let db = parse_overview_bytes(50, &gz, 12345).expect("should parse gzip");
        assert_eq!(db.len(), 2);
        assert_eq!(db.mmr_floor, Some(5897));
        assert!(db.lookup("HERO_TINY").is_none());

        let h1 = db.lookup("HERO_1").expect("HERO_1");
        assert_eq!(h1.tier, HeroTier::S);
        assert!((h1.pick_rate_pct - 60.0).abs() < 0.01);
        assert!((h1.top4_pct - 70.0).abs() < 0.01);
        assert!((h1.win_pct - 25.0).abs() < 0.01);

        let h2 = db.lookup("HERO_2").expect("HERO_2");
        assert_eq!(h2.tier, HeroTier::B);
        assert!((h2.pick_rate_pct - 20.0).abs() < 0.01);
    }

    #[test]
    fn skin_suffix_resolves_to_base_hero() {
        let db = parse_overview_bytes(50, sample_json().as_bytes(), 1).unwrap();
        assert_eq!(base_hero_card_id("TB_BaconShop_HERO_201_SKIN_G"), "TB_BaconShop_HERO_201");
        assert!(db.lookup("HERO_1_SKIN_G").is_some());
    }
}
