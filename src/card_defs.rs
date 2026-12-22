use crate::config::{data_dir, write_atomic};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const HSJSON_LATEST_URL: &str = "https://api.hearthstonejson.com/v1/latest/enUS/cards.json";
const CACHE_SCHEMA_VERSION: u32 = 4;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuffKind {
    SpellPower,
    ExtraGold,
    BloodGem,
    UndeadAttack,
}

impl BuffKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::SpellPower => "TAVERN SPELL BUFF",
            Self::ExtraGold => "EXTRA GOLD",
            Self::BloodGem => "BLOOD GEM BUFF",
            Self::UndeadAttack => "UNDEAD ATTACK BUFF",
        }
    }
}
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
    "Poisonous",
    "Windfury",
    "Magnetic",
    "Spellcraft",
    "Cleave",
    "Stealth",
];

/// Compact chip labels matching `ALL_EFFECT_FILTERS` for inline overlay filtering.
#[allow(dead_code)]
pub fn effect_short_label(effect: &str) -> &'static str {
    match effect {
        "All Effects" => "All",
        "Battlecry" => "BC",
        "Deathrattle" => "DR",
        "End of Turn" => "EoT",
        "Start of Combat" => "SoC",
        "Rally" => "RLY",
        "Avenge" => "AVG",
        "Divine Shield" => "DS",
        "Taunt" => "T",
        "Reborn" => "RB",
        "Venomous" => "VNM",
        "Poisonous" => "PSN",
        "Windfury" => "WF",
        "Magnetic" => "MAG",
        "Spellcraft" => "SC",
        "Cleave" => "CLV",
        "Stealth" => "STL",
        _ => "?",
    }
}

/// Strips Hearthstone XML/formatting tokens (`<b>`, `[x]`, `|4(a,b)`, `@`, `$`, `#`, `{0}`)
/// and collapses whitespace into a crisp single-line string.
pub fn clean_card_text(raw: &str) -> String {
    // Pass 1: drop <...> tags (if unclosed '<', treat literally to avoid eating rest of text)
    let mut no_tags = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '<' {
            if let Some(close_rel) = chars[i + 1..].iter().position(|&c| c == '>') {
                let next_idx = i + close_rel + 2;
                let next_is_word = chars.get(next_idx).is_some_and(|c| c.is_alphanumeric());
                if next_is_word && !no_tags.ends_with(' ') && !no_tags.is_empty() {
                    let prev = no_tags.chars().last().unwrap_or(' ');
                    if prev.is_alphanumeric() || prev == ':' {
                        no_tags.push(' ');
                    }
                }
                i = next_idx;
                continue;
            }
        }
        if ch == '|' && i + 2 < chars.len() && chars[i + 1] == '4' && chars[i + 2] == '(' {
            if let Some(close_rel) = chars[i + 3..].iter().position(|&c| c == ')') {
                let inner: String = chars[i + 3..i + 3 + close_rel].iter().collect();
                if let Some((singular, _plural)) = inner.split_once(',') {
                    no_tags.push_str(singular);
                } else {
                    no_tags.push_str(&inner);
                }
                i += close_rel + 4;
                continue;
            }
        }
        match ch {
            '\n' | '\r' | '\t' => no_tags.push(' '),
            '$' | '#' | '@' | '_' => {}
            _ => no_tags.push(ch),
        }
        i += 1;
    }

    let stripped = no_tags.replace("[x]", "");
    let mut out = String::with_capacity(stripped.len());
    let mut prev_space = true;
    for ch in stripped.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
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
    #[serde(default)]
    pub clean_text: String,
}

impl CardInfo {
    fn populate_derived(&mut self) {
        self.clean_text = clean_card_text(&self.text);
        self.cleave = detect_cleave(&self.clean_text);
    }

    pub fn display_text(&self) -> &str {
        if !self.clean_text.is_empty() || self.text.is_empty() {
            &self.clean_text
        } else {
            &self.text
        }
    }

    pub fn matches_effect(&self, effect: &str) -> bool {
        if effect.is_empty() || effect == "All Effects" {
            return true;
        }
        let lower = self.display_text().to_ascii_lowercase();
        match effect {
            "Battlecry" => lower.contains("battlecry"),
            "Deathrattle" => self.deathrattle || lower.contains("deathrattle"),
            "End of Turn" => {
                lower.contains("end of your turn")
                    || lower.contains("end of turn")
                    || lower.contains("end of each turn")
            }
            "Start of Combat" => lower.contains("start of combat"),
            "Rally" => lower.contains("rally"),
            "Avenge" => lower.contains("avenge"),
            "Divine Shield" => self.divine_shield || lower.contains("divine shield"),
            "Taunt" => self.taunt || lower.contains("taunt"),
            "Reborn" => self.reborn || lower.contains("reborn"),
            "Venomous" => self.venomous || lower.contains("venomous"),
            "Poisonous" => self.poisonous || lower.contains("poisonous"),
            "Windfury" => self.windfury || self.mega_windfury || lower.contains("windfury"),
            "Magnetic" => lower.contains("magnetic"),
            "Spellcraft" => lower.contains("spellcraft"),
            "Cleave" => self.cleave,
            "Stealth" => self.stealth || lower.contains("stealth"),
            _ => false,
        }
    }

    pub fn keyword_tags(&self) -> Vec<&'static str> {
        let mut tags = Vec::new();
        let lower = self.display_text().to_ascii_lowercase();
        if lower.contains("battlecry") {
            tags.push("BC");
        }
        if self.deathrattle || lower.contains("deathrattle") {
            tags.push("DR");
        }
        if lower.contains("end of your turn")
            || lower.contains("end of turn")
            || lower.contains("end of each turn")
        {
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
        if lower.contains("magnetic") {
            tags.push("MAG");
        }
        if lower.contains("spellcraft") {
            tags.push("SC");
        }
        if self.taunt || lower.contains("taunt") {
            tags.push("T");
        }
        if self.divine_shield || lower.contains("divine shield") {
            tags.push("DS");
        }
        if self.reborn || lower.contains("reborn") {
            tags.push("RB");
        }
        if self.poisonous || lower.contains("poisonous") {
            tags.push("PSN");
        } else if self.venomous || lower.contains("venomous") {
            tags.push("VNM");
        }
        if self.mega_windfury {
            tags.push("MWF");
        } else if self.windfury || lower.contains("windfury") {
            tags.push("WF");
        }
        if self.cleave {
            tags.push("CLV");
        }
        if self.stealth || lower.contains("stealth") {
            tags.push("STL");
        }
        tags
    }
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
}

impl CardDb {
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn get(&self, card_id: &str) -> Option<&CardInfo> {
        self.by_id.get(card_id)
    }

    pub fn id_from_dbf(&self, dbf_id: u32) -> Option<&str> {
        if dbf_id == 0 {
            return None;
        }
        self.by_id
            .values()
            .find(|c| c.dbf_id == dbf_id)
            .map(|c| c.id.as_str())
    }

    pub fn name_of<'a>(&'a self, card_id: &'a str) -> &'a str {
        self.by_id
            .get(card_id)
            .map(|c| c.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(card_id)
    }

    /// Returns Battlegrounds pool minions filtered by tier limit, active lobby tribes,
    /// effect filter, and search query (matched against cleaned text).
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
                let is_all_tribe =
                    c.race == 26 || c.subsets.iter().any(|s| s.eq_ignore_ascii_case("All"));
                if !active_tribes.is_empty() && !c.subsets.is_empty() && !is_all_tribe {
                    if !c.subsets.iter().any(|s| active_tribes.contains(s)) {
                        return false;
                    }
                }
                if let Some(tribe) = tribe_filter {
                    if tribe == "Neutral" {
                        if !c.subsets.is_empty() || is_all_tribe {
                            return false;
                        }
                    } else if !is_all_tribe
                        && !c.subsets.iter().any(|s| s.eq_ignore_ascii_case(tribe))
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
                        || c.display_text().to_ascii_lowercase().contains(&q)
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

    /// Returns non-golden BG pool minions in the active lobby tribes that grant a given scaling buff.
    pub fn buff_source_minions(
        &self,
        kind: BuffKind,
        include_t7: bool,
        active_tribes: &HashSet<String>,
        is_duos: bool,
    ) -> Vec<&CardInfo> {
        let mut out: Vec<&CardInfo> = self
            .by_id
            .values()
            .filter(|c| {
                let is_timewarped = c.card_type == 4
                    && c.name.to_ascii_lowercase().starts_with("timewarped ");
                if !(c.is_bacon_pool_minion || is_timewarped) || c.is_golden {
                    return false;
                }
                if !include_t7 && c.tech_level >= 7 {
                    return false;
                }
                if !is_duos && c.id.starts_with("BGDUO") {
                    return false;
                }
                if !active_tribes.is_empty() && !c.subsets.is_empty() {
                    let matches_tribe = c
                        .subsets
                        .iter()
                        .any(|s| s == "All" || active_tribes.contains(s));
                    if !matches_tribe {
                        return false;
                    }
                }
                let lower = c.clean_text.to_ascii_lowercase();
                match kind {
                    BuffKind::SpellPower => {
                        lower.contains("tavern spell")
                            && (lower.contains("give an extra") || lower.contains("extra +"))
                            && !lower.contains("elementals in the tavern")
                    }
                    BuffKind::ExtraGold => {
                        lower.contains("maximum gold")
                            || lower.contains("extra gold")
                            || lower.contains("sells for 5 gold")
                            || (lower.contains("gain")
                                && lower.contains("gold")
                                && !lower.contains("golden")
                                && !lower.contains("spend"))
                    }
                    BuffKind::BloodGem => {
                        lower.contains("blood gem")
                            && (lower.contains("extra") || lower.contains("additional"))
                    }
                    BuffKind::UndeadAttack => {
                        lower.contains("undead") && lower.contains("attack this game")
                    }
                }
            })
            .collect();
        // Sort regular pool minions first, then Timewarped Tavern minions
        out.sort_by_key(|a| {
            let tw = a.name.to_ascii_lowercase().starts_with("timewarped ");
            (tw, a.tech_level, a.name.clone())
        });
        out
    }

    fn from_cache(cache: CardCacheFile) -> Self {
        let mut by_id = HashMap::with_capacity(cache.cards.len());
        for mut card in cache.cards {
            if card.clean_text.is_empty() && !card.text.is_empty() {
                card.populate_derived();
            }
            by_id.insert(card.id.clone(), card);
        }
        Self {
            source_label: cache.source,
            build: cache.build,
            by_id,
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
                let schema_ok = cache.schema_version == CACHE_SCHEMA_VERSION;
                let fresh_for_xml = xml_mtime == 0 || cache.source_mtime_unix >= xml_mtime;
                let age_secs = now_unix().saturating_sub(cache.updated_unix);
                let net_fresh = cache.source == "HearthstoneJSON" && age_secs < 7 * 24 * 3600;
                if schema_ok
                    && !cache.cards.is_empty()
                    && (fresh_for_xml || (xml_mtime == 0 && net_fresh))
                {
                    return Ok(Self::from_cache(cache));
                }
            }
        }

        if let Some(xml_path) = local_xml {
            if xml_path.exists() {
                let cache = parse_card_defs_xml(xml_path, xml_mtime)?;
                if let Err(e) = save_cache(&cache_path, &cache) {
                    eprintln!("Warning: failed to save CardDefs cache: {e}");
                }
                return Ok(Self::from_cache(cache));
            }
        }

        if allow_fetch {
            let cache = fetch_hearthstone_json()?;
            if let Err(e) = save_cache(&cache_path, &cache) {
                eprintln!("Warning: failed to save CardDefs cache: {e}");
            }
            return Ok(Self::from_cache(cache));
        }

        Err("No CardDefs found locally and auto-fetch is disabled".to_string())
    }

    pub fn refresh_from_network() -> Result<Self, String> {
        let cache = fetch_hearthstone_json()?;
        if let Err(e) = save_cache(&Self::cache_path(), &cache) {
            eprintln!("Warning: failed to save CardDefs cache: {e}");
        }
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
        if let Err(e) = save_cache(&Self::cache_path(), &cache) {
            eprintln!("Warning: failed to save CardDefs cache: {e}");
        }
        Ok(Self::from_cache(cache))
    }
}

fn save_cache(path: &Path, cache: &CardCacheFile) -> Result<(), String> {
    let data = serde_json::to_vec(cache).map_err(|e| format!("serialize cache: {e}"))?;
    write_atomic(path, &data)
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn detect_cleave(clean_text: &str) -> bool {
    let lower = clean_text.to_ascii_lowercase();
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
        "ALL" => Some("All"),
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
                        if let Some(info) = current.as_mut() {
                            match cur_tag_name.as_deref() {
                                Some("CARDNAME") => info.name.clear(),
                                Some("CARDTEXT") => info.text.clear(),
                                _ => {}
                            }
                        }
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
                            Some("CARDNAME") => info.name.push_str(&text),
                            Some("CARDTEXT") => info.text.push_str(&text),
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if in_en_us {
                    if let Some(info) = current.as_mut() {
                        let resolved: Option<String> = if let Ok(Some(ch)) = r.resolve_char_ref() {
                            Some(ch.to_string())
                        } else {
                            match r.as_ref() {
                                "lt" => Some("<".into()),
                                "gt" => Some(">".into()),
                                "amp" => Some("&".into()),
                                "quot" => Some("\"".into()),
                                "apos" => Some("'".into()),
                                _ => None,
                            }
                        };
                        if let Some(s) = resolved {
                            match cur_tag_name.as_deref() {
                                Some("CARDNAME") => info.name.push_str(&s),
                                Some("CARDTEXT") => info.text.push_str(&s),
                                _ => {}
                            }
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
                            info.populate_derived();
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

fn race_from_hsjson(name: &str) -> (u32, Option<&'static str>) {
    match name {
        "BEAST" => (20, Some("Beast")),
        "DEMON" => (15, Some("Demon")),
        "DRAGON" => (24, Some("Dragon")),
        "ELEMENTAL" => (18, Some("Elemental")),
        "MECHANICAL" => (17, Some("Mech")),
        "MURLOC" => (14, Some("Murloc")),
        "NAGA" => (92, Some("Naga")),
        "PIRATE" => (23, Some("Pirate")),
        "QUILBOAR" => (43, Some("Quilboar")),
        "UNDEAD" => (11, Some("Undead")),
        "ABERRATION" => (126, Some("Aberration")),
        "ALL" => (26, Some("All")),
        _ => (0, None),
    }
}

fn fetch_hearthstone_json() -> Result<CardCacheFile, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();

    let body = agent
        .get(HSJSON_LATEST_URL)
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
        let mut primary_race = 0u32;
        let mut subsets = Vec::new();
        for r in &c.races {
            let (code, label) = race_from_hsjson(r);
            if primary_race == 0 && code != 0 {
                primary_race = code;
            }
            if let Some(l) = label {
                if !subsets.iter().any(|s: &String| s == l) {
                    subsets.push(l.to_string());
                }
            }
        }
        let mut info = CardInfo {
            is_golden: c.id.ends_with("_G"),
            is_bacon_pool_minion: c.is_bg_pool,
            subsets,
            cleave: false,
            id: c.id,
            dbf_id: c.dbf_id,
            name: c.name,
            card_type,
            atk: c.attack,
            health: c.health,
            tech_level: c.tech_level,
            race: primary_race,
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
            clean_text: String::new(),
        };
        info.populate_derived();
        cards.push(info);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_card_text_handles_tags_plural_and_spaces() {
        let raw = "[x]<b>Battlecry:</b>   Summon $2\n<b>|4(Tentacle,Tentacles)</b>.  <unclosed";
        let out = clean_card_text(raw);
        assert_eq!(out, "Battlecry: Summon 2 Tentacle. <unclosed");
    }

    #[test]
    fn matches_effect_separates_venomous_and_poisonous_and_rejects_unknown() {
        let mut c = CardInfo {
            text: "<b>Venomous</b>. At the end of each turn, gain +1/+1.".into(),
            venomous: true,
            ..Default::default()
        };
        c.populate_derived();
        assert!(c.matches_effect("Venomous"));
        assert!(!c.matches_effect("Poisonous"));
        assert!(c.matches_effect("End of Turn"));
        assert!(!c.matches_effect("NonexistentEffect"));
        assert!(c.keyword_tags().contains(&"EoT"));
        assert!(c.keyword_tags().contains(&"VNM"));
    }

    #[test]
    fn all_tribe_minion_matches_every_tribe_filter() {
        let mut db = CardDb::default();
        let mut amalg = CardInfo {
            id: "AMALG".into(),
            name: "Amalgam".into(),
            card_type: 4,
            tech_level: 2,
            race: 26,
            is_bacon_pool_minion: true,
            subsets: vec!["All".into()],
            ..Default::default()
        };
        amalg.populate_derived();
        db.by_id.insert("AMALG".into(), amalg);
        let active: HashSet<String> = ["Beast".into()].into_iter().collect();
        let res = db.battlegrounds_pool(false, &active, None, Some("Beast"), None, "");
        assert_eq!(res.len(), 1);
        let neutral = db.battlegrounds_pool(false, &active, None, Some("Neutral"), None, "");
        assert!(neutral.is_empty());
    }
}
