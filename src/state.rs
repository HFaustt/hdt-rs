use crate::card_defs::{normalize_subset_tag, race_label, CardDb, ALL_BG_TRIBES};
use crate::history::{CompletedMatch, MatchHistory};
use crate::log_parser::{parse_loading_screen_line, parse_power_line, EntityRef, PowerEvent};
use crate::simulator::{simulate_combat_capped, CombatOdds};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BgPhase {
    Menu,
    Mulligan,
    Recruit,
    Combat,
    GameOver,
}

impl BgPhase {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Menu => "Menu",
            Self::Mulligan => "Hero Select",
            Self::Recruit => "Recruit",
            Self::Combat => "Combat",
            Self::GameOver => "Game Over",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MinionSnapshot {
    pub entity_id: i32,
    pub card_id: String,
    pub name: String,
    pub atk: i32,
    pub health: i32,
    pub tech_level: u8,
    pub race: u32,
    pub zone_pos: i32,
    pub is_golden: bool,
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
}

impl MinionSnapshot {
    pub fn badges(&self) -> String {
        let mut s = String::new();
        if self.is_golden {
            s.push('★');
        }
        if self.taunt {
            s.push_str("T ");
        }
        if self.divine_shield {
            s.push_str("DS ");
        }
        if self.poisonous {
            s.push_str("P ");
        } else if self.venomous {
            s.push_str("V ");
        }
        if self.reborn {
            s.push_str("RB ");
        }
        if self.mega_windfury {
            s.push_str("MWF ");
        } else if self.windfury {
            s.push_str("WF ");
        }
        if self.stealth {
            s.push_str("ST ");
        }
        if self.cleave {
            s.push_str("CLV ");
        }
        if self.deathrattle {
            s.push_str("DR ");
        }
        s.trim_end().to_string()
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct LobbyPlayer {
    pub hero_entity_id: i32,
    pub card_id: String,
    pub name: String,
    pub health: i32,
    pub max_health: i32,
    pub armor: i32,
    pub tech_level: u8,
    pub leaderboard_place: u8,
    pub is_local: bool,
    pub is_next_opponent: bool,
    pub last_seen_turn: Option<u32>,
    pub last_seen_board: Vec<MinionSnapshot>,
    pub main_tribe: Option<(String, usize)>,
}

impl LobbyPlayer {
    pub fn total_hp(&self) -> i32 {
        (self.health + self.armor).max(0)
    }

    #[allow(dead_code)]
    pub fn is_alive(&self) -> bool {
        self.health > 0
    }
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub id: i32,
    pub card_id: String,
    pub name: String,
    pub controller: i32,
    pub player_id: i32,
    pub team_id: i32,
    pub account_hi: u64,
    pub account_lo: u64,
    pub zone: String,
    pub zone_pos: i32,
    pub card_type: i32, // 3=HERO, 4=MINION, 5=SPELL, 10=HERO_POWER, 2=PLAYER
    pub atk: i32,
    pub health: i32,
    pub damage: i32,
    pub armor: i32,
    pub tech_level: u8,
    pub race: u32,
    pub hero_entity: i32,
    pub leaderboard_place: u8,
    pub next_opponent_player_id: i32,
    pub is_dummy: bool,
    pub is_golden: bool,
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
    pub playstate: String,
    pub in_combat_hero: bool,
    pub bacon_hero_draftable: bool,
}

impl Default for Entity {
    fn default() -> Self {
        Self {
            id: 0,
            card_id: String::new(),
            name: String::new(),
            controller: 0,
            player_id: 0,
            team_id: 0,
            account_hi: 0,
            account_lo: 0,
            zone: String::new(),
            zone_pos: 0,
            card_type: 0,
            atk: 0,
            health: 0,
            damage: 0,
            armor: 0,
            tech_level: 0,
            race: 0,
            hero_entity: 0,
            leaderboard_place: 0,
            next_opponent_player_id: 0,
            is_dummy: false,
            is_golden: false,
            taunt: false,
            divine_shield: false,
            poisonous: false,
            venomous: false,
            reborn: false,
            windfury: false,
            mega_windfury: false,
            stealth: false,
            cleave: false,
            deathrattle: false,
            playstate: String::new(),
            in_combat_hero: false,
            bacon_hero_draftable: false,
        }
    }
}

impl Entity {
    pub fn apply_card_defaults(&mut self, db: &CardDb) {
        if self.card_id.is_empty() {
            return;
        }
        if let Some(info) = db.get(&self.card_id) {
            if self.name.is_empty() {
                self.name = info.name.clone();
            }
            if self.card_type == 0 {
                self.card_type = info.card_type as i32;
            }
            if self.tech_level == 0 {
                self.tech_level = info.tech_level;
            }
            if self.race == 0 {
                self.race = info.race;
            }
            if info.is_golden {
                self.is_golden = true;
            }
            if info.cleave {
                self.cleave = true;
            }
            if info.deathrattle {
                self.deathrattle = true;
            }
        }
        if self.card_id.ends_with("_G") {
            self.is_golden = true;
        }
    }

    pub fn to_minion_snapshot(&self, db: &CardDb) -> MinionSnapshot {
        let fallback_name = if !self.name.is_empty() {
            self.name.clone()
        } else if !self.card_id.is_empty() {
            db.name_of(&self.card_id).to_string()
        } else {
            format!("Minion #{}", self.id)
        };
        let cleave = self.cleave
            || db
                .get(&self.card_id)
                .map(|c| c.cleave)
                .unwrap_or(false);
        let tech_level = if self.tech_level > 0 {
            self.tech_level
        } else {
            db.get(&self.card_id)
                .map(|c| c.tech_level)
                .unwrap_or(1)
                .max(1)
        };
        MinionSnapshot {
            entity_id: self.id,
            card_id: self.card_id.clone(),
            name: fallback_name,
            atk: self.atk.max(0),
            health: (self.health - self.damage).max(1),
            tech_level,
            race: self.race,
            zone_pos: self.zone_pos,
            is_golden: self.is_golden,
            taunt: self.taunt,
            divine_shield: self.divine_shield,
            poisonous: self.poisonous,
            venomous: self.venomous,
            reborn: self.reborn,
            windfury: self.windfury,
            mega_windfury: self.mega_windfury,
            stealth: self.stealth,
            cleave,
            deathrattle: self.deathrattle,
        }
    }

    pub fn is_shop_hero(&self) -> bool {
        if self.card_type != 3 {
            return false;
        }
        let cid = self.card_id.as_str();
        if cid.is_empty()
            || cid == "TB_BaconShop_HERO_PH"
            || cid == "TB_BaconShopBob"
            || cid.contains("KelThuzad")
            || cid.contains("BaconShop_HERO_KelThuzad")
        {
            return false;
        }
        cid.contains("HERO_") || cid.starts_with("BG")
    }
}

#[derive(Debug, Clone)]
pub struct UiSnapshot {
    pub scene_mode: String,
    pub is_battlegrounds: bool,
    pub is_duos: bool,
    pub phase: BgPhase,
    pub phase_elapsed_secs: u64,
    pub turn: u32,
    pub local_hero_name: String,
    pub local_hp: i32,
    pub local_armor: i32,
    pub local_tech_level: u8,
    pub next_opponent_name: String,
    pub current_opponent_board: Vec<MinionSnapshot>,
    pub current_friendly_board: Vec<MinionSnapshot>,
    pub last_combat_odds: Option<CombatOdds>,
    pub last_opponent_seen_turn: Option<u32>,
    pub lobby: Vec<LobbyPlayer>,
    pub available_tribes: Vec<String>,
    pub banned_tribes: Vec<String>,
    pub damage_cap: Option<i32>,
    pub active_log_session: String,
    pub lines_parsed: u64,
    pub status_message: String,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            scene_mode: "Unknown".into(),
            is_battlegrounds: false,
            is_duos: false,
            phase: BgPhase::Menu,
            phase_elapsed_secs: 0,
            turn: 0,
            local_hero_name: String::new(),
            local_hp: 0,
            local_armor: 0,
            local_tech_level: 1,
            next_opponent_name: String::new(),
            current_opponent_board: Vec::new(),
            current_friendly_board: Vec::new(),
            last_combat_odds: None,
            last_opponent_seen_turn: None,
            lobby: Vec::new(),
            available_tribes: Vec::new(),
            banned_tribes: Vec::new(),
            damage_cap: None,
            active_log_session: String::new(),
            lines_parsed: 0,
            status_message: "Waiting for Hearthstone logs...".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CombatSimJob {
    pub seq: u64,
    pub friendly: Vec<MinionSnapshot>,
    pub opponent: Vec<MinionSnapshot>,
    pub friendly_tier: u8,
    pub opponent_tier: u8,
    pub friendly_hp: i32,
    pub opponent_hp: i32,
    pub turn: u32,
    pub damage_cap: Option<i32>,
    pub is_duos: bool,
    pub available_races: Vec<String>,
}

pub struct GameTracker {
    pub scene_mode: String,
    pub is_battlegrounds: bool,
    pub is_duos: bool,
    pub phase: BgPhase,
    pub phase_started_at: Option<Instant>,
    pub turn: u32,
    pub lines_parsed: u64,
    pub active_log_session: String,

    entities: HashMap<i32, Entity>,
    name_to_entity_id: HashMap<String, i32>,
    game_entity_id: Option<i32>,
    current_block_entity_id: Option<i32>,

    local_player_entity_id: Option<i32>,
    local_player_id: Option<i32>,
    local_player_name: Option<String>,
    bob_player_id: Option<i32>,

    last_seen_boards: HashMap<i32, (u32, Vec<MinionSnapshot>)>,
    last_seen_by_card_id: HashMap<String, (u32, Vec<MinionSnapshot>)>,
    available_tribes: HashSet<String>,
    damage_cap: Option<i32>,

    combat_snapshotted_this_turn: bool,
    combat_opponent_hero_id: Option<i32>,
    current_friendly_board: Vec<MinionSnapshot>,
    current_opponent_board: Vec<MinionSnapshot>,
    pub last_combat_odds: Option<CombatOdds>,
    pub pending_bobs_buddy_job: Option<CombatSimJob>,
    sim_seq: u64,
    last_opponent_seen_turn: Option<u32>,
    match_recorded: bool,

    pub sim_iterations: usize,
    pub status_message: String,
}

impl GameTracker {
    pub fn new(sim_iterations: usize) -> Self {
        Self {
            scene_mode: "Unknown".into(),
            is_battlegrounds: false,
            is_duos: false,
            phase: BgPhase::Menu,
            phase_started_at: None,
            turn: 0,
            lines_parsed: 0,
            active_log_session: String::new(),
            entities: HashMap::new(),
            name_to_entity_id: HashMap::new(),
            game_entity_id: None,
            current_block_entity_id: None,
            local_player_entity_id: None,
            local_player_id: None,
            local_player_name: None,
            bob_player_id: None,
            last_seen_boards: HashMap::new(),
            last_seen_by_card_id: HashMap::new(),
            available_tribes: HashSet::new(),
            damage_cap: None,
            combat_snapshotted_this_turn: false,
            combat_opponent_hero_id: None,
            current_friendly_board: Vec::new(),
            current_opponent_board: Vec::new(),
            last_combat_odds: None,
            pending_bobs_buddy_job: None,
            sim_seq: 0,
            last_opponent_seen_turn: None,
            match_recorded: false,
            sim_iterations,
            status_message: "Watching Hearthstone logs".into(),
        }
    }

    pub fn reset_game(&mut self) {
        self.entities.clear();
        self.name_to_entity_id.clear();
        self.game_entity_id = None;
        self.current_block_entity_id = None;
        self.local_player_entity_id = None;
        self.local_player_id = None;
        self.local_player_name = None;
        self.bob_player_id = None;
        self.last_seen_boards.clear();
        self.last_seen_by_card_id.clear();
        self.available_tribes.clear();
        self.damage_cap = None;
        self.combat_snapshotted_this_turn = false;
        self.combat_opponent_hero_id = None;
        self.current_friendly_board.clear();
        self.current_opponent_board.clear();
        self.last_combat_odds = None;
        self.pending_bobs_buddy_job = None;
        self.last_opponent_seen_turn = None;
        self.match_recorded = false;
        self.is_battlegrounds = self.scene_mode == "BACON";
        self.is_duos = false;
        self.turn = 0;
        self.phase = BgPhase::Mulligan;
        self.phase_started_at = Some(Instant::now());
        self.status_message = "Match started".into();
    }

    pub fn feed_loading_line(&mut self, line: &str) {
        if let Some(PowerEvent::SceneLoaded { curr_mode, .. }) = parse_loading_screen_line(line) {
            self.scene_mode = curr_mode.clone();
            if curr_mode == "BACON" {
                self.is_battlegrounds = true;
                self.phase = BgPhase::Menu;
                self.status_message = "In Battlegrounds menu".into();
            } else if curr_mode == "HUB" || curr_mode == "LOGIN" {
                self.phase = BgPhase::Menu;
                self.status_message = format!("In {curr_mode}");
            }
        }
    }

    pub fn feed_power_line(
        &mut self,
        line: &str,
        db: &CardDb,
        history: Option<&mut MatchHistory>,
    ) {
        let Some(ev) = parse_power_line(line) else {
            return;
        };
        self.lines_parsed += 1;

        match ev {
            PowerEvent::CreateGame => {
                self.reset_game();
            }
            PowerEvent::GameEntity { entity_id } => {
                self.game_entity_id = Some(entity_id);
                self.current_block_entity_id = Some(entity_id);
                let ent = self.entities.entry(entity_id).or_default();
                ent.id = entity_id;
                ent.name = "GameEntity".into();
                self.name_to_entity_id.insert("GameEntity".into(), entity_id);
            }
            PowerEvent::PlayerEntity {
                entity_id,
                player_id,
                account_hi,
                account_lo,
            } => {
                self.current_block_entity_id = Some(entity_id);
                let ent = self.entities.entry(entity_id).or_default();
                ent.id = entity_id;
                ent.player_id = player_id;
                ent.card_type = 2;
                ent.account_hi = account_hi;
                ent.account_lo = account_lo;
                if account_hi != 0 || account_lo != 0 {
                    // In BG, the local human player has a real GameAccountId while Bob's is [hi=0 lo=0].
                    if self.local_player_entity_id.is_none() {
                        self.local_player_entity_id = Some(entity_id);
                        self.local_player_id = Some(player_id);
                    }
                } else {
                    ent.is_dummy = true;
                    self.bob_player_id = Some(player_id);
                }
            }
            PowerEvent::FullEntity { entity_id, card_id } => {
                self.current_block_entity_id = Some(entity_id);
                let ent = self.entities.entry(entity_id).or_default();
                ent.id = entity_id;
                if !card_id.is_empty() {
                    if card_id.starts_with("TB_BaconShop") || card_id.starts_with("BG") {
                        self.is_battlegrounds = true;
                    }
                    ent.card_id = card_id;
                    ent.apply_card_defaults(db);
                }
            }
            PowerEvent::ShowEntity { entity, card_id } => {
                if let Some(eid) = self.resolve_and_seed_entity(&entity, db) {
                    self.current_block_entity_id = Some(eid);
                    if let Some(ent) = self.entities.get_mut(&eid) {
                        if !card_id.is_empty() {
                            if card_id.starts_with("TB_BaconShop") || card_id.starts_with("BG") {
                                self.is_battlegrounds = true;
                            }
                            ent.card_id = card_id;
                            ent.apply_card_defaults(db);
                        }
                    }
                }
            }
            PowerEvent::ChangeEntity { entity, card_id } => {
                if let Some(eid) = self.resolve_and_seed_entity(&entity, db) {
                    self.current_block_entity_id = Some(eid);
                    if let Some(ent) = self.entities.get_mut(&eid) {
                        if !card_id.is_empty() {
                            ent.card_id = card_id;
                            ent.name.clear();
                            ent.apply_card_defaults(db);
                        }
                    }
                }
            }
            PowerEvent::HideEntity { entity, tag, value } => {
                if let Some(eid) = self.resolve_and_seed_entity(&entity, db) {
                    self.apply_tag(eid, &tag, &value, db, None);
                }
            }
            PowerEvent::BlockTag { tag, value } => {
                if let Some(eid) = self.current_block_entity_id {
                    self.apply_tag(eid, &tag, &value, db, None);
                }
            }
            PowerEvent::TagChange { entity, tag, value } => {
                if let Some(eid) = self.resolve_and_seed_entity(&entity, db) {
                    self.apply_tag(eid, &tag, &value, db, history);
                }
            }
            PowerEvent::BlockStart { block_type, .. } => {
                if self.phase == BgPhase::Combat
                    && !self.combat_snapshotted_this_turn
                    && block_type == "ATTACK"
                {
                    self.snapshot_combat_and_simulate(db);
                }
            }
            PowerEvent::BlockEnd => {}
            PowerEvent::SceneLoaded { .. } => {}
        }
    }

    fn resolve_and_seed_entity(&mut self, er: &EntityRef, db: &CardDb) -> Option<i32> {
        match er {
            EntityRef::Id(id) => Some(*id),
            EntityRef::GameEntity => self.game_entity_id,
            EntityRef::Name(name) => {
                if let Some(id) = self.name_to_entity_id.get(name) {
                    return Some(*id);
                }
                // Local player appears under their BattleTag (contains '#') in BG logs;
                // Bob's dummy player entity changes name each combat to the opponent's name!
                let is_local_name = self.local_player_name.as_deref() == Some(name.as_str())
                    || (self.local_player_name.is_none() && name.contains('#'));
                if is_local_name {
                    if let Some(local_eid) = self.local_player_entity_id {
                        self.local_player_name = Some(name.clone());
                        self.name_to_entity_id.insert(name.clone(), local_eid);
                        return Some(local_eid);
                    }
                } else if let Some(bob_pid) = self.bob_player_id {
                    let id = self
                        .entities
                        .values()
                        .find(|e| e.card_type == 2 && e.player_id == bob_pid)
                        .map(|e| e.id)?;
                    return Some(id);
                }
                None
            }
            EntityRef::Detailed {
                entity_name,
                id,
                zone,
                zone_pos,
                card_id,
                player,
            } => {
                let ent = self.entities.entry(*id).or_default();
                ent.id = *id;
                if !entity_name.is_empty() && ent.name.is_empty() {
                    ent.name = entity_name.clone();
                }
                if !zone.is_empty() && ent.zone.is_empty() {
                    ent.zone = zone.clone();
                }
                if *zone_pos > 0 && ent.zone_pos == 0 {
                    ent.zone_pos = *zone_pos;
                }
                if !card_id.is_empty() && ent.card_id.is_empty() {
                    ent.card_id = card_id.clone();
                    ent.apply_card_defaults(db);
                }
                if *player > 0 && ent.controller == 0 {
                    ent.controller = *player;
                }
                Some(*id)
            }
        }
    }

    fn apply_tag(
        &mut self,
        eid: i32,
        tag: &str,
        value: &str,
        db: &CardDb,
        mut history: Option<&mut MatchHistory>,
    ) {
        let is_game_entity = self.game_entity_id == Some(eid);
        let is_local_player = self.local_player_entity_id == Some(eid);
        let num = value.parse::<i32>().unwrap_or(0);

        if let Some(tribe) = normalize_subset_tag(tag) {
            if num != 0 && self.phase != BgPhase::Mulligan {
                let is_minion = self
                    .entities
                    .get(&eid)
                    .map(|e| e.card_type == 4)
                    .unwrap_or(false);
                if is_minion {
                    self.available_tribes.insert(tribe.to_string());
                }
            }
        }

        if tag.starts_with("BACON_") {
            self.is_battlegrounds = true;
            if tag == "BACON_COMBAT_DAMAGE_CAP" && num > 0 {
                self.damage_cap = Some(num);
            }
            if tag == "BACON_DUOS_BOT_ENABLED"
                || tag == "BACON_DUOS_TEAM_MEMBER"
                || (tag == "BACON_MAX_TEAM_SIZE" && num == 2)
            {
                self.is_duos = true;
            }
        } else if tag == "TEAMMATE_HERO_ENTITY" && num > 0 {
            self.is_duos = true;
        }

        // Update entity fields first
        {
            let ent = self.entities.entry(eid).or_default();
            ent.id = eid;
            match tag {
                "CONTROLLER" => ent.controller = num,
                "PLAYER_ID" => ent.player_id = num,
                "TEAM_ID" => ent.team_id = num,
                "ZONE" => ent.zone = value.to_string(),
                "ZONE_POSITION" => ent.zone_pos = num,
                "CARDTYPE" => {
                    ent.card_type = match value {
                        "HERO" => 3,
                        "MINION" => 4,
                        "SPELL" => 5,
                        "HERO_POWER" => 10,
                        "PLAYER" => 2,
                        _ => num,
                    };
                }
                "ATK" => ent.atk = num,
                "HEALTH" => ent.health = num,
                "DAMAGE" => ent.damage = num,
                "ARMOR" => ent.armor = num,
                "TECH_LEVEL" | "PLAYER_TECH_LEVEL" => ent.tech_level = num.clamp(0, 10) as u8,
                "CARDRACE" => ent.race = num.max(0) as u32,
                "HERO_ENTITY" => ent.hero_entity = num,
                "PLAYER_LEADERBOARD_PLACE" => ent.leaderboard_place = num.clamp(0, 8) as u8,
                "NEXT_OPPONENT_PLAYER_ID" => ent.next_opponent_player_id = num,
                "BACON_DUMMY_PLAYER" => {
                    ent.is_dummy = num != 0;
                    if ent.is_dummy && ent.player_id > 0 {
                        self.bob_player_id = Some(ent.player_id);
                    }
                }
                "PREMIUM" => {
                    // Note: card_id ending in _G marks true BG golden triples; keep that distinct.
                }
                "BACON_TRIPLED_BASE_MINION_ID" => {
                    if num > 0 {
                        ent.is_golden = true;
                    }
                }
                "TAUNT" => ent.taunt = num != 0,
                "DIVINE_SHIELD" => ent.divine_shield = num != 0,
                "POISONOUS" => ent.poisonous = num != 0,
                "VENOMOUS" => ent.venomous = num != 0,
                "REBORN" => ent.reborn = num != 0,
                "WINDFURY" => {
                    ent.windfury = num >= 1;
                    ent.mega_windfury = num >= 3;
                }
                "STEALTH" => ent.stealth = num != 0,
                "DEATHRATTLE" => ent.deathrattle = num != 0,
                "PLAYSTATE" => ent.playstate = value.to_string(),
                "BACON_COMBAT_PHASE_HERO" => {
                    ent.in_combat_hero = num != 0;
                }
                "BACON_HERO_CAN_BE_DRAFTED" => {
                    ent.bacon_hero_draftable = num != 0;
                }
                _ => {}
            }
        }

        // Handle high-level game transitions
        if is_local_player && tag == "TURN" && num > 0 {
            self.turn = num as u32;
        }

        if is_game_entity {
            match tag {
                "BOARD_VISUAL_STATE" => {
                    if num == 2 {
                        self.phase = BgPhase::Combat;
                        self.phase_started_at = Some(Instant::now());
                        self.combat_snapshotted_this_turn = false;
                        self.combat_opponent_hero_id = None;
                        self.status_message = format!("Turn {} — Combat", self.turn);
                    } else if num == 1 {
                        if self.phase == BgPhase::Combat && !self.combat_snapshotted_this_turn {
                            // Combat resolved quickly; still try to snapshot if board exists.
                            self.snapshot_combat_and_simulate(db);
                        }
                        if self.phase != BgPhase::GameOver {
                            self.phase = BgPhase::Recruit;
                            self.phase_started_at = Some(Instant::now());
                            self.status_message = format!("Turn {} — Recruit", self.turn);
                        }
                    }
                }
                "BACON_IN_COMBAT_PHASE" => {
                    if num == 1 {
                        if self.phase != BgPhase::Combat {
                            self.phase_started_at = Some(Instant::now());
                        }
                        self.phase = BgPhase::Combat;
                        self.combat_snapshotted_this_turn = false;
                    } else if num == 0 && self.phase == BgPhase::Combat {
                        self.phase = BgPhase::Recruit;
                        self.phase_started_at = Some(Instant::now());
                    }
                }
                "STEP" => match value {
                    "BEGIN_MULLIGAN" => {
                        self.phase = BgPhase::Mulligan;
                        self.phase_started_at = Some(Instant::now());
                        self.status_message = "Selecting hero...".into();
                    }
                    "MAIN_ACTION" if self.phase == BgPhase::Mulligan => {
                        self.phase = BgPhase::Recruit;
                        self.phase_started_at = Some(Instant::now());
                        self.status_message = "Turn 1 — Recruit".into();
                    }
                    "FINAL_GAMEOVER" => {
                        self.phase = BgPhase::GameOver;
                        if !self.match_recorded {
                            self.record_completed_match(db, history.as_deref_mut());
                        }
                    }
                    _ => {}
                },
                "STATE" if value == "COMPLETE" => {
                    self.phase = BgPhase::GameOver;
                    if !self.match_recorded {
                        self.record_completed_match(db, history.as_deref_mut());
                    }
                }
                _ => {}
            }
        }

        if tag == "BACON_COMBAT_PHASE_HERO" && num == 1 {
            let is_opp = self
                .entities
                .get(&eid)
                .map(|e| Some(e.controller) == self.bob_player_id)
                .unwrap_or(false);
            if is_opp {
                self.combat_opponent_hero_id = Some(eid);
            }
        }

        if is_local_player && tag == "PLAYSTATE" && (value == "WON" || value == "LOST" || value == "TIED") {
            self.phase = BgPhase::GameOver;
            if !self.match_recorded {
                self.record_completed_match(db, history.as_deref_mut());
            }
        }

        // Wait for both boards to appear during combat if an ATTACK block hasn't fired yet
        if self.phase == BgPhase::Combat && !self.combat_snapshotted_this_turn && tag == "ZONE" && value == "PLAY" {
            // Delay actual snapshot until first ATTACK block (gives start-of-combat buffs time)
            // OR UI snapshot reads live board continuously.
        }
    }

    fn collect_board(&self, controller: i32, db: &CardDb) -> Vec<MinionSnapshot> {
        let mut minions: Vec<MinionSnapshot> = self
            .entities
            .values()
            .filter(|e| {
                e.controller == controller
                    && e.zone == "PLAY"
                    && e.card_type == 4
                    && e.health - e.damage > 0
            })
            .map(|e| e.to_minion_snapshot(db))
            .collect();
        minions.sort_by_key(|m| m.zone_pos);
        minions
    }

    fn snapshot_combat_and_simulate(&mut self, db: &CardDb) {
        let Some(local_pid) = self.local_player_id else {
            return;
        };
        let Some(bob_pid) = self.bob_player_id else {
            return;
        };

        let friendly = self.collect_board(local_pid, db);
        let opponent = self.collect_board(bob_pid, db);

        if friendly.is_empty() && opponent.is_empty() {
            return;
        }

        self.combat_snapshotted_this_turn = true;
        self.current_friendly_board = friendly.clone();
        self.current_opponent_board = opponent.clone();
        self.last_opponent_seen_turn = Some(self.turn);

        // Save opponent board under their hero entity & card_id
        if let Some(opp_hero_id) = self.combat_opponent_hero_id {
            let opp_card_id = self
                .entities
                .get(&opp_hero_id)
                .map(|e| e.card_id.clone())
                .unwrap_or_default();
            self.last_seen_boards
                .insert(opp_hero_id, (self.turn, opponent.clone()));
            if !opp_card_id.is_empty() {
                self.last_seen_by_card_id
                    .insert(opp_card_id, (self.turn, opponent.clone()));
            }
        }

        // Compute tavern tiers for damage simulation
        let local_tier = self
            .local_player_entity_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| e.tech_level.max(1))
            .unwrap_or(1);
        let opp_tier = self
            .combat_opponent_hero_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| e.tech_level.max(1))
            .unwrap_or(local_tier);

        let local_hp = self.local_hero_total_hp();
        let opp_hp = self
            .combat_opponent_hero_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| (e.health - e.damage + e.armor).max(0))
            .unwrap_or(40);

        let odds = simulate_combat_capped(
            &friendly,
            &opponent,
            local_tier,
            opp_tier,
            local_hp,
            opp_hp,
            self.damage_cap,
            self.sim_iterations,
            self.turn as u64 ^ 0x9E37_79B9_7F4A_7C15,
        );
        self.status_message = format!(
            "Turn {} — W {:.1}% / T {:.1}% / L {:.1}%",
            self.turn,
            odds.win_pct(),
            odds.tie_pct(),
            odds.loss_pct()
        );
        self.last_combat_odds = Some(odds);

        // Queue exact Bob's Buddy DLL simulation job for background native dotnet bridge
        self.sim_seq += 1;
        let mut races: Vec<String> = self.available_tribes.iter().cloned().collect();
        races.sort();
        self.pending_bobs_buddy_job = Some(CombatSimJob {
            seq: self.sim_seq,
            friendly,
            opponent,
            friendly_tier: local_tier,
            opponent_tier: opp_tier,
            friendly_hp: local_hp,
            opponent_hp: opp_hp,
            turn: self.turn,
            damage_cap: self.damage_cap,
            is_duos: self.is_duos,
            available_races: races,
        });
    }

    pub fn apply_external_odds(&mut self, seq: u64, odds: CombatOdds) {
        if seq == self.sim_seq {
            self.status_message = format!(
                "Turn {} — W {:.1}% / T {:.1}% / L {:.1}% ({})",
                self.turn,
                odds.win_pct(),
                odds.tie_pct(),
                odds.loss_pct(),
                odds.engine
            );
            self.last_combat_odds = Some(odds);
        }
    }

    fn local_hero_entity(&self) -> Option<&Entity> {
        let local_pe = self.entities.get(&self.local_player_entity_id?)?;
        if local_pe.hero_entity > 0 {
            if let Some(h) = self.entities.get(&local_pe.hero_entity) {
                if h.is_shop_hero() {
                    return Some(h);
                }
            }
        }
        // Fallback: latest active shop hero controlled by local player (handles hero transforms)
        let local_pid = self.local_player_id?;
        self.entities
            .values()
            .filter(|e| e.controller == local_pid && e.zone == "PLAY" && e.is_shop_hero())
            .max_by_key(|e| e.id)
    }

    fn local_hero_total_hp(&self) -> i32 {
        self.local_hero_entity()
            .map(|h| (h.health - h.damage + h.armor).max(0))
            .unwrap_or(40)
    }

    fn record_completed_match(
        &mut self,
        db: &CardDb,
        history: Option<&mut MatchHistory>,
    ) {
        if !self.is_battlegrounds || self.turn < 2 {
            return;
        }
        let Some(hist) = history else {
            return;
        };
        let hero = self.local_hero_entity();
        let hero_name = hero
            .map(|h| {
                if !h.name.is_empty() {
                    h.name.clone()
                } else {
                    db.name_of(&h.card_id).to_string()
                }
            })
            .unwrap_or_else(|| "Unknown".into());
        let hero_card_id = hero.map(|h| h.card_id.clone()).unwrap_or_default();
        let placement = hero
            .map(|h| h.leaderboard_place)
            .filter(|&p| p > 0)
            .unwrap_or(0);
        let final_board = if !self.current_friendly_board.is_empty() {
            self.current_friendly_board.clone()
        } else if let Some(pid) = self.local_player_id {
            self.collect_board(pid, db)
        } else {
            Vec::new()
        };

        hist.record(CompletedMatch {
            timestamp_utc: Utc::now().to_rfc3339(),
            hero_name,
            hero_card_id,
            placement,
            turns: self.turn,
            is_duos: self.is_duos,
            final_board,
        });
        let _ = hist.save();
        self.match_recorded = true;
        self.status_message = if placement > 0 {
            format!("Match finished — #{placement}")
        } else {
            "Match finished".into()
        };
    }

    pub fn snapshot(&self, db: &CardDb) -> UiSnapshot {
        let local_hero = self.local_hero_entity();
        let local_hero_name = local_hero
            .map(|h| {
                if !h.name.is_empty() {
                    h.name.clone()
                } else {
                    db.name_of(&h.card_id).to_string()
                }
            })
            .unwrap_or_else(|| "—".into());
        let local_hp = local_hero
            .map(|h| (h.health - h.damage).max(0))
            .unwrap_or(0);
        let local_armor = local_hero.map(|h| h.armor.max(0)).unwrap_or(0);
        let local_tech_level = self
            .local_player_entity_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| e.tech_level.max(1))
            .unwrap_or(1);

        let local_hero_id = local_hero.map(|h| h.id).unwrap_or(-1);
        let local_pid_opt = self.local_player_id;
        let mut lobby: Vec<LobbyPlayer> = self
            .entities
            .values()
            .filter(|e| {
                e.is_shop_hero()
                    && (e.leaderboard_place > 0 || e.id == local_hero_id)
            })
            .map(|e| {
                let name = if !e.name.is_empty() {
                    e.name.clone()
                } else {
                    db.name_of(&e.card_id).to_string()
                };
                let seen = self
                    .last_seen_boards
                    .get(&e.id)
                    .or_else(|| self.last_seen_by_card_id.get(&e.card_id));
                let is_local = e.id == local_hero_id;
                let board = if is_local {
                    local_pid_opt
                        .map(|pid| self.collect_board(pid, db))
                        .unwrap_or_default()
                } else {
                    seen.map(|(_, b)| b.clone()).unwrap_or_default()
                };
                let seen_turn = if is_local && !board.is_empty() {
                    Some(self.turn)
                } else {
                    seen.map(|(t, _)| *t)
                };
                let main_tribe = dominant_tribe(&board, db);
                LobbyPlayer {
                    hero_entity_id: e.id,
                    card_id: e.card_id.clone(),
                    name,
                    health: (e.health - e.damage).max(0),
                    max_health: e.health.max(0),
                    armor: e.armor.max(0),
                    tech_level: e.tech_level.max(1),
                    leaderboard_place: e.leaderboard_place,
                    is_local,
                    is_next_opponent: Some(e.id) == self.combat_opponent_hero_id,
                    last_seen_turn: seen_turn,
                    last_seen_board: board,
                    main_tribe,
                }
            })
            .collect();

        // Deduplicate by card_id preferring the one with higher tech_level/non-zero place/local
        lobby.sort_by_key(|p| {
            (
                if p.leaderboard_place == 0 {
                    99
                } else {
                    p.leaderboard_place
                },
                std::cmp::Reverse(p.total_hp()),
            )
        });
        let mut dedup: Vec<LobbyPlayer> = Vec::new();
        for p in lobby {
            if let Some(existing) = dedup.iter_mut().find(|x| x.name == p.name && p.name != "—") {
                if p.is_local || (p.last_seen_turn.is_some() && existing.last_seen_turn.is_none()) {
                    *existing = p;
                }
            } else {
                dedup.push(p);
            }
        }
        dedup.truncate(8);

        let next_opponent_name = self
            .combat_opponent_hero_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| {
                if !e.name.is_empty() {
                    e.name.clone()
                } else {
                    db.name_of(&e.card_id).to_string()
                }
            })
            .unwrap_or_default();

        // If currently in Recruit, show live friendly board
        let friendly_live = if self.phase == BgPhase::Recruit {
            if let Some(pid) = self.local_player_id {
                self.collect_board(pid, db)
            } else {
                self.current_friendly_board.clone()
            }
        } else {
            self.current_friendly_board.clone()
        };

        let mut available_tribes: Vec<String> = self.available_tribes.iter().cloned().collect();
        available_tribes.sort();
        let banned_tribes: Vec<String> = if available_tribes.len() >= 3 {
            ALL_BG_TRIBES
                .iter()
                .filter(|t| !self.available_tribes.contains(**t))
                .map(|s| (*s).to_string())
                .collect()
        } else {
            Vec::new()
        };

        UiSnapshot {
            scene_mode: self.scene_mode.clone(),
            is_battlegrounds: self.is_battlegrounds,
            is_duos: self.is_duos,
            phase: self.phase,
            phase_elapsed_secs: self
                .phase_started_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0),
            turn: self.turn,
            local_hero_name,
            local_hp,
            local_armor,
            local_tech_level,
            next_opponent_name,
            current_opponent_board: self.current_opponent_board.clone(),
            current_friendly_board: friendly_live,
            last_combat_odds: self.last_combat_odds.clone(),
            last_opponent_seen_turn: self.last_opponent_seen_turn,
            lobby: dedup,
            available_tribes,
            banned_tribes,
            damage_cap: self.damage_cap,
            active_log_session: self.active_log_session.clone(),
            lines_parsed: self.lines_parsed,
            status_message: self.status_message.clone(),
        }
    }
}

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
            tracker.active_log_session = latest
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            // On startup attaching to an old session, seek close to end? Actually replay if small
            // (< 15 MB) so you immediately see current match state if launched mid-game.
            let power_path = latest.join("Power.log");
            if power_path.exists() {
                // Seek to the LAST `CREATE_GAME` marker so mid-game launches/restarts
                // ALWAYS restore full match state, players, boards, and combat odds
                // instantly — even on huge 50-500 MB Power.log files!
                if let Some(start_off) = find_last_create_game_offset(&power_path) {
                    self.power_offset = start_off;
                    tracker.status_message = format!(
                        "Attached to {} (resuming current match)",
                        tracker.active_log_session
                    );
                } else {
                    self.power_offset = 0;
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
/// This allows attaching mid-match even on massive 50–500 MB log files in milliseconds.
fn find_last_create_game_offset(path: &Path) -> Option<u64> {
    use std::io::Read;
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
            // Walk back to start of this line
            let line_start = search_buf[..pos]
                .iter()
                .rposition(|&b| b == b'\n')
                .map(|p| p + 1)
                .unwrap_or(0);
            return Some(start + line_start as u64);
        }

        // Keep tail bytes in case NEEDLE straddles a chunk boundary
        let keep = search_buf.len().min(NEEDLE.len() + 128);
        overlap = search_buf[..keep].to_vec();
        end = start;
    }
    None
}

fn find_last_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .rposition(|w| w == needle)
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
        // Log file rotated/truncated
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
        // Only consume complete lines to avoid half-written log lines
        if !buf.ends_with('\n') {
            break;
        }
        *offset += n as u64;
        lines.push(buf.trim_end_matches(&['\r', '\n'][..]).to_string());
    }
    Ok(lines)
}

/// Determines the dominant minion tribe on a board along with its count (e.g. `("Mech", 4)`).
fn dominant_tribe(board: &[MinionSnapshot], db: &CardDb) -> Option<(String, usize)> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for m in board {
        let mut seen_this = HashSet::new();
        let rl = race_label(m.race);
        if !rl.is_empty() && rl != "All" {
            seen_this.insert(rl.to_string());
        } else if let Some(info) = db.get(&m.card_id) {
            for s in &info.subsets {
                if s != "All" {
                    seen_this.insert(s.clone());
                }
            }
        }
        for t in seen_this {
            *counts.entry(t).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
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
    tracker.active_log_session = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut history = MatchHistory::in_memory();

    for line in reader.lines() {
        let line = line.map_err(|e| format!("read line: {e}"))?;
        tracker.feed_power_line(&line, db, Some(&mut history));
    }

    Ok((tracker, history))
}
