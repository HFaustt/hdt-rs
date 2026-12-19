use crate::config::data_dir;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const HSJSON_LATEST_URL: &str = "https://api.hearthstonejson.com/v1/latest/enUS/cards.json";
const CACHE_SCHEMA_VERSION: u32 = 2;

pub const ALL_BG_TRIBES: &[&str] = &[
    "Beast",
    "Demon",
    "Dragon",
    "Elemental",
    "Mech",
    "Murloc",
    "Naga",
    "Pirate",
    "Quilboar",
    "Undead",
    "Aberration",
];

pub const ALL_EFFECT_FILTERS: &[&str] = &[
    "All Effects",
    "Battlecry",
    "Deathrattle",
    "End of Turn",
    "Start of Combat",
    "Rally",
    "Avenge",
    "Divine Shield",
    "Taunt",
    "Reborn",
    "Venomous",
    "Windfury",
    "Magnetic",
    "Spellcraft",
];

/// Strips Hearthstone XML/formatting tokens (`<b>`, `[x]`, `@`, `$`, newlines) for crisp UI display.
pub fn clean_card_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            '\n' | '\r' => {
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                }
            }
            '$' | '#' | '@' => {}
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("[x]", "")
        .replace("  ", " ")
        .trim()
        .to_string()
}

impl CardInfo {
    pub fn matches_effect(&self, effect: &str) -> bool {
        if effect.is_empty() || effect == "All Effects" {
            return true;
        }
        let lower = clean_card_text(&self.text).to_ascii_lowercase();
        match effect {
            "Battlecry" => lower.contains("battlecry"),
            "Deathrattle" => self.deathrattle || lower.contains("deathrattle"),
            "End of Turn" => lower.contains("end of your turn") || lower.contains("end of turn"),
            "Start of Combat" => lower.contains("start of combat"),
            "Rally" => lower.contains("rally"),
            "Avenge" => lower.contains("avenge"),
            "Divine Shield" => self.divine_shield || lower.contains("divine shield"),
            "Taunt" => self.taunt || lower.contains("taunt"),
            "Reborn" => self.reborn || lower.contains("reborn"),
            "Venomous" => self.venomous || self.poisonous || lower.contains("venomous") || lower.contains("poisonous"),
            "Windfury" => self.windfury || self.mega_windfury || lower.contains("windfury"),
            "Magnetic" => lower.contains("magnetic"),
            "Spellcraft" => lower.contains("spellcraft"),
            _ => true,
        }
    }

    pub fn keyword_tags(&self) -> Vec<&'static str> {
        let mut tags = Vec::new();
        let lower = clean_card_text(&self.text).to_ascii_lowercase();
        if lower.contains("battlecry") {
            tags.push("BC");
        }
        if self.deathrattle || lower.contains("deathrattle") {
            tags.push("DR");
        }
        if lower.contains("end of your turn") || lower.contains("end of turn") {
            tags.push("EoT");
        }
        if lower.contains("start of combat") {
            tags.push("SoC");
        }
        if lower.contains("avenge") {
            tags.push("AVG");
        }
        if lower.contains("rally") {
            tags.push("RLY");
        }
        if self.taunt {
            tags.push("T");
        }
        if self.divine_shield {
            tags.push("DS");
        }
        if self.reborn {
            tags.push("RB");
        }
        if self.venomous || self.poisonous {
            tags.push("VNM");
        }
        if self.windfury {
            tags.push("WF");
        }
        tags
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CardInfo {
    pub id: String,
    pub dbf_id: u32,
    pub name: String,
    pub card_type: u32, // 3=Hero, 4=Minion, 5=Spell, 10=HeroPower
    pub atk: i32,
    pub health: i32,
    pub tech_level: u8,
    pub race: u32,
    pub is_golden: bool,
    #[serde(default)]
    pub is_bacon_pool_minion: bool,
    #[serde(default)]
    pub subsets: Vec<String>,
    pub taunt: bool,
    pub divine_shield: bool,
    pub poisonous: bool,
    pub venomous: bool,
    pub reborn: bool,
    pub windfury: bool,
    pub mega_windfury: bool,
    pub stealth: bool,
    pub cleave: bool,
    pub deathrattle: bool,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CardCacheFile {
    #[serde(default)]
    schema_version: u32,
    source: String,
    build: String,
    updated_unix: u64,
    source_mtime_unix: u64,
    cards: Vec<CardInfo>,
}

#[derive(Debug, Clone, Default)]
pub struct CardDb {
    pub source_label: String,
    pub build: String,
    by_id: HashMap<String, CardInfo>,
    #[allow(dead_code)]
    by_dbf: HashMap<u32, String>,
}

impl CardDb {
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    pub fn get(&self, card_id: &str) -> Option<&CardInfo> {
        self.by_id.get(card_id)
    }

    #[allow(dead_code)]
    pub fn get_by_dbf(&self, dbf_id: u32) -> Option<&CardInfo> {
        self.by_dbf.get(&dbf_id).and_then(|id| self.by_id.get(id))
    }

    pub fn name_of<'a>(&'a self, card_id: &'a str) -> &'a str {
        self.by_id
            .get(card_id)
            .map(|c| c.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(card_id)
    }

    /// Returns Battlegrounds pool minions filtered by tier limit and optionally by active lobby tribes.
    pub fn battlegrounds_pool(
        &self,
        include_tier_7: bool,
        active_tribes: &HashSet<String>,
        tier_filter: Option<u8>,
        tribe_filter: Option<&str>,
        effect_filter: Option<&str>,
        search: &str,
    ) -> Vec<&CardInfo> {
        let max_tier = if include_tier_7 { 7 } else { 6 };
        let q = search.trim().to_ascii_lowercase();
        let mut out: Vec<&CardInfo> = self
            .by_id
            .values()
            .filter(|c| {
                if !c.is_bacon_pool_minion || c.is_golden || c.card_type != 4 {
                    return false;
                }
                if c.tech_level == 0 || c.tech_level > max_tier {
                    return false;
                }
                if let Some(tf) = tier_filter {
                    if c.tech_level != tf {
                        return false;
                    }
                }
                if !active_tribes.is_empty() && !c.subsets.is_empty() {
                    if !c.subsets.iter().any(|s| active_tribes.contains(s)) {
                        return false;
                    }
                }
                if let Some(tribe) = tribe_filter {
                    if tribe == "Neutral" {
                        if !c.subsets.is_empty() {
                            return false;
                        }
                    } else if !c.subsets.iter().any(|s| s.eq_ignore_ascii_case(tribe))
                        && !race_label(c.race).eq_ignore_ascii_case(tribe)
                    {
                        return false;
                    }
                }
                if let Some(eff) = effect_filter {
                    if !c.matches_effect(eff) {
                        return false;
                    }
                }
                if !q.is_empty() {
                    let hit = c.name.to_ascii_lowercase().contains(&q)
                        || c.text.to_ascii_lowercase().contains(&q)
                        || c.subsets.iter().any(|s| s.to_ascii_lowercase().contains(&q));
                    if !hit {
                        return false;
                    }
                }
                true
            })
            .collect();
        out.sort_by(|a, b| a.tech_level.cmp(&b.tech_level).then_with(|| a.name.cmp(&b.name)));
        out
    }

    fn from_cache(cache: CardCacheFile) -> Self {
        let mut by_id = HashMap::with_capacity(cache.cards.len());
        let mut by_dbf = HashMap::with_capacity(cache.cards.len());
        for card in cache.cards {
            if card.dbf_id > 0 {
                by_dbf.insert(card.dbf_id, card.id.clone());
            }
            by_id.insert(card.id.clone(), card);
        }
        Self {
            source_label: cache.source,
            build: cache.build,
            by_id,
            by_dbf,
        }
    }

    pub fn cache_path() -> PathBuf {
        data_dir().join("cards_cache.json")
    }

    pub fn load(local_xml: Option<&Path>, allow_fetch: bool) -> Result<Self, String> {
        let cache_path = Self::cache_path();
        let xml_mtime = local_xml
            .and_then(|p| fs::metadata(p).ok())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        if let Ok(bytes) = fs::read(&cache_path) {
            if let Ok(cache) = serde_json::from_slice::<CardCacheFile>(&bytes) {
                let schema_ok = cache.schema_version >= CACHE_SCHEMA_VERSION;
                let fresh_for_xml = xml_mtime == 0 || cache.source_mtime_unix >= xml_mtime;
                if schema_ok
                    && !cache.cards.is_empty()
                    && (fresh_for_xml || cache.source == "HearthstoneJSON")
                {
                    return Ok(Self::from_cache(cache));
                }
            }
        }

        if let Some(xml_path) = local_xml {
            if xml_path.exists() {
                let cache = parse_card_defs_xml(xml_path, xml_mtime)?;
                let _ = save_cache(&cache_path, &cache);
                return Ok(Self::from_cache(cache));
            }
        }

        if allow_fetch {
            let cache = fetch_hearthstone_json()?;
            let _ = save_cache(&cache_path, &cache);
            return Ok(Self::from_cache(cache));
        }

        Err("No CardDefs found locally and auto-fetch is disabled".to_string())
    }

    pub fn refresh_from_network() -> Result<Self, String> {
        let cache = fetch_hearthstone_json()?;
        let _ = save_cache(&Self::cache_path(), &cache);
        Ok(Self::from_cache(cache))
    }

    pub fn rebuild_from_local_xml(xml_path: &Path) -> Result<Self, String> {
        let mtime = fs::metadata(xml_path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let cache = parse_card_defs_xml(xml_path, mtime)?;
        let _ = save_cache(&Self::cache_path(), &cache);
        Ok(Self::from_cache(cache))
    }
}

fn save_cache(path: &Path, cache: &CardCacheFile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create cache dir: {e}"))?;
    }
    let data = serde_json::to_vec(cache).map_err(|e| format!("serialize cache: {e}"))?;
    fs::write(path, data).map_err(|e| format!("write cache: {e}"))?;
    Ok(())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn detect_cleave(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("also damages the minions next to")
        || lower.contains("damages adjacent minions")
}

pub fn normalize_subset_tag(tag: &str) -> Option<&'static str> {
    let raw = tag.strip_prefix("BACON_SUBSET_")?;
    match raw {
        "BEAST" => Some("Beast"),
        "DEMON" => Some("Demon"),
        "DRAGON" => Some("Dragon"),
        "ELEMENTAL" | "ELEMENTALS" => Some("Elemental"),
        "MECH" => Some("Mech"),
        "MURLOC" => Some("Murloc"),
        "NAGA" => Some("Naga"),
        "PIRATE" => Some("Pirate"),
        "QUILBOAR" | "QUILLBOAR" => Some("Quilboar"),
        "UNDEAD" => Some("Undead"),
        "ABERRATION" => Some("Aberration"),
        _ => None,
    }
}

fn parse_card_defs_xml(path: &Path, source_mtime_unix: u64) -> Result<CardCacheFile, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut reader = Reader::from_reader(BufReader::with_capacity(256 * 1024, file));
    reader.config_mut().trim_text(true);

    let mut buf = Vec::with_capacity(8192);
    let mut cards = Vec::with_capacity(16000);
    let mut build = String::new();

    let mut current: Option<CardInfo> = None;
    let mut cur_tag_name: Option<String> = None;
    let mut in_en_us = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                "CardDefs" => {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == "build" {
                            build = attr.value.into_owned();
                        }
                    }
                }
                "Entity" => {
                    let mut info = CardInfo::default();
                    for attr in e.attributes().flatten() {
                        match attr.key.as_ref() {
                            "CardID" => info.id = attr.value.into_owned(),
                            "ID" => info.dbf_id = attr.value.parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                    if info.id.ends_with("_G") {
                        info.is_golden = true;
                    }
                    current = Some(info);
                }
                "Tag" => {
                    if let Some(info) = current.as_mut() {
                        let mut tname = String::new();
                        let mut val = String::new();
                        for attr in e.attributes().flatten() {
                            match attr.key.as_ref() {
                                "name" => tname = attr.value.into_owned(),
                                "value" => val = attr.value.into_owned(),
                                _ => {}
                            }
                        }
                        if !val.is_empty() {
                            apply_xml_tag(info, &tname, &val);
                        }
                        cur_tag_name = Some(tname);
                    }
                }
                "enUS" => {
                    if cur_tag_name.as_deref() == Some("CARDNAME")
                        || cur_tag_name.as_deref() == Some("CARDTEXT")
                    {
                        in_en_us = true;
                    }
                }
                _ => {}
            },
            Ok(Event::Empty(e)) => {
                if e.name().as_ref() == "Tag" {
                    if let Some(info) = current.as_mut() {
                        let mut tname = String::new();
                        let mut val = String::new();
                        for attr in e.attributes().flatten() {
                            match attr.key.as_ref() {
                                "name" => tname = attr.value.into_owned(),
                                "value" => val = attr.value.into_owned(),
                                _ => {}
                            }
                        }
                        if !val.is_empty() {
                            apply_xml_tag(info, &tname, &val);
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if in_en_us {
                    if let Some(info) = current.as_mut() {
                        let text = t.xml10_content().into_owned();
                        match cur_tag_name.as_deref() {
                            Some("CARDNAME") => info.name = text,
                            Some("CARDTEXT") => info.text = text,
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                "enUS" => in_en_us = false,
                "Tag" => {
                    cur_tag_name = None;
                    in_en_us = false;
                }
                "Entity" => {
                    if let Some(mut info) = current.take() {
                        if !info.id.is_empty() && !info.name.is_empty() {
                            info.cleave = detect_cleave(&info.text);
                            cards.push(info);
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML parse error at {}: {e}", reader.error_position())),
            _ => {}
        }
        buf.clear();
    }

    Ok(CardCacheFile {
        schema_version: CACHE_SCHEMA_VERSION,
        source: format!(
            "Local CardDefs ({})",
            path.file_name().unwrap_or_default().to_string_lossy()
        ),
        build,
        updated_unix: now_unix(),
        source_mtime_unix,
        cards,
    })
}

fn apply_xml_tag(info: &mut CardInfo, name: &str, val: &str) {
    let n = val.parse::<i32>().unwrap_or(0);
    if let Some(tribe) = normalize_subset_tag(name) {
        if n != 0 && !info.subsets.iter().any(|s| s == tribe) {
            info.subsets.push(tribe.to_string());
        }
        return;
    }
    match name {
        "ATK" => info.atk = n,
        "HEALTH" => info.health = n,
        "CARDTYPE" => info.card_type = n.max(0) as u32,
        "CARDRACE" => info.race = n.max(0) as u32,
        "TECH_LEVEL" => info.tech_level = n.clamp(0, 10) as u8,
        "IS_BACON_POOL_MINION" => info.is_bacon_pool_minion = n != 0,
        "TAUNT" => info.taunt = n != 0,
        "DIVINE_SHIELD" => info.divine_shield = n != 0,
        "POISONOUS" => info.poisonous = n != 0,
        "VENOMOUS" => info.venomous = n != 0,
        "REBORN" => info.reborn = n != 0,
        "WINDFURY" => {
            info.windfury = n >= 1;
            info.mega_windfury = n >= 3;
        }
        "STEALTH" => info.stealth = n != 0,
        "DEATHRATTLE" => info.deathrattle = n != 0,
        "BACON_TRIPLED_BASE_MINION_ID" => {
            if n > 0 {
                info.is_golden = true;
            }
        }
        _ => {}
    }
}

#[derive(Deserialize)]
struct HsJsonCard {
    id: String,
    #[serde(default, rename = "dbfId")]
    dbf_id: u32,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    card_type: String,
    #[serde(default)]
    attack: i32,
    #[serde(default)]
    health: i32,
    #[serde(default, rename = "techLevel")]
    tech_level: u8,
    #[serde(default)]
    text: String,
    #[serde(default)]
    mechanics: Vec<String>,
    #[serde(default, rename = "isBattlegroundsPoolMinion")]
    is_bg_pool: bool,
    #[serde(default)]
    races: Vec<String>,
}

fn fetch_hearthstone_json() -> Result<CardCacheFile, String> {
    let body = ureq::get(HSJSON_LATEST_URL)
        .call()
        .map_err(|e| format!("HearthstoneJSON request failed: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("read HearthstoneJSON response: {e}"))?;

    let raw: Vec<HsJsonCard> =
        serde_json::from_str(&body).map_err(|e| format!("parse HearthstoneJSON: {e}"))?;

    let mut cards = Vec::with_capacity(raw.len());
    for c in raw {
        if c.id.is_empty() || c.name.is_empty() {
            continue;
        }
        let card_type = match c.card_type.as_str() {
            "HERO" => 3,
            "MINION" => 4,
            "SPELL" => 5,
            "HERO_POWER" => 10,
            _ => 0,
        };
        let has = |m: &str| c.mechanics.iter().any(|x| x == m);
        let subsets = c
            .races
            .iter()
            .filter_map(|r| match r.as_str() {
                "BEAST" => Some("Beast".to_string()),
                "DEMON" => Some("Demon".to_string()),
                "DRAGON" => Some("Dragon".to_string()),
                "ELEMENTAL" => Some("Elemental".to_string()),
                "MECHANICAL" => Some("Mech".to_string()),
                "MURLOC" => Some("Murloc".to_string()),
                "NAGA" => Some("Naga".to_string()),
                "PIRATE" => Some("Pirate".to_string()),
                "QUILBOAR" => Some("Quilboar".to_string()),
                "UNDEAD" => Some("Undead".to_string()),
                "ABERRATION" => Some("Aberration".to_string()),
                _ => None,
            })
            .collect();
        cards.push(CardInfo {
            is_golden: c.id.ends_with("_G"),
            is_bacon_pool_minion: c.is_bg_pool,
            subsets,
            cleave: detect_cleave(&c.text),
            id: c.id,
            dbf_id: c.dbf_id,
            name: c.name,
            card_type,
            atk: c.attack,
            health: c.health,
            tech_level: c.tech_level,
            race: 0,
            taunt: has("TAUNT"),
            divine_shield: has("DIVINE_SHIELD"),
            poisonous: has("POISONOUS"),
            venomous: has("VENOMOUS"),
            reborn: has("REBORN"),
            windfury: has("WINDFURY") || has("MEGA_WINDFURY"),
            mega_windfury: has("MEGA_WINDFURY"),
            stealth: has("STEALTH"),
            deathrattle: has("DEATHRATTLE"),
            text: c.text,
        });
    }

    Ok(CardCacheFile {
        schema_version: CACHE_SCHEMA_VERSION,
        source: "HearthstoneJSON".to_string(),
        build: "latest".to_string(),
        updated_unix: now_unix(),
        source_mtime_unix: 0,
        cards,
    })
}

pub fn race_label(race: u32) -> &'static str {
    match race {
        11 | 12 => "Undead",
        14 => "Murloc",
        15 => "Demon",
        17 => "Mech",
        18 => "Elemental",
        20 => "Beast",
        23 => "Pirate",
        24 => "Dragon",
        26 => "All",
        43 => "Quilboar",
        92 => "Naga",
        126 => "Aberration",
        _ => "",
    }
}

pub fn race_short(race_name: &str) -> &'static str {
    match race_name {
        "Beast" => "Bst",
        "Demon" => "Dem",
        "Dragon" => "Drg",
        "Elemental" => "Ele",
        "Mech" => "Mch",
        "Murloc" => "Mrl",
        "Naga" => "Nag",
        "Pirate" => "Pir",
        "Quilboar" => "Qlb",
        "Undead" => "Und",
        "Aberration" => "Abr",
        "All" => "All",
        _ => "",
    }
}
