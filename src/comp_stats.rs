use crate::config::{data_dir, write_atomic};
use crate::hero_stats::{normalize_percentile, HeroTier};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CACHE_TTL_SECS: u64 = 6 * 3600;
const MIN_COMP_SAMPLE: u64 = 100;
const COMP_STATS_URL: &str =
    "https://static.zerotoheroes.com/api/bgs/comp-stats/last-patch/overview-v3.gz.json";
const COMP_STRATEGIES_URL: &str =
    "https://static.zerotoheroes.com/hearthstone/data/battlegrounds-strategies/bgs-comps-strategies.gz.json";

const KNOWN_TRIBES: &[(&str, &str)] = &[
    ("aberration", "Aberration"),
    ("beast", "Beast"),
    ("demon", "Demon"),
    ("dragon", "Dragon"),
    ("elemental", "Elemental"),
    ("mech", "Mech"),
    ("murloc", "Murloc"),
    ("naga", "Naga"),
    ("pirate", "Pirate"),
    ("quilboar", "Quilboar"),
    ("undead", "Undead"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CompCardStatus {
    Core,
    Recommended,
    Timewarp,
    Addon,
    Cycle,
}

impl CompCardStatus {
    pub fn from_raw(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "CORE" => Self::Core,
            "RECOMMENDED" => Self::Recommended,
            "TIMEWARP" => Self::Timewarp,
            "CYCLE" => Self::Cycle,
            _ => Self::Addon,
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Core => "comp-status-core",
            Self::Recommended => "comp-status-core",
            Self::Timewarp => "comp-status-timewarp",
            Self::Addon => "comp-status-addon",
            Self::Cycle => "comp-status-cycle",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompCard {
    pub card_id: String,
    pub name: String,
    pub status: CompCardStatus,
    pub weight: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompTip {
    pub author: String,
    pub tip: String,
    pub when_to_commit: String,
    pub date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompStrategy {
    pub comp_id: String,
    pub name: String,
    pub patch_number: String,
    pub difficulty: String,
    pub power_level: String,
    pub forced_tribes: Vec<String>,
    pub cards: Vec<CompCard>,
    pub tips: Vec<CompTip>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CompMmrStat {
    pub mmr: u8,
    pub avg_placement: f64,
    pub top4_pct: f64,
    pub win_pct: f64,
    pub data_points: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompEntry {
    pub comp_id: String,
    pub display_name: String,
    pub required_tribes: Vec<String>,
    pub stats_by_mmr: Vec<CompMmrStat>,
    pub fallback_avg_placement: f64,
    pub fallback_top4_pct: f64,
    pub fallback_win_pct: f64,
    pub fallback_data_points: u64,
    pub strategy: Option<CompStrategy>,
}

impl CompEntry {
    pub fn stat_for_mmr(&self, mmr_percentile: u8) -> CompMmrStat {
        let pct = normalize_percentile(mmr_percentile);
        if let Some(s) = self.stats_by_mmr.iter().find(|x| x.mmr == pct) {
            if s.data_points > 0 && s.avg_placement > 0.0 {
                return *s;
            }
        }
        // Fallback to nearest populated broader bracket, else overall
        for candidate in [10u8, 25, 50, 100] {
            if candidate > pct {
                if let Some(s) = self.stats_by_mmr.iter().find(|x| x.mmr == candidate) {
                    if s.data_points > 0 && s.avg_placement > 0.0 {
                        return *s;
                    }
                }
            }
        }
        CompMmrStat {
            mmr: 100,
            avg_placement: self.fallback_avg_placement,
            top4_pct: self.fallback_top4_pct,
            win_pct: self.fallback_win_pct,
            data_points: self.fallback_data_points,
        }
    }

    /// True if all required tribes are present in the lobby (or if lobby tribes aren't known yet).
    pub fn is_playable_in_lobby(&self, active_tribes: &HashSet<String>) -> bool {
        if active_tribes.is_empty() || self.required_tribes.is_empty() {
            return true;
        }
        self.required_tribes
            .iter()
            .all(|t| active_tribes.contains(t))
    }

    pub fn difficulty(&self) -> Option<&str> {
        self.strategy
            .as_ref()
            .map(|s| s.difficulty.as_str())
            .filter(|s| !s.trim().is_empty())
    }

    pub fn power_level(&self) -> Option<&str> {
        self.strategy
            .as_ref()
            .map(|s| s.power_level.as_str())
            .filter(|s| !s.trim().is_empty())
    }

    pub fn core_cards(&self) -> Vec<&CompCard> {
        let Some(ref strat) = self.strategy else {
            return Vec::new();
        };
        strat
            .cards
            .iter()
            .filter(|c| matches!(c.status, CompCardStatus::Core | CompCardStatus::Recommended))
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct CompView<'a> {
    pub entry: &'a CompEntry,
    pub tier: HeroTier,
    pub stat: CompMmrStat,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CompStatsDb {
    pub last_updated: String,
    pub total_data_points: u64,
    pub fetched_at_unix: u64,
    pub entries: Vec<CompEntry>,
}

// Raw JSON shapes from ZeroToHeroes / Firestone static feeds
#[derive(Debug, Deserialize)]
struct RawCompOverview {
    #[serde(rename = "compStats", default)]
    comp_stats: Vec<RawCompStat>,
    #[serde(rename = "lastUpdateDate", default)]
    last_update_date: String,
    #[serde(rename = "dataPoints", default)]
    data_points: u64,
}

#[derive(Debug, Deserialize)]
struct RawCompStat {
    archetype: String,
    #[serde(rename = "dataPoints", default)]
    data_points: u64,
    #[serde(rename = "averagePlacement", default)]
    average_placement: f64,
    #[serde(rename = "averagePlacementAtMmr", default)]
    average_placement_at_mmr: Vec<RawMmrPlacement>,
    #[serde(rename = "placementDistribution", default)]
    placement_distribution: Vec<RawRankCount>,
    #[serde(rename = "placementDistributionAtMmr", default)]
    placement_distribution_at_mmr: Vec<RawMmrDistribution>,
}

#[derive(Debug, Deserialize)]
struct RawMmrPlacement {
    mmr: u8,
    #[serde(rename = "dataPoints", default)]
    data_points: u64,
    #[serde(default)]
    placement: f64,
}

#[derive(Debug, Deserialize)]
struct RawMmrDistribution {
    mmr: u8,
    #[serde(rename = "dataPoints", default)]
    data_points: u64,
    #[serde(rename = "placementDistribution", default)]
    placement_distribution: Vec<RawRankCount>,
}

#[derive(Debug, Deserialize)]
struct RawRankCount {
    rank: u8,
    #[serde(rename = "totalMatches", default)]
    total_matches: u64,
}

#[derive(Debug, Deserialize)]
struct RawCompStrategy {
    #[serde(rename = "compId", default)]
    comp_id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "patchNumber", default)]
    patch_number: Option<serde_json::Value>,
    #[serde(default)]
    difficulty: String,
    #[serde(rename = "powerLevel", default)]
    power_level: String,
    #[serde(rename = "forcedTribes", default)]
    forced_tribes: Vec<String>,
    #[serde(default)]
    cards: Vec<RawCompCard>,
    #[serde(default)]
    tips: Vec<RawCompTip>,
}

#[derive(Debug, Deserialize)]
struct RawCompCard {
    #[serde(rename = "cardId", default)]
    card_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
    #[serde(rename = "finalBoardWeight", default)]
    final_board_weight: f64,
}

#[derive(Debug, Deserialize)]
struct RawCompTip {
    #[serde(default)]
    author: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    tip: String,
    #[serde(rename = "whenToCommit", default)]
    when_to_commit: String,
    #[serde(default)]
    date: String,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn cache_path() -> PathBuf {
    data_dir().join("comp_stats.json")
}

fn maybe_gunzip(raw: &[u8]) -> Result<Vec<u8>, String> {
    if raw.starts_with(&[0x1f, 0x8b]) {
        let mut dec = GzDecoder::new(raw);
        let mut out = Vec::with_capacity(raw.len().saturating_mul(4));
        dec.read_to_end(&mut out)
            .map_err(|e| format!("decompress comp stats gzip: {e}"))?;
        Ok(out)
    } else {
        Ok(raw.to_vec())
    }
}

fn calc_top4_and_win(dist: &[RawRankCount]) -> (f64, f64) {
    let total: u64 = dist.iter().map(|r| r.total_matches).sum();
    if total == 0 {
        return (0.0, 0.0);
    }
    let top4: u64 = dist
        .iter()
        .filter(|r| (1..=4).contains(&r.rank))
        .map(|r| r.total_matches)
        .sum();
    let first: u64 = dist
        .iter()
        .find(|r| r.rank == 1)
        .map(|r| r.total_matches)
        .unwrap_or(0);
    (
        top4 as f64 * 100.0 / total as f64,
        first as f64 * 100.0 / total as f64,
    )
}

fn normalize_tribe_name(raw: &str) -> Option<String> {
    let low = raw.trim().to_ascii_lowercase();
    KNOWN_TRIBES
        .iter()
        .find(|&&(k, v)| k == low || v.eq_ignore_ascii_case(&low))
        .map(|&(_, v)| v.to_string())
}

pub fn infer_required_tribes(comp_id: &str, forced_tribes: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in forced_tribes {
        if let Some(norm) = normalize_tribe_name(raw) {
            if !out.contains(&norm) {
                out.push(norm);
            }
        }
    }
    if !out.is_empty() {
        return out;
    }
    let low = comp_id.trim().to_ascii_lowercase();
    if let Some((prefix, _)) = low.split_once('_') {
        if prefix == "neutral" {
            return out;
        }
        if let Some(&(_, tribe)) = KNOWN_TRIBES.iter().find(|&&(k, _)| k == prefix) {
            out.push(tribe.to_string());
        }
    }
    out
}

pub fn prettify_comp_id(comp_id: &str) -> String {
    let mut words = Vec::new();
    for raw in comp_id.split('_').filter(|w| !w.is_empty()) {
        if raw.eq_ignore_ascii_case("apm") {
            words.push("APM".to_string());
            continue;
        }
        let mut chars = raw.chars();
        let Some(first) = chars.next() else {
            continue;
        };
        let mut w = String::new();
        w.extend(first.to_uppercase());
        w.push_str(chars.as_str());
        words.push(w);
    }
    words.join(" ")
}

fn prettify_strategy_name(raw_name: &str, comp_id: &str) -> String {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return prettify_comp_id(comp_id);
    }
    if trimmed.contains('_') {
        prettify_comp_id(trimmed)
    } else {
        trimmed.to_string()
    }
}

impl CompStatsDb {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_stale(&self) -> bool {
        if self.entries.is_empty() {
            return true;
        }
        now_unix().saturating_sub(self.fetched_at_unix) >= CACHE_TTL_SECS
    }

    pub fn load_cached() -> Option<Self> {
        let text = fs::read_to_string(cache_path()).ok()?;
        let db: Self = serde_json::from_str(&text).ok()?;
        if db.entries.is_empty() {
            None
        } else {
            Some(db)
        }
    }

    pub fn save_cached(&self) -> Result<(), String> {
        let bytes =
            serde_json::to_vec(self).map_err(|e| format!("serialize comp stats: {e}"))?;
        write_atomic(&cache_path(), &bytes)
    }

    pub fn fetch_live() -> Result<Self, String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .timeout_connect(Some(Duration::from_secs(6)))
            .build()
            .into();

        let fetch_bytes = |url: &str| -> Result<Vec<u8>, String> {
            let mut resp = agent
                .get(url)
                .header("User-Agent", "hdt-rs/0.1")
                .call()
                .map_err(|e| format!("fetch {url}: {e}"))?;
            let mut raw = Vec::with_capacity(128 * 1024);
            resp.body_mut()
                .as_reader()
                .read_to_end(&mut raw)
                .map_err(|e| format!("read {url}: {e}"))?;
            Ok(raw)
        };

        let stats_raw = fetch_bytes(COMP_STATS_URL)?;
        // Strategy feed enriches comps with cards & tips; degrade gracefully if unavailable.
        let strats_raw = fetch_bytes(COMP_STRATEGIES_URL).ok();

        let db = parse_comp_feeds(&stats_raw, strats_raw.as_deref(), now_unix())?;
        let _ = db.save_cached();
        Ok(db)
    }

    pub fn load_or_fetch_sync() -> Result<Self, String> {
        if let Some(cached) = Self::load_cached() {
            if !cached.is_stale() {
                return Ok(cached);
            }
        }
        Self::fetch_live().or_else(|e| Self::load_cached().ok_or(e))
    }

    /// Returns all comps ranked best → worst for `mmr_percentile`, with dynamic S/A/B/C/D tiers.
    pub fn ranked_for_mmr(&self, mmr_percentile: u8) -> Vec<CompView<'_>> {
        let mut views: Vec<CompView<'_>> = self
            .entries
            .iter()
            .map(|entry| CompView {
                entry,
                tier: HeroTier::B,
                stat: entry.stat_for_mmr(mmr_percentile),
            })
            .collect();

        views.sort_by(|a, b| {
            a.stat
                .avg_placement
                .partial_cmp(&b.stat.avg_placement)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let total = views.len().max(1) as f64;
        for (idx, v) in views.iter_mut().enumerate() {
            let p = idx as f64 / total;
            v.tier = if p < 0.15 {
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
        views
    }
}

pub fn parse_comp_feeds(
    stats_raw: &[u8],
    strats_raw: Option<&[u8]>,
    fetched_at_unix: u64,
) -> Result<CompStatsDb, String> {
    let stats_json = maybe_gunzip(stats_raw)?;
    let overview: RawCompOverview = serde_json::from_slice(&stats_json)
        .map_err(|e| format!("parse comp stats json: {e}"))?;

    let mut strat_map: HashMap<String, CompStrategy> = HashMap::new();
    if let Some(raw) = strats_raw {
        match maybe_gunzip(raw).and_then(|json_bytes| {
            serde_json::from_slice::<Vec<RawCompStrategy>>(&json_bytes)
                .map_err(|e| format!("parse comp strategies json: {e}"))
        }) {
            Ok(raw_list) => {
                for s in raw_list {
                    let cid = s.comp_id.trim().to_string();
                    if cid.is_empty() {
                        continue;
                    }
                    let patch_number = match s.patch_number {
                        Some(serde_json::Value::String(st)) => st.trim().to_string(),
                        Some(serde_json::Value::Number(n)) => n.to_string(),
                        _ => String::new(),
                    };
                    let mut cards: Vec<CompCard> = s
                        .cards
                        .into_iter()
                        .filter(|c| !c.card_id.trim().is_empty())
                        .map(|c| CompCard {
                            card_id: c.card_id.trim().to_string(),
                            name: c.name.trim().to_string(),
                            status: CompCardStatus::from_raw(&c.status),
                            weight: c.final_board_weight,
                        })
                        .collect();
                    cards.sort_by_key(|c| c.status);

                    let tips: Vec<CompTip> = s
                        .tips
                        .into_iter()
                        .filter(|t| {
                            !t.tip.trim().is_empty()
                                && (t.language.trim().is_empty()
                                    || t.language.eq_ignore_ascii_case("enUS")
                                    || t.language.eq_ignore_ascii_case("en"))
                        })
                        .map(|t| CompTip {
                            author: t.author.trim().to_string(),
                            tip: t.tip.trim().to_string(),
                            when_to_commit: t.when_to_commit.trim().to_string(),
                            date: t.date.trim().to_string(),
                        })
                        .collect();

                    let display = prettify_strategy_name(&s.name, &cid);
                    strat_map.insert(
                        cid.clone(),
                        CompStrategy {
                            comp_id: cid,
                            name: display,
                            patch_number,
                            difficulty: s.difficulty.trim().to_string(),
                            power_level: s.power_level.trim().to_string(),
                            forced_tribes: s.forced_tribes,
                            cards,
                            tips,
                        },
                    );
                }
            }
            Err(e) => {
                eprintln!("Warning: {e}");
            }
        }
    }

    let mut entries: Vec<CompEntry> = overview
        .comp_stats
        .into_iter()
        .filter(|cs| !cs.archetype.trim().is_empty() && cs.data_points >= MIN_COMP_SAMPLE)
        .map(|cs| {
            let cid = cs.archetype.trim().to_string();
            let strategy = strat_map.remove(&cid);
            let (fallback_top4_pct, fallback_win_pct) =
                calc_top4_and_win(&cs.placement_distribution);

            let dist_by_mmr: HashMap<u8, (f64, f64, u64)> = cs
                .placement_distribution_at_mmr
                .into_iter()
                .map(|d| {
                    let (t4, w1) = calc_top4_and_win(&d.placement_distribution);
                    (d.mmr, (t4, w1, d.data_points))
                })
                .collect();

            let stats_by_mmr: Vec<CompMmrStat> = cs
                .average_placement_at_mmr
                .into_iter()
                .map(|mp| {
                    let (t4, w1, dist_dp) = dist_by_mmr
                        .get(&mp.mmr)
                        .copied()
                        .unwrap_or((fallback_top4_pct, fallback_win_pct, mp.data_points));
                    CompMmrStat {
                        mmr: mp.mmr,
                        avg_placement: mp.placement,
                        top4_pct: t4,
                        win_pct: w1,
                        data_points: mp.data_points.max(dist_dp),
                    }
                })
                .collect();

            let display_name = strategy
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| prettify_comp_id(&cid));
            let required_tribes = infer_required_tribes(
                &cid,
                strategy
                    .as_ref()
                    .map(|s| s.forced_tribes.as_slice())
                    .unwrap_or(&[]),
            );

            CompEntry {
                comp_id: cid,
                display_name,
                required_tribes,
                stats_by_mmr,
                fallback_avg_placement: cs.average_placement,
                fallback_top4_pct,
                fallback_win_pct,
                fallback_data_points: cs.data_points,
                strategy,
            }
        })
        .collect();

    if entries.is_empty() {
        return Err("comp stats feed contained no valid entries".into());
    }

    entries.sort_by(|a, b| {
        a.fallback_avg_placement
            .partial_cmp(&b.fallback_avg_placement)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(CompStatsDb {
        last_updated: overview.last_update_date,
        total_data_points: overview.data_points,
        fetched_at_unix,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn sample_stats_json() -> &'static str {
        r#"{
            "lastUpdateDate": "2026-12-22T06:10:30Z",
            "dataPoints": 100000,
            "compStats": [
                {
                    "archetype": "dragon_end_of_turn",
                    "dataPoints": 50000,
                    "averagePlacement": 3.60,
                    "averagePlacementAtMmr": [
                        {"mmr": 100, "dataPoints": 50000, "placement": 3.60},
                        {"mmr": 50, "dataPoints": 20000, "placement": 3.80}
                    ],
                    "placementDistribution": [
                        {"rank": 1, "totalMatches": 200},
                        {"rank": 2, "totalMatches": 200},
                        {"rank": 4, "totalMatches": 250},
                        {"rank": 6, "totalMatches": 350}
                    ],
                    "placementDistributionAtMmr": [
                        {
                            "mmr": 50,
                            "dataPoints": 20000,
                            "placementDistribution": [
                                {"rank": 1, "totalMatches": 30},
                                {"rank": 3, "totalMatches": 30},
                                {"rank": 8, "totalMatches": 40}
                            ]
                        }
                    ]
                },
                {
                    "archetype": "neutral_tea_set",
                    "dataPoints": 12000,
                    "averagePlacement": 4.40,
                    "averagePlacementAtMmr": [
                        {"mmr": 100, "dataPoints": 12000, "placement": 4.40}
                    ],
                    "placementDistribution": [
                        {"rank": 1, "totalMatches": 10},
                        {"rank": 8, "totalMatches": 90}
                    ],
                    "placementDistributionAtMmr": []
                }
            ]
        }"#
    }

    fn sample_strats_json() -> &'static str {
        r#"[
            {"compId": "", "name": "Blank"},
            {"compId": "   ", "name": "Whitespace"},
            {
                "compId": "dragon_end_of_turn",
                "name": "Dragon End Of Turn",
                "patchNumber": "37.2.0",
                "difficulty": "Medium",
                "powerLevel": "A",
                "forcedTribes": [],
                "cards": [
                    {"cardId": "CYCLE_1", "name": "Cycle Unit", "status": "CYCLE", "finalBoardWeight": 1},
                    {"cardId": "CORE_1", "name": "Core Dragon", "status": "CORE", "finalBoardWeight": 1},
                    {"cardId": "TW_1", "name": "Timewarped Dragon", "status": "TIMEWARP", "finalBoardWeight": 1}
                ],
                "tips": [
                    {"author": "pro", "language": "enUS", "tip": "Stack end of turn triggers.", "whenToCommit": "Early Brann", "date": "2026-12-10"},
                    {"author": "other", "language": "frFR", "tip": "Ignorer", "whenToCommit": "", "date": "2026-12-10"}
                ]
            },
            {
                "compId": "neutral_tea_set",
                "name": "Neutral Tea Set",
                "patchNumber": 251952,
                "difficulty": "Medium",
                "powerLevel": "A",
                "forcedTribes": [],
                "cards": [],
                "tips": []
            }
        ]"#
    }

    #[test]
    fn parses_gzip_merges_strategies_and_filters_blank_ids() {
        let mut enc_stats = GzEncoder::new(Vec::new(), Compression::default());
        enc_stats.write_all(sample_stats_json().as_bytes()).unwrap();
        let gz_stats = enc_stats.finish().unwrap();

        let mut enc_strats = GzEncoder::new(Vec::new(), Compression::default());
        enc_strats.write_all(sample_strats_json().as_bytes()).unwrap();
        let gz_strats = enc_strats.finish().unwrap();

        let db = parse_comp_feeds(&gz_stats, Some(&gz_strats), 999).expect("parse feeds");
        assert_eq!(db.len(), 2);
        assert_eq!(db.total_data_points, 100000);

        let ranked50 = db.ranked_for_mmr(50);
        assert_eq!(ranked50[0].entry.comp_id, "dragon_end_of_turn");
        assert_eq!(ranked50[0].tier, HeroTier::S);
        assert!((ranked50[0].stat.avg_placement - 3.80).abs() < 0.01);
        assert!((ranked50[0].stat.top4_pct - 60.0).abs() < 0.01);
        assert!((ranked50[0].stat.win_pct - 30.0).abs() < 0.01);

        let strat = ranked50[0].entry.strategy.as_ref().expect("strategy attached");
        assert_eq!(strat.cards[0].status, CompCardStatus::Core);
        assert_eq!(strat.cards[1].status, CompCardStatus::Timewarp);
        assert_eq!(strat.cards[2].status, CompCardStatus::Cycle);
        assert_eq!(strat.tips.len(), 1);
        assert_eq!(strat.tips[0].when_to_commit, "Early Brann");

        // neutral falls back to mmr 100 cleanly and accepts numeric patchNumber
        assert_eq!(ranked50[1].entry.comp_id, "neutral_tea_set");
        assert!((ranked50[1].stat.avg_placement - 4.40).abs() < 0.01);
        assert_eq!(
            ranked50[1].entry.strategy.as_ref().unwrap().patch_number,
            "251952"
        );
    }

    #[test]
    fn infers_required_tribes_and_filters_lobby() {
        assert_eq!(
            infer_required_tribes("dragon_end_of_turn", &[]),
            vec!["Dragon".to_string()]
        );
        assert_eq!(
            infer_required_tribes("neutral_tea_set", &[]),
            Vec::<String>::new()
        );
        assert_eq!(
            infer_required_tribes("custom_comp", &["mech".to_string(), "beast".to_string()]),
            vec!["Mech".to_string(), "Beast".to_string()]
        );

        let db = parse_comp_feeds(sample_stats_json().as_bytes(), None, 1).unwrap();
        let dragon = db.entries.iter().find(|e| e.comp_id == "dragon_end_of_turn").unwrap();
        let neutral = db.entries.iter().find(|e| e.comp_id == "neutral_tea_set").unwrap();

        let empty_lobby = HashSet::new();
        assert!(dragon.is_playable_in_lobby(&empty_lobby));
        assert!(neutral.is_playable_in_lobby(&empty_lobby));

        let no_dragons: HashSet<String> = ["Beast", "Mech"].iter().map(|s| s.to_string()).collect();
        assert!(!dragon.is_playable_in_lobby(&no_dragons));
        assert!(neutral.is_playable_in_lobby(&no_dragons));

        let with_dragons: HashSet<String> = ["Dragon", "Mech"].iter().map(|s| s.to_string()).collect();
        assert!(dragon.is_playable_in_lobby(&with_dragons));
    }

    #[test]
    fn prettifies_comp_ids() {
        assert_eq!(prettify_comp_id("murloc_apm"), "Murloc APM");
        assert_eq!(
            prettify_comp_id("beast_goldrinn's_blessing"),
            "Beast Goldrinn's Blessing"
        );
    }
}
