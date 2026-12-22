use crate::card_defs::{normalize_subset_tag, race_label, CardDb, ALL_BG_TRIBES};
use crate::history::{CompletedMatch, MatchHistory};
use crate::log_parser::{parse_loading_screen_line, parse_power_line, EntityRef, PowerEvent};
use crate::simulator::{simulate_combat_capped, CombatOdds};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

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
    #[serde(default)]
    pub script_data_num_1: i32,
    #[serde(default)]
    pub script_data_num_2: i32,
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

#[derive(Debug, Clone, Default)]
pub struct BgBuffStats {
    pub spell_buff_atk: i32,
    pub spell_buff_hp: i32,
    pub spells_played: u32,
    pub extra_gold_next_turn: i32,
    pub max_gold_bonus: i32,
    pub current_max_gold: i32,
    pub free_refreshes: i32,
    pub blood_gem_atk: i32,
    pub blood_gem_hp: i32,
    pub undead_atk_buff: i32,
}

#[derive(Debug, Clone, Default)]
pub struct HeroChoice {
    pub entity_id: i32,
    pub card_id: String,
    pub name: String,
    pub armor: i32,
    pub zone_pos: i32,
}

#[derive(Debug, Clone, Default)]
pub struct LobbyPlayer {
    pub hero_entity_id: i32,
    pub card_id: String,
    pub name: String,
    pub health: i32,
    #[allow(dead_code)]
    pub max_health: i32,
    pub armor: i32,
    pub tech_level: u8,
    pub leaderboard_place: u8,
    pub is_local: bool,
    pub is_next_opponent: bool,
    pub is_dead: bool,
    pub last_seen_turn: Option<u32>,
    pub last_seen_board: Vec<MinionSnapshot>,
    pub main_tribe: Option<(String, usize)>,
    /// Head-to-head combat record against this hero: `(wins, ties, losses)`.
    pub head_to_head: (u32, u32, u32),
}

impl LobbyPlayer {
    pub fn total_hp(&self) -> i32 {
        (self.health + self.armor).max(0)
    }

    pub fn is_alive(&self) -> bool {
        !self.is_dead && self.health > 0
    }
}

#[derive(Debug, Clone, Default)]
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
    pub card_type: i32, // 2=PLAYER, 3=HERO, 4=MINION, 5=SPELL, 10=HERO_POWER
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
    pub spell_buff_atk: i32,
    pub spell_buff_hp: i32,
    pub spells_played: u32,
    pub extra_gold_next_turn: i32,
    pub resources: i32,
    pub alt_tavern_in_progress: bool,
    pub free_refreshes: i32,
    pub blood_gem_atk: i32,
    pub blood_gem_hp: i32,
    pub script_data_num_1: i32,
    pub script_data_num_2: i32,
    pub old_god_atk: i32,
    pub old_god_hp: i32,
    pub attached: i32,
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
        let cleave = self.cleave || db.get(&self.card_id).map(|c| c.cleave).unwrap_or(false);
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
            script_data_num_1: self.script_data_num_1,
            script_data_num_2: self.script_data_num_2,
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
    #[allow(dead_code)]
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
    pub hero_choices: Vec<HeroChoice>,
    pub buffs: BgBuffStats,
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
            hero_choices: Vec::new(),
            buffs: BgBuffStats::default(),
            available_tribes: Vec::new(),
            banned_tribes: Vec::new(),
            damage_cap: None,
            active_log_session: String::new(),
            lines_parsed: 0,
            status_message: "Waiting for Hearthstone logs...".into(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CombatPlayerBuffs {
    pub undead_atk: i32,
    pub spell_atk: i32,
    pub spell_hp: i32,
    pub spells_played: u32,
    pub gem_atk: i32,
    pub gem_hp: i32,
    pub old_god_card_id: String,
    pub old_god_atk: i32,
    pub old_god_hp: i32,
    pub old_god_req: i32,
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
    pub friendly_buffs: CombatPlayerBuffs,
    pub opponent_buffs: CombatPlayerBuffs,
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

    current_match_key: Option<String>,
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
    /// Head-to-head combat record keyed by opponent hero card_id: `(wins, ties, losses)`.
    opponent_records: HashMap<String, (u32, u32, u32)>,
    combat_start_local_hp: Option<i32>,
    combat_start_opp_hp: Option<i32>,
    combat_outcome_recorded: bool,
    available_tribes: HashSet<String>,
    damage_cap: Option<i32>,
    old_god_dbid: u32,
    old_god_req: i32,
    last_combat_job: Option<CombatSimJob>,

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
            current_match_key: None,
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
            opponent_records: HashMap::new(),
            combat_start_local_hp: None,
            combat_start_opp_hp: None,
            combat_outcome_recorded: false,
            available_tribes: HashSet::new(),
            damage_cap: None,
            old_god_dbid: 0,
            old_god_req: 4,
            last_combat_job: None,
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

    pub fn set_current_match_key(&mut self, key: Option<String>) {
        self.current_match_key = key;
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
        self.opponent_records.clear();
        self.combat_start_local_hp = None;
        self.combat_start_opp_hp = None;
        self.combat_outcome_recorded = false;
        self.available_tribes.clear();
        self.damage_cap = None;
        self.old_god_dbid = 0;
        self.old_god_req = 4;
        self.last_combat_job = None;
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
                    if self.local_player_entity_id.is_none() {
                        self.local_player_entity_id = Some(entity_id);
                        self.local_player_id = Some(player_id);
                    }
                } else {
                    ent.is_dummy = true;
                    if self.bob_player_id.is_none() {
                        self.bob_player_id = Some(player_id);
                    }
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
                self.record_tribes_from_entity(entity_id, db);
            }
            PowerEvent::ShowEntity { entity, card_id } => {
                if let Some(eid) = self.resolve_and_seed_entity(&entity, db) {
                    self.current_block_entity_id = Some(eid);
                    let ent = self.entities.entry(eid).or_insert_with(|| Entity {
                        id: eid,
                        ..Default::default()
                    });
                    if !card_id.is_empty() {
                        if card_id.starts_with("TB_BaconShop") || card_id.starts_with("BG") {
                            self.is_battlegrounds = true;
                        }
                        ent.card_id = card_id;
                        ent.apply_card_defaults(db);
                    }
                    self.record_tribes_from_entity(eid, db);
                }
            }
            PowerEvent::ChangeEntity { entity, card_id } => {
                if let Some(eid) = self.resolve_and_seed_entity(&entity, db) {
                    self.current_block_entity_id = Some(eid);
                    if let Some(ent) = self.entities.get_mut(&eid) {
                        if !card_id.is_empty() {
                            ent.card_id = card_id;
                            ent.name.clear();
                            ent.card_type = 0;
                            ent.tech_level = 0;
                            ent.race = 0;
                            ent.is_golden = false;
                            ent.cleave = false;
                            ent.deathrattle = false;
                            ent.apply_card_defaults(db);
                        }
                    }
                    self.record_tribes_from_entity(eid, db);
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
            PowerEvent::BlockEnd => {
                self.current_block_entity_id = None;
            }
            PowerEvent::SceneLoaded { .. } => {}
        }
    }

    fn record_tribes_from_entity(&mut self, eid: i32, db: &CardDb) {
        if self.phase == BgPhase::Mulligan || self.phase == BgPhase::Menu {
            return;
        }
        let Some(ent) = self.entities.get(&eid) else {
            return;
        };
        if ent.card_type != 4 || ent.card_id.is_empty() {
            return;
        }
        if let Some(info) = db.get(&ent.card_id) {
            if info.is_bacon_pool_minion {
                for s in &info.subsets {
                    if s != "All" {
                        self.available_tribes.insert(s.clone());
                    }
                }
            }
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
                // Local player appears under their BattleTag (`Name#1234`);
                // Bob's dummy player entity changes name each combat to the opponent's display name.
                let is_local_name = self.local_player_name.as_deref() == Some(name.as_str())
                    || (self.local_player_name.is_none()
                        && name.contains('#')
                        && self.local_player_entity_id.is_some());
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

        if tag.starts_with("BACON_") {
            self.is_battlegrounds = true;
            if tag == "BACON_COMBAT_DAMAGE_CAP" && num > 0 {
                self.damage_cap = Some(num);
            }
            if (tag == "BACON_DUOS_BOT_ENABLED" || tag == "BACON_DUOS_TEAM_MEMBER") && num != 0 {
                self.is_duos = true;
            }
            if tag == "BACON_MAX_TEAM_SIZE" && num == 2 {
                self.is_duos = true;
            }
        } else if tag == "TEAMMATE_HERO_ENTITY" && num > 0 {
            self.is_duos = true;
        }

        // Update entity fields first
        let in_alt_tavern = tag == "RESOURCES"
            && self.entities.values().any(|e| e.alt_tavern_in_progress);
        let mut needs_combat_buff_refresh = false;
        let ent_card_type;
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
                    if ent.is_dummy && ent.player_id > 0 && self.bob_player_id.is_none() {
                        self.bob_player_id = Some(ent.player_id);
                    }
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
                "TAVERN_SPELL_ATTACK_INCREASE" => ent.spell_buff_atk = num.max(0),
                "TAVERN_SPELL_HEALTH_INCREASE" => ent.spell_buff_hp = num.max(0),
                "NUM_SPELLS_PLAYED_THIS_GAME" => ent.spells_played = num.max(0) as u32,
                "BACON_PLAYER_EXTRA_GOLD_NEXT_TURN" => ent.extra_gold_next_turn = num.max(0),
                "BACON_ALT_TAVERN_IN_PROGRESS" => ent.alt_tavern_in_progress = num != 0,
                "RESOURCES" => {
                    // Timewarped Tavern temporarily sets RESOURCES to 0 then 2 (Timewarped coins).
                    // Ignore those transient overrides so the real gold cap stays rock solid.
                    if !in_alt_tavern && num >= 3 {
                        ent.resources = num;
                    }
                }
                "BACON_FREE_REFRESH_COUNT" => ent.free_refreshes = num.max(0),
                "BACON_BLOODGEMBUFFATKVALUE" => ent.blood_gem_atk = num.max(0),
                "BACON_BLOODGEMBUFFHEALTHVALUE" => ent.blood_gem_hp = num.max(0),
                "TAG_SCRIPT_DATA_NUM_1" => ent.script_data_num_1 = num,
                "TAG_SCRIPT_DATA_NUM_2" => ent.script_data_num_2 = num,
                "BACON_OLD_GOD_ATTACK" => {
                    ent.old_god_atk = num.max(0);
                    if self.phase == BgPhase::Combat && self.combat_snapshotted_this_turn && num > 0
                    {
                        needs_combat_buff_refresh = true;
                    }
                }
                "BACON_OLD_GOD_HEALTH" => {
                    ent.old_god_hp = num.max(0);
                    if self.phase == BgPhase::Combat && self.combat_snapshotted_this_turn && num > 0
                    {
                        needs_combat_buff_refresh = true;
                    }
                }
                "ATTACHED" => ent.attached = num,
                _ => {}
            }
            ent_card_type = ent.card_type;
        }

        if needs_combat_buff_refresh {
            self.refresh_combat_job_buffs(db);
        }

        // Capture lobby tribes strictly from live minions after Mulligan
        if let Some(tribe) = normalize_subset_tag(tag) {
            if num != 0 && tribe != "All" && self.phase != BgPhase::Mulligan && ent_card_type == 4 {
                self.available_tribes.insert(tribe.to_string());
            }
        }

        if is_local_player && tag == "TURN" && num > 0 {
            self.turn = num as u32;
        }

        if is_game_entity {
            match tag {
                "BACON_GLOBAL_OLD_GOD_DBID" => {
                    if num > 0 {
                        self.old_god_dbid = num as u32;
                    }
                }
                "BACON_GLOBAL_OLD_GOD_SUMMON_REQ" => {
                    if num > 0 {
                        self.old_god_req = num;
                    }
                }
                "BOARD_VISUAL_STATE" => {
                    if num == 2 {
                        self.enter_combat();
                    } else if num == 1 {
                        self.exit_combat(db);
                    }
                }
                "BACON_IN_COMBAT_PHASE" => {
                    if num == 1 {
                        self.enter_combat();
                    } else if num == 0 {
                        self.exit_combat(db);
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
                        self.record_or_update_match(db, history.as_deref_mut());
                    }
                    _ => {}
                },
                "STATE" if value == "COMPLETE" => {
                    self.phase = BgPhase::GameOver;
                    self.record_or_update_match(db, history.as_deref_mut());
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
                if self.combat_start_opp_hp.is_none() {
                    self.combat_start_opp_hp = self
                        .entities
                        .get(&eid)
                        .map(|e| (e.health - e.damage + e.armor).max(0));
                }
            }
        }

        if is_local_player
            && tag == "PLAYSTATE"
            && (value == "WON" || value == "LOST" || value == "TIED")
        {
            self.phase = BgPhase::GameOver;
            self.record_or_update_match(db, history.as_deref_mut());
        }

        // If placement updates slightly after PLAYSTATE, update the recorded match in place.
        if self.match_recorded && tag == "PLAYER_LEADERBOARD_PLACE" && num > 0 {
            let is_local_hero = self.local_hero_entity().map(|h| h.id) == Some(eid);
            if is_local_hero || is_local_player {
                self.record_or_update_match(db, history.as_deref_mut());
            }
        }
    }

    fn enter_combat(&mut self) {
        if self.phase == BgPhase::Combat {
            return;
        }
        self.phase = BgPhase::Combat;
        self.phase_started_at = Some(Instant::now());
        self.combat_snapshotted_this_turn = false;
        self.combat_opponent_hero_id = None;
        self.combat_start_local_hp = Some(self.local_hero_total_hp());
        self.combat_start_opp_hp = None;
        self.combat_outcome_recorded = false;
        self.status_message = format!("Turn {} — Combat", self.turn);
    }

    fn exit_combat(&mut self, db: &CardDb) {
        if self.phase == BgPhase::Combat {
            if !self.combat_snapshotted_this_turn {
                self.snapshot_combat_and_simulate(db);
            }
            self.record_combat_outcome();
        }
        if self.phase != BgPhase::GameOver && self.phase != BgPhase::Recruit {
            self.phase = BgPhase::Recruit;
            self.phase_started_at = Some(Instant::now());
            self.status_message = format!("Turn {} — Recruit", self.turn);
        }
    }

    fn record_combat_outcome(&mut self) {
        if self.combat_outcome_recorded {
            return;
        }
        let Some(opp_id) = self.combat_opponent_hero_id else {
            return;
        };
        let Some(opp_card_id) = self.entities.get(&opp_id).map(|e| e.card_id.clone()) else {
            return;
        };
        if opp_card_id.is_empty() {
            return;
        }
        let local_before = self.combat_start_local_hp.unwrap_or(0);
        let opp_before = self.combat_start_opp_hp.unwrap_or(0);
        let local_after = self.local_hero_total_hp();
        let opp_after = self
            .entities
            .get(&opp_id)
            .map(|e| (e.health - e.damage + e.armor).max(0))
            .unwrap_or(opp_before);

        let local_lost = local_after < local_before;
        let opp_lost = opp_after < opp_before;
        let rec = self.opponent_records.entry(opp_card_id).or_insert((0, 0, 0));
        if opp_lost && !local_lost {
            rec.0 += 1;
        } else if local_lost && !opp_lost {
            rec.2 += 1;
        } else {
            rec.1 += 1;
        }
        self.combat_outcome_recorded = true;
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
        minions.sort_by_key(|m| (m.zone_pos, m.entity_id));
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

        let local_tier = self
            .local_player_entity_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| e.tech_level.max(1))
            .unwrap_or(1);
        let opp_tier = self
            .combat_opponent_hero_id
            .and_then(|id| self.entities.get(&id))
            .and_then(|e| {
                if e.tech_level > 0 {
                    Some(e.tech_level)
                } else {
                    None
                }
            })
            .or_else(|| {
                self.entities
                    .values()
                    .find(|e| e.card_type == 2 && Some(e.player_id) == self.bob_player_id && e.tech_level > 0)
                    .map(|e| e.tech_level)
            })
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

        self.sim_seq += 1;
        let mut races: Vec<String> = self.available_tribes.iter().cloned().collect();
        races.sort();
        let bob_entity_id = self
            .entities
            .values()
            .find(|e| e.card_type == 2 && Some(e.player_id) == self.bob_player_id)
            .map(|e| e.id);
        let friendly_buffs =
            self.collect_combat_buffs(self.local_player_entity_id, self.local_player_id, db);
        let opponent_buffs = self.collect_combat_buffs(bob_entity_id, self.bob_player_id, db);
        let job = CombatSimJob {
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
            friendly_buffs,
            opponent_buffs,
        };
        self.last_combat_job = Some(job.clone());
        self.pending_bobs_buddy_job = Some(job);
    }

    fn collect_combat_buffs(
        &self,
        player_entity_id: Option<i32>,
        player_id: Option<i32>,
        db: &CardDb,
    ) -> CombatPlayerBuffs {
        let undead_atk = self
            .entities
            .values()
            .filter(|e| {
                e.card_id == "BG25_011pe"
                    && e.zone == "PLAY"
                    && if e.attached > 0 {
                        Some(e.attached) == player_entity_id
                    } else {
                        Some(e.controller) == player_id
                    }
            })
            .max_by_key(|e| e.id)
            .map(|e| e.script_data_num_1.max(0))
            .unwrap_or(0);

        let old_god_card_id = db
            .id_from_dbf(self.old_god_dbid)
            .unwrap_or("")
            .to_string();

        if let Some(pe) = player_entity_id.and_then(|id| self.entities.get(&id)) {
            CombatPlayerBuffs {
                undead_atk,
                spell_atk: pe.spell_buff_atk,
                spell_hp: pe.spell_buff_hp,
                spells_played: pe.spells_played,
                gem_atk: pe.blood_gem_atk,
                gem_hp: pe.blood_gem_hp,
                old_god_card_id,
                old_god_atk: pe.old_god_atk,
                old_god_hp: pe.old_god_hp,
                old_god_req: self.old_god_req,
            }
        } else {
            CombatPlayerBuffs {
                undead_atk,
                old_god_card_id,
                old_god_req: self.old_god_req,
                ..Default::default()
            }
        }
    }

    /// Re-queues the current combat simulation when late Start-of-Combat tags (like
    /// `BACON_OLD_GOD_ATTACK`/`HEALTH` on the rotating opponent) arrive right after `BOARD_VISUAL_STATE=2`.
    fn refresh_combat_job_buffs(&mut self, db: &CardDb) {
        let Some(mut job) = self.last_combat_job.clone() else {
            return;
        };
        let bob_entity_id = self
            .entities
            .values()
            .find(|e| e.card_type == 2 && Some(e.player_id) == self.bob_player_id)
            .map(|e| e.id);
        let friendly_buffs =
            self.collect_combat_buffs(self.local_player_entity_id, self.local_player_id, db);
        let opponent_buffs = self.collect_combat_buffs(bob_entity_id, self.bob_player_id, db);
        if friendly_buffs.old_god_atk == job.friendly_buffs.old_god_atk
            && friendly_buffs.old_god_hp == job.friendly_buffs.old_god_hp
            && opponent_buffs.old_god_atk == job.opponent_buffs.old_god_atk
            && opponent_buffs.old_god_hp == job.opponent_buffs.old_god_hp
        {
            return;
        }
        self.sim_seq += 1;
        job.seq = self.sim_seq;
        job.friendly_buffs = friendly_buffs;
        job.opponent_buffs = opponent_buffs;
        self.last_combat_job = Some(job.clone());
        self.pending_bobs_buddy_job = Some(job);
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

    fn record_or_update_match(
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
            .or_else(|| {
                self.local_player_entity_id
                    .and_then(|id| self.entities.get(&id))
                    .map(|p| p.leaderboard_place)
                    .filter(|&p| p > 0)
            })
            .unwrap_or(0);
        let live_board = self
            .local_player_id
            .map(|pid| self.collect_board(pid, db))
            .unwrap_or_default();
        let final_board = if !live_board.is_empty() {
            live_board
        } else {
            self.current_friendly_board.clone()
        };

        let changed = hist.record_or_update(CompletedMatch {
            match_key: self.current_match_key.clone(),
            timestamp_utc: Utc::now().to_rfc3339(),
            hero_name,
            hero_card_id,
            placement,
            turns: self.turn,
            is_duos: self.is_duos,
            final_board,
        });
        if changed {
            if let Err(e) = hist.save() {
                eprintln!("Warning: failed to save history: {e}");
            }
        }
        self.match_recorded = true;
        self.status_message = if placement > 0 {
            format!("Match finished — #{placement}")
        } else {
            "Match finished".into()
        };
    }

    fn resolve_next_opponent_hero_id(&self) -> Option<i32> {
        if let Some(id) = self.combat_opponent_hero_id {
            return Some(id);
        }
        let next_pid = self
            .local_player_entity_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| e.next_opponent_player_id)
            .filter(|&p| p > 0)?;
        self.entities
            .values()
            .find(|e| e.card_type == 2 && e.player_id == next_pid && e.hero_entity > 0)
            .map(|e| e.hero_entity)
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
        let next_opp_id = self.resolve_next_opponent_hero_id();

        let mut lobby: Vec<LobbyPlayer> = self
            .entities
            .values()
            .filter(|e| e.is_shop_hero() && (e.leaderboard_place > 0 || e.id == local_hero_id))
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
                let health = (e.health - e.damage).max(0);
                let head_to_head = self
                    .opponent_records
                    .get(&e.card_id)
                    .copied()
                    .unwrap_or((0, 0, 0));
                LobbyPlayer {
                    hero_entity_id: e.id,
                    card_id: e.card_id.clone(),
                    name,
                    health,
                    max_health: e.health.max(0),
                    armor: e.armor.max(0),
                    tech_level: e.tech_level.max(1),
                    leaderboard_place: e.leaderboard_place,
                    is_local,
                    is_next_opponent: Some(e.id) == next_opp_id,
                    is_dead: health == 0 && e.health > 0,
                    last_seen_turn: seen_turn,
                    last_seen_board: board,
                    main_tribe,
                    head_to_head,
                }
            })
            .collect();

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
            if let Some(existing) = dedup
                .iter_mut()
                .find(|x| (!p.card_id.is_empty() && x.card_id == p.card_id) || (x.name == p.name && p.name != "—"))
            {
                if p.is_local
                    || (p.last_seen_turn.is_some() && existing.last_seen_turn.is_none())
                    || (p.hero_entity_id > existing.hero_entity_id && p.leaderboard_place > 0)
                {
                    *existing = p;
                }
            } else {
                dedup.push(p);
            }
        }
        dedup.sort_by_key(|p| {
            (
                if p.leaderboard_place == 0 {
                    99
                } else {
                    p.leaderboard_place
                },
                std::cmp::Reverse(p.total_hp()),
            )
        });
        dedup.truncate(8);

        let next_opponent_name = next_opp_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| {
                if !e.name.is_empty() {
                    e.name.clone()
                } else {
                    db.name_of(&e.card_id).to_string()
                }
            })
            .unwrap_or_default();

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
        // Only compute banned tribes once enough active tribes have been observed (avoids false bans on T1).
        let banned_tribes: Vec<String> = if available_tribes.len() >= 5 {
            ALL_BG_TRIBES
                .iter()
                .filter(|t| !self.available_tribes.contains(**t) && **t != "Aberration")
                .map(|s| (*s).to_string())
                .collect()
        } else {
            Vec::new()
        };

        let hero_choices = if self.phase == BgPhase::Mulligan {
            let mut choices: Vec<HeroChoice> = self
                .entities
                .values()
                .filter(|e| {
                    e.card_type == 3
                        && e.zone == "HAND"
                        && e.is_shop_hero()
                        && self.local_player_id.map_or(true, |pid| e.controller == pid)
                })
                .map(|e| HeroChoice {
                    entity_id: e.id,
                    card_id: e.card_id.clone(),
                    name: if !e.name.is_empty() {
                        e.name.clone()
                    } else {
                        db.name_of(&e.card_id).to_string()
                    },
                    armor: e.armor.max(0),
                    zone_pos: e.zone_pos,
                })
                .collect();
            choices.sort_by_key(|c| (c.zone_pos, c.entity_id));
            choices
        } else {
            Vec::new()
        };

        let undead_atk_buff = self
            .entities
            .values()
            .filter(|e| {
                e.card_id == "BG25_011pe"
                    && e.zone == "PLAY"
                    && if e.attached > 0 {
                        Some(e.attached) == self.local_player_entity_id
                    } else {
                        Some(e.controller) == self.local_player_id
                    }
            })
            .max_by_key(|e| e.id)
            .map(|e| e.script_data_num_1.max(0))
            .unwrap_or(0);

        let base_gold = if self.turn > 0 {
            ((self.turn as i32) + 2).min(10)
        } else {
            0
        };
        let buffs = self
            .local_player_entity_id
            .and_then(|id| self.entities.get(&id))
            .map(|e| {
                let current_max_gold = e.resources;
                let max_gold_bonus = if base_gold > 0 && current_max_gold > base_gold {
                    current_max_gold - base_gold
                } else {
                    0
                };
                BgBuffStats {
                    spell_buff_atk: e.spell_buff_atk,
                    spell_buff_hp: e.spell_buff_hp,
                    spells_played: e.spells_played,
                    extra_gold_next_turn: e.extra_gold_next_turn,
                    max_gold_bonus,
                    current_max_gold,
                    free_refreshes: e.free_refreshes,
                    blood_gem_atk: e.blood_gem_atk,
                    blood_gem_hp: e.blood_gem_hp,
                    undead_atk_buff,
                }
            })
            .unwrap_or_else(|| BgBuffStats {
                undead_atk_buff,
                ..Default::default()
            });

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
            hero_choices,
            buffs,
            available_tribes,
            banned_tribes,
            damage_cap: self.damage_cap,
            active_log_session: self.active_log_session.clone(),
            lines_parsed: self.lines_parsed,
            status_message: self.status_message.clone(),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duos_zero_flag_does_not_mark_solo_as_duos() {
        let db = CardDb::default();
        let mut t = GameTracker::new(100);
        t.feed_power_line(
            "D 12:00:00 GameState.DebugPrintPower() - CREATE_GAME",
            &db,
            None,
        );
        t.feed_power_line(
            "D 12:00:00 GameState.DebugPrintPower() - GameEntity EntityID=1",
            &db,
            None,
        );
        t.feed_power_line(
            "D 12:00:00 GameState.DebugPrintPower() - tag=BACON_DUOS_BOT_ENABLED value=0",
            &db,
            None,
        );
        assert!(t.is_battlegrounds);
        assert!(!t.is_duos);
        t.feed_power_line(
            "D 12:00:00 GameState.DebugPrintPower() - tag=BACON_DUOS_BOT_ENABLED value=1",
            &db,
            None,
        );
        assert!(t.is_duos);
    }

    #[test]
    fn block_end_clears_current_block_entity() {
        let db = CardDb::default();
        let mut t = GameTracker::new(100);
        t.feed_power_line(
            "D 12:00:00 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=42 CardID=BG36_098",
            &db,
            None,
        );
        assert_eq!(t.current_block_entity_id, Some(42));
        t.feed_power_line(
            "D 12:00:00 GameState.DebugPrintPower() - BLOCK_END",
            &db,
            None,
        );
        assert_eq!(t.current_block_entity_id, None);
    }

    #[test]
    fn mulligan_extracts_offered_heroes_with_armor_in_order() {
        let db = CardDb::default();
        let mut t = GameTracker::new(100);
        t.phase = BgPhase::Mulligan;
        t.local_player_id = Some(6);
        let lines = [
            "D 17:12:49 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=86 CardID=TB_BaconShop_HERO_23",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=CONTROLLER value=6",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=2",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=ARMOR value=10",
            "D 17:12:49 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=85 CardID=BG28_HERO_800",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=CONTROLLER value=6",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=ZONE value=HAND",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=ZONE_POSITION value=1",
            "D 17:12:49 GameState.DebugPrintPower() -     tag=ARMOR value=18",
        ];
        for l in lines {
            t.feed_power_line(l, &db, None);
        }
        let snap = t.snapshot(&db);
        assert_eq!(snap.hero_choices.len(), 2);
        assert_eq!(snap.hero_choices[0].card_id, "BG28_HERO_800");
        assert_eq!(snap.hero_choices[0].armor, 18);
        assert_eq!(snap.hero_choices[1].card_id, "TB_BaconShop_HERO_23");
        assert_eq!(snap.hero_choices[1].armor, 10);
    }

    #[test]
    fn tracks_spell_power_extra_gold_blood_gems_and_free_refreshes() {
        let db = CardDb::default();
        let mut t = GameTracker::new(100);
        t.local_player_entity_id = Some(6);
        t.turn = 10;
        let lines = [
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=TAVERN_SPELL_ATTACK_INCREASE value=2",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=TAVERN_SPELL_HEALTH_INCREASE value=3",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=NUM_SPELLS_PLAYED_THIS_GAME value=7",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=RESOURCES value=18",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=RESOURCES value=0",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=RESOURCES value=2",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=BACON_PLAYER_EXTRA_GOLD_NEXT_TURN value=4",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=BACON_FREE_REFRESH_COUNT value=2",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=BACON_BLOODGEMBUFFATKVALUE value=1",
            "D 17:21:39 GameState.DebugPrintPower() - TAG_CHANGE Entity=6 tag=BACON_BLOODGEMBUFFHEALTHVALUE value=2",
        ];
        for l in lines {
            t.feed_power_line(l, &db, None);
        }
        let b = t.snapshot(&db).buffs;
        assert_eq!(b.spell_buff_atk, 2);
        assert_eq!(b.spell_buff_hp, 3);
        assert_eq!(b.spells_played, 7);
        assert_eq!(b.current_max_gold, 18);
        assert_eq!(b.max_gold_bonus, 8);
        assert_eq!(b.extra_gold_next_turn, 4);
        assert_eq!(b.free_refreshes, 2);
        assert_eq!(b.blood_gem_atk, 1);
        assert_eq!(b.blood_gem_hp, 2);
    }

    #[test]
    fn tracks_only_local_undead_attack_buff_enchant() {
        let db = CardDb::default();
        let mut t = GameTracker::new(100);
        t.local_player_entity_id = Some(6);
        t.local_player_id = Some(1);
        let lines = [
            "D 16:21:13 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=1585 CardID=BG25_011pe",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=CARDTYPE value=ENCHANTMENT",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=TAG_SCRIPT_DATA_NUM_1 value=8",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=ATTACHED value=6",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 16:21:13 GameState.DebugPrintPower() - SHOW_ENTITY - Updating Entity=9999 CardID=BG25_011pe",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=CONTROLLER value=11",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=CARDTYPE value=ENCHANTMENT",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=TAG_SCRIPT_DATA_NUM_1 value=27",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=ATTACHED value=9",
            "D 16:21:13 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
        ];
        for l in lines {
            t.feed_power_line(l, &db, None);
        }
        assert_eq!(t.snapshot(&db).buffs.undead_atk_buff, 8);
    }
}
