mod cards;
mod overlay;
mod panel;
mod theme;

use crate::art_cache::{ArtCache, ArtKind, ArtPriority};
use crate::bobs_buddy::BobsBuddyClient;
use crate::card_defs::{race_short, BuffKind, CardDb, CardInfo, ALL_EFFECT_FILTERS};
use crate::comp_stats::CompStatsDb;
use crate::config::{
    ensure_hearthstone_log_configs, logs_dir_size_bytes, AppConfig, OverlayTheme,
};
use crate::hero_stats::{mmr_percentile_from_index, HeroStat, HeroStatsDb};
use crate::history::MatchHistory;
use crate::simulator::CombatOdds;
use crate::state::{
    BgBuffStats, BgPhase, CombatSimJob, GameTracker, HeroChoice, LobbyPlayer, MinionSnapshot,
    UiSnapshot,
};
use crate::tailer::LogTailer;
use cards::{
    clear_children, make_comp_list_row, make_hero_list_row, make_hero_select_card,
    make_overlay_comp_row, make_pool_card, make_tile_minion_row, render_buff_sources_popup,
    render_comp_detail_pane, render_hover_board_popup, render_match_final_board, truncate,
};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, Box as GtkBox, Button, CssProvider, EventControllerMotion, GestureClick,
    Label, Orientation, Overlay,
};
use overlay::OverlayHud;
use panel::{ControlPanel, TRIBE_FILTER_NAMES};
use std::cell::RefCell;
use std::collections::HashSet;
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

const APP_ID: &str = "dev.faust.hdt-rs";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawerMode {
    Pool,
    Comps,
}

struct SharedAppState {
    config: AppConfig,
    db: CardDb,
    hero_stats: HeroStatsDb,
    comp_stats: CompStatsDb,
    tracker: GameTracker,
    tailer: LogTailer,
    history: MatchHistory,
    art: ArtCache,
    last_snapshot: Rc<UiSnapshot>,
    preview_mode: bool,
    preview_hero_select: bool,
    overlay_user_visible: bool,
    browser_expanded: bool,
    drawer_mode: DrawerMode,
    browser_tier: Option<u8>,
    browser_tribe: Option<String>,
    browser_effect: Option<String>,
    browser_search: String,
    hero_search: String,
    hero_sort_idx: u32,
    comp_search: String,
    comp_lobby_only: bool,
    comp_sort_idx: u32,
    selected_comp_id: Option<String>,
    ov_selected_comp_id: Option<String>,
    hover_timer: Option<glib::SourceId>,
    pending_hover_key: Option<String>,
    hovered_player_key: Option<String>,
    pinned_player_key: Option<String>,
    hovered_buff_kind: Option<BuffKind>,
    pinned_buff_kind: Option<BuffKind>,
    hovering_buff_popup: bool,
    buff_leave_timer: Option<glib::SourceId>,
    hovered_match_idx: Option<usize>,
    save_timer: Option<glib::SourceId>,
    art_refresh_timer: Option<glib::SourceId>,
    bb_status: String,
    hs_ws_visible: bool,
    // Dirty signatures
    last_odds_sig: String,
    last_top_right_sig: String,
    last_lobby_sig: String,
    last_opp_sig: String,
    last_friendly_sig: String,
    last_popup_sig: String,
    last_ov_browser_sig: String,
    last_ov_tribes_sig: String,
    last_panel_pool_sig: String,
    last_recap_sig: String,
    last_live_sig: String,
    last_hist_sig: String,
    last_hero_select_sig: String,
    last_heroes_tab_sig: String,
    last_comps_tab_sig: String,
    last_ov_comps_sig: String,
    last_buff_bar_sig: String,
    last_buff_popup_sig: String,
    css_provider: Option<CssProvider>,
    only_hs_flag: Arc<AtomicBool>,
}

enum BgResult {
    CardsRefreshed(Result<CardDb, String>),
    HeroStatsRefreshed(Result<HeroStatsDb, String>),
    CompStatsRefreshed(Result<CompStatsDb, String>),
}

enum BbMsg {
    Status(String),
    Result(u64, CombatOdds),
}

pub fn run_gui(config: AppConfig, db: CardDb, history: MatchHistory) {
    let app = Application::builder().application_id(APP_ID).build();
    let only_hs_flag = Arc::new(AtomicBool::new(config.only_show_over_hearthstone));
    let bb_init_status = if BobsBuddyClient::is_available() {
        "Starting native Linux dotnet bridge…".to_string()
    } else {
        "Missing — using Rust fallback".to_string()
    };

    let init_hero_stats = HeroStatsDb::load_cached(config.hero_stats_mmr_percentile).unwrap_or_default();
    let init_comp_stats = CompStatsDb::load_cached().unwrap_or_default();
    let state = Rc::new(RefCell::new(SharedAppState {
        tailer: LogTailer::new(config.hearthstone_logs_dir.clone()),
        tracker: GameTracker::new(config.sim_iterations),
        css_provider: None,
        hero_stats: init_hero_stats,
        comp_stats: init_comp_stats,
        config,
        db,
        history,
        art: ArtCache::new(),
        last_snapshot: Rc::new(UiSnapshot::default()),
        preview_mode: false,
        preview_hero_select: false,
        overlay_user_visible: true,
        browser_expanded: false,
        drawer_mode: DrawerMode::Pool,
        browser_tier: None,
        browser_tribe: None,
        browser_effect: None,
        browser_search: String::new(),
        hero_search: String::new(),
        hero_sort_idx: 0,
        comp_search: String::new(),
        comp_lobby_only: true,
        comp_sort_idx: 0,
        selected_comp_id: None,
        ov_selected_comp_id: None,
        hover_timer: None,
        pending_hover_key: None,
        hovered_player_key: None,
        pinned_player_key: None,
        hovered_buff_kind: None,
        pinned_buff_kind: None,
        hovering_buff_popup: false,
        buff_leave_timer: None,
        hovered_match_idx: None,
        save_timer: None,
        art_refresh_timer: None,
        bb_status: bb_init_status,
        hs_ws_visible: true,
        last_odds_sig: String::new(),
        last_top_right_sig: String::new(),
        last_lobby_sig: String::new(),
        last_opp_sig: String::new(),
        last_friendly_sig: String::new(),
        last_popup_sig: String::new(),
        last_ov_browser_sig: String::new(),
        last_ov_tribes_sig: String::new(),
        last_panel_pool_sig: String::new(),
        last_recap_sig: String::new(),
        last_live_sig: String::new(),
        last_hist_sig: String::new(),
        last_hero_select_sig: String::new(),
        last_heroes_tab_sig: String::new(),
        last_comps_tab_sig: String::new(),
        last_ov_comps_sig: String::new(),
        last_buff_bar_sig: String::new(),
        last_buff_popup_sig: String::new(),
        only_hs_flag,
    }));

    let built = Rc::new(RefCell::new(false));
    app.connect_activate(move |app| {
        if *built.borrow() {
            if let Some(existing) = app
                .windows()
                .into_iter()
                .find(|w| w.title().as_deref() == Some("hdt-rs — Battlegrounds Companion"))
            {
                existing.present();
            }
            return;
        }
        *built.borrow_mut() = true;
        {
            let mut s = state.borrow_mut();
            let provider = CssProvider::new();
            theme::load_theme_css(&provider, s.config.overlay_theme, s.config.overlay_opacity);
            theme::register_provider(&provider);
            s.css_provider = Some(provider);
        }
        build_and_run(app, Rc::clone(&state));
    });

    app.run();
}

fn schedule_config_save(state: &Rc<RefCell<SharedAppState>>) {
    let prev = state.borrow_mut().save_timer.take();
    if let Some(id) = prev {
        id.remove();
    }
    let st = Rc::clone(state);
    let id = glib::timeout_add_local_once(Duration::from_millis(300), move || {
        let mut s = st.borrow_mut();
        s.save_timer = None;
        let _ = s.config.save();
    });
    state.borrow_mut().save_timer = Some(id);
}

fn cancel_buff_leave(s: &mut SharedAppState) {
    if let Some(id) = s.buff_leave_timer.take() {
        id.remove();
    }
}

fn schedule_buff_leave(st: &Rc<RefCell<SharedAppState>>) {
    cancel_buff_leave(&mut st.borrow_mut());
    let st_c = Rc::clone(st);
    let id = glib::timeout_add_local_once(Duration::from_millis(120), move || {
        let mut s = st_c.borrow_mut();
        s.buff_leave_timer = None;
        if !s.hovering_buff_popup {
            s.hovered_buff_kind = None;
        }
    });
    st.borrow_mut().buff_leave_timer = Some(id);
}

fn cancel_hover_timer(state: &mut SharedAppState) {
    if let Some(id) = state.hover_timer.take() {
        id.remove();
    }
    state.pending_hover_key = None;
}

fn player_key(p: &LobbyPlayer) -> String {
    if !p.card_id.is_empty() {
        p.card_id.clone()
    } else {
        p.name.clone()
    }
}

fn is_hearthstone_on_active_workspace() -> bool {
    let ws_out = match Command::new("hyprctl")
        .args(["activeworkspace", "-j"])
        .output()
    {
        Ok(o) if o.status.success() => o.stdout,
        _ => return true,
    };
    let active_ws_id = serde_json::from_slice::<serde_json::Value>(&ws_out)
        .ok()
        .and_then(|v| v.get("id").and_then(|x| x.as_i64()));
    let Some(ws_id) = active_ws_id else {
        return true;
    };
    let clients_out = match Command::new("hyprctl").args(["clients", "-j"]).output() {
        Ok(o) if o.status.success() => o.stdout,
        _ => return true,
    };
    let Ok(clients) = serde_json::from_slice::<serde_json::Value>(&clients_out) else {
        return true;
    };
    let Some(arr) = clients.as_array() else {
        return true;
    };
    arr.iter().any(|c| {
        let class = c
            .get("class")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let c_ws = c
            .get("workspace")
            .and_then(|w| w.get("id"))
            .and_then(|x| x.as_i64());
        class.contains("hearthstone") && !class.contains("hdt") && c_ws == Some(ws_id)
    })
}

fn preview_snapshot() -> UiSnapshot {
    let make_m = |id: &str, name: &str, tier: u8, atk: i32, hp: i32, ds, t, rb, g| MinionSnapshot {
        entity_id: atk,
        card_id: id.into(),
        name: name.into(),
        atk,
        health: hp,
        tech_level: tier,
        race: 0,
        zone_pos: 1,
        is_golden: g,
        taunt: t,
        divine_shield: ds,
        poisonous: false,
        venomous: false,
        reborn: rb,
        windfury: name == "Bonker",
        mega_windfury: false,
        stealth: false,
        cleave: false,
        deathrattle: rb,
        ..Default::default()
    };
    let board_a = vec![
        make_m("BG36_098", "Zoatroid", 1, 18, 12, false, false, true, false),
        make_m("BG36_098_G", "Zoatroid", 1, 42, 38, true, true, false, true),
        make_m("BG37_400", "Patron Gatherer", 3, 25, 25, false, false, true, false),
        make_m("BG36_308", "Faceless Operative", 4, 16, 22, false, true, false, false),
    ];
    let board_b = vec![
        make_m("BG20_100", "Bonker", 4, 100, 148, false, false, false, false),
        make_m("BG26_159", "Prickly Piper", 3, 20, 17, false, true, false, true),
        make_m("BG36_098", "Zoatroid", 1, 15, 20, true, false, true, false),
    ];
    UiSnapshot {
        scene_mode: "BACON".into(),
        is_battlegrounds: true,
        is_duos: false,
        phase: BgPhase::Combat,
        phase_elapsed_secs: 37,
        turn: 8,
        local_hero_name: "Aranna".into(),
        local_hp: 26,
        local_armor: 5,
        local_tech_level: 5,
        next_opponent_name: "Tavish".into(),
        current_friendly_board: board_b.clone(),
        current_opponent_board: board_a.clone(),
        last_combat_odds: Some(CombatOdds {
            iterations: 4000,
            wins: 2568,
            ties: 720,
            losses: 712,
            lethal_for: 480,
            lethal_against: 124,
            total_damage_delta: 21600,
            max_damage_for: 19,
            max_damage_against: 14,
            approx: false,
            engine: "Bob's Buddy".into(),
            exit_condition: "CompletedSimulations".into(),
        }),
        last_opponent_seen_turn: Some(7),
        available_tribes: vec![
            "Beast".into(),
            "Dragon".into(),
            "Elemental".into(),
            "Mech".into(),
            "Pirate".into(),
        ],
        banned_tribes: vec![
            "Demon".into(),
            "Murloc".into(),
            "Naga".into(),
            "Quilboar".into(),
            "Undead".into(),
        ],
        damage_cap: Some(10),
        lobby: vec![
            LobbyPlayer {
                card_id: "BG21_HERO_010".into(),
                name: "Scabbs".into(),
                health: 30,
                armor: 10,
                tech_level: 6,
                leaderboard_place: 1,
                last_seen_turn: Some(6),
                last_seen_board: board_a.clone(),
                main_tribe: Some(("Aberration".into(), 3)),
                head_to_head: (1, 0, 1),
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "TB_BaconShop_HERO_59t".into(),
                name: "Aranna".into(),
                health: 26,
                armor: 5,
                tech_level: 5,
                leaderboard_place: 2,
                is_local: true,
                last_seen_turn: Some(8),
                last_seen_board: board_b,
                main_tribe: Some(("Quilboar".into(), 2)),
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "BG22_HERO_000_SKIN_B".into(),
                name: "Tavish".into(),
                health: 18,
                armor: 0,
                tech_level: 5,
                leaderboard_place: 3,
                is_next_opponent: true,
                last_seen_turn: Some(7),
                last_seen_board: board_a,
                main_tribe: Some(("Mech".into(), 4)),
                head_to_head: (2, 1, 0),
                ..Default::default()
            },
        ],
        hero_choices: Vec::new(),
        buffs: BgBuffStats {
            spell_buff_atk: 2,
            spell_buff_hp: 3,
            spells_played: 7,
            extra_gold_next_turn: 2,
            max_gold_bonus: 4,
            current_max_gold: 14,
            free_refreshes: 1,
            blood_gem_atk: 1,
            blood_gem_hp: 2,
            undead_atk_buff: 6,
        },
        active_log_session: "preview".into(),
        lines_parsed: 68719,
        status_message: "Preview active".into(),
    }
}

fn preview_hero_choices() -> Vec<HeroChoice> {
    vec![
        HeroChoice {
            entity_id: 85,
            card_id: "BG28_HERO_800".into(),
            name: "Tae'thelan Bloodwatcher".into(),
            armor: 18,
            zone_pos: 1,
        },
        HeroChoice {
            entity_id: 86,
            card_id: "TB_BaconShop_HERO_23".into(),
            name: "Shudderwock".into(),
            armor: 10,
            zone_pos: 2,
        },
        HeroChoice {
            entity_id: 87,
            card_id: "TB_BaconShop_HERO_70".into(),
            name: "Mr. Bigglesworth".into(),
            armor: 19,
            zone_pos: 3,
        },
        HeroChoice {
            entity_id: 88,
            card_id: "TB_BaconShop_HERO_59".into(),
            name: "Aranna Starseeker".into(),
            armor: 16,
            zone_pos: 4,
        },
    ]
}

fn present_control_panel(win: &gtk4::ApplicationWindow) {
    win.present();
    // On Hyprland, `present()` alone won't raise a tiled window above a fullscreen game on the
    // same workspace; ask Hyprland to focus it cleanly on a detached thread.
    thread::spawn(|| {
        let _ = Command::new("hyprctl")
            .args(["dispatch", "focuswindow", "class:dev.faust.hdt-rs"])
            .output();
    });
}

fn format_diag_text(state: &SharedAppState, log_cfg_status: &str) -> String {
    let cards_info = format!(
        "{} ({} cards, build {})",
        state.db.source_label,
        state.db.len(),
        if state.db.build.is_empty() {
            "?"
        } else {
            &state.db.build
        }
    );
    let hero_info = if state.hero_stats.len() > 0 {
        format!(
            "{} heroes ({}, updated {})",
            state.hero_stats.len(),
            state.hero_stats.mmr_label(),
            state.hero_stats.last_updated.chars().take(10).collect::<String>()
        )
    } else {
        "loading…".into()
    };
    let comp_info = if state.comp_stats.len() > 0 {
        format!(
            "{} comps (updated {})",
            state.comp_stats.len(),
            state.comp_stats.last_updated.chars().take(10).collect::<String>()
        )
    } else {
        "loading…".into()
    };
    format!(
        "Cards: {cards_info}\nHero stats: {hero_info}\nComp stats: {comp_info}\nBob's Buddy engine: {}\nLog config: {log_cfg_status}\nLogs dir: {} ({:.1} MB)",
        state.bb_status,
        state.config.hearthstone_logs_dir.display(),
        logs_dir_size_bytes(&state.config.hearthstone_logs_dir) as f64 / (1024.0 * 1024.0),
    )
}

fn build_and_run(app: &Application, state: Rc<RefCell<SharedAppState>>) {
    let log_cfg_status = {
        let st = state.borrow();
        if st.config.auto_manage_log_config {
            match ensure_hearthstone_log_configs(&st.config) {
                Ok(msgs) => msgs.join(" · "),
                Err(e) => format!("Config warning: {e}"),
            }
        } else {
            "Auto log.config management disabled".into()
        }
    };

    let hud = Rc::new(OverlayHud::build(app));
    let panel = Rc::new(ControlPanel::build(app, &state.borrow().config));

    hud.sync_tier_buttons(
        state.borrow().browser_tier,
        state.borrow().config.show_tavern_tier_7,
    );
    hud.sync_effect_buttons(state.borrow().browser_effect.as_deref());
    panel
        .diag_lbl
        .set_text(&format_diag_text(&state.borrow(), &log_cfg_status));

    {
        let hud_map = Rc::clone(&hud);
        hud.win.connect_map(move |_| {
            hud_map.invalidate_input_region();
        });
    }

    hud.win.present();
    panel.win.present();

    // --- Wire Buff Tracker Pills + Popup (grace timer prevents hover flicker!) ---
    for (pill, kind) in [
        (&hud.spell_pill, BuffKind::SpellPower),
        (&hud.gold_pill, BuffKind::ExtraGold),
        (&hud.gem_pill, BuffKind::BloodGem),
        (&hud.undead_pill, BuffKind::UndeadAttack),
    ] {
        let motion = EventControllerMotion::new();
        let st_enter = Rc::clone(&state);
        motion.connect_enter(move |_, _, _| {
            let mut s = st_enter.borrow_mut();
            cancel_buff_leave(&mut s);
            if s.hovered_buff_kind != Some(kind) {
                s.hovered_buff_kind = Some(kind);
                s.last_buff_popup_sig.clear();
            }
        });
        let st_leave = Rc::clone(&state);
        motion.connect_leave(move |_| {
            schedule_buff_leave(&st_leave);
        });
        pill.add_controller(motion);

        let click = GestureClick::new();
        let st_click = Rc::clone(&state);
        click.connect_released(move |_, _, _, _| {
            let mut s = st_click.borrow_mut();
            cancel_buff_leave(&mut s);
            if s.pinned_buff_kind == Some(kind) {
                s.pinned_buff_kind = None;
            } else {
                s.pinned_buff_kind = Some(kind);
            }
            s.last_buff_bar_sig.clear();
            s.last_buff_popup_sig.clear();
        });
        pill.add_controller(click);
    }
    // Keep popup open smoothly while pointer is inside the buff minion cards popup
    {
        let pop_motion = EventControllerMotion::new();
        let st_enter = Rc::clone(&state);
        pop_motion.connect_enter(move |_, _, _| {
            let mut s = st_enter.borrow_mut();
            cancel_buff_leave(&mut s);
            s.hovering_buff_popup = true;
        });
        let st_leave = Rc::clone(&state);
        pop_motion.connect_leave(move |_| {
            {
                let mut s = st_leave.borrow_mut();
                s.hovering_buff_popup = false;
            }
            schedule_buff_leave(&st_leave);
        });
        hud.buff_popup.add_controller(pop_motion);
    }

    // --- Wire Overlay Chips ---
    {
        let st = Rc::clone(&state);
        hud.pool_chip_btn.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            if s.browser_expanded && s.drawer_mode == DrawerMode::Pool {
                s.browser_expanded = false;
            } else {
                s.browser_expanded = true;
                s.drawer_mode = DrawerMode::Pool;
            }
            s.last_top_right_sig.clear();
            s.last_ov_browser_sig.clear();
            s.last_ov_comps_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        hud.comps_chip_btn.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            if s.browser_expanded && s.drawer_mode == DrawerMode::Comps {
                s.browser_expanded = false;
            } else {
                s.browser_expanded = true;
                s.drawer_mode = DrawerMode::Comps;
            }
            s.last_top_right_sig.clear();
            s.last_ov_browser_sig.clear();
            s.last_ov_comps_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        hud.ov_comps_back_btn.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            s.ov_selected_comp_id = None;
            s.last_ov_comps_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        let cb = panel.comp_lobby_only_cb.clone();
        hud.ov_comps_pool_btn.connect_clicked(move |_| {
            {
                let mut s = st.borrow_mut();
                s.comp_lobby_only = true;
                s.last_ov_comps_sig.clear();
                s.last_comps_tab_sig.clear();
            }
            if !cb.is_active() {
                cb.set_active(true);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        let cb = panel.comp_lobby_only_cb.clone();
        hud.ov_comps_all_btn.connect_clicked(move |_| {
            {
                let mut s = st.borrow_mut();
                s.comp_lobby_only = false;
                s.last_ov_comps_sig.clear();
                s.last_comps_tab_sig.clear();
            }
            if cb.is_active() {
                cb.set_active(false);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        hud.browser_close_btn.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            s.browser_expanded = false;
            s.last_top_right_sig.clear();
            s.last_ov_browser_sig.clear();
            s.last_ov_comps_sig.clear();
        });
    }
    {
        let pw = panel.win.clone();
        hud.gear_chip.connect_clicked(move |_| {
            present_control_panel(&pw);
        });
    }

    let preview_snap_rc: Rc<UiSnapshot> = Rc::new(preview_snapshot());
    // --- Wire Portrait Hover + Click-to-Pin (with timeout_add_local_once delay) ---
    {
        let st = Rc::clone(&state);
        let pc = hud.portrait_col.clone();
        let prev_m = Rc::clone(&preview_snap_rc);
        let motion = EventControllerMotion::new();
        let handle_pos = move |y: f64| {
            let (pk, delay_ms, already_hovered, same_pending) = {
                let s = st.borrow();
                if !s.config.interactive_lobby_hover {
                    return;
                }
                let h = (pc.height() as f64).max(1.0);
                let idx = ((y / h) * 8.0).floor().clamp(0.0, 7.0) as usize;
                let lobby_src = if s.preview_mode {
                    &prev_m.lobby
                } else {
                    &s.last_snapshot.lobby
                };
                let Some(p) = lobby_src.get(idx) else {
                    return;
                };
                let pk = player_key(p);
                let same_hovered = s.hovered_player_key.as_deref() == Some(pk.as_str());
                let any_hovered = s.hovered_player_key.is_some();
                let same_pending = s.pending_hover_key.as_deref() == Some(pk.as_str());
                (
                    pk,
                    s.config.overlay_mouseover_trigger_delay_ms,
                    (same_hovered, any_hovered),
                    same_pending,
                )
            };

            if already_hovered.0 {
                return;
            }
            if delay_ms == 0 || already_hovered.1 {
                let mut s = st.borrow_mut();
                cancel_hover_timer(&mut s);
                s.hovered_player_key = Some(pk);
                s.last_lobby_sig.clear();
                return;
            }
            if same_pending {
                return;
            }

            let mut s = st.borrow_mut();
            cancel_hover_timer(&mut s);
            s.pending_hover_key = Some(pk.clone());
            let st_fire = Rc::clone(&st);
            let id = glib::timeout_add_local_once(Duration::from_millis(delay_ms), move || {
                let mut s = st_fire.borrow_mut();
                s.hover_timer = None;
                if s.pending_hover_key.as_deref() == Some(pk.as_str()) {
                    s.pending_hover_key = None;
                    s.hovered_player_key = Some(pk);
                    s.last_lobby_sig.clear();
                }
            });
            s.hover_timer = Some(id);
        };
        let hp_enter = handle_pos.clone();
        motion.connect_enter(move |_, _, y| hp_enter(y));
        motion.connect_motion(move |_, _, y| handle_pos(y));
        let st_leave = Rc::clone(&state);
        motion.connect_leave(move |_| {
            let mut s = st_leave.borrow_mut();
            cancel_hover_timer(&mut s);
            if s.hovered_player_key.take().is_some() {
                s.last_lobby_sig.clear();
            }
        });
        hud.portrait_col.add_controller(motion);

        let st_click = Rc::clone(&state);
        let pc_click = hud.portrait_col.clone();
        let prev_c = Rc::clone(&preview_snap_rc);
        let click = GestureClick::new();
        click.connect_released(move |_, _, _, y| {
            let mut s = st_click.borrow_mut();
            if !s.config.interactive_lobby_hover {
                return;
            }
            let h = (pc_click.height() as f64).max(1.0);
            let idx = ((y / h) * 8.0).floor().clamp(0.0, 7.0) as usize;
            let pk_opt = {
                let lobby_src = if s.preview_mode {
                    &prev_c.lobby
                } else {
                    &s.last_snapshot.lobby
                };
                lobby_src.get(idx).map(player_key)
            };
            if let Some(pk) = pk_opt {
                if s.pinned_player_key.as_deref() == Some(pk.as_str()) {
                    s.pinned_player_key = None;
                } else {
                    s.pinned_player_key = Some(pk);
                }
                s.last_lobby_sig.clear();
                s.last_popup_sig.clear();
            }
        });
        hud.portrait_col.add_controller(click);
    }

    // --- Wire Overlay Tier & Effect Chips (synced with Panel Dropdowns!) ---
    for &(tier_val, ref btn) in &hud.ov_tier_buttons {
        let st = Rc::clone(&state);
        let hud_c = Rc::clone(&hud);
        let tier_dd = panel.tier_dd.clone();
        btn.connect_clicked(move |_| {
            let inc_t7 = {
                let mut s = st.borrow_mut();
                s.browser_tier = tier_val;
                s.last_ov_browser_sig.clear();
                s.last_panel_pool_sig.clear();
                s.config.show_tavern_tier_7
            };
            hud_c.sync_tier_buttons(tier_val, inc_t7);
            let dd_idx = tier_val.map(|t| t as u32).unwrap_or(0);
            if tier_dd.selected() != dd_idx {
                tier_dd.set_selected(dd_idx);
            }
        });
    }
    for (eff_opt, btn) in &hud.ov_effect_buttons {
        let st = Rc::clone(&state);
        let hud_c = Rc::clone(&hud);
        let eff_dd = panel.effect_dd.clone();
        let eff_clone = eff_opt.clone();
        btn.connect_clicked(move |_| {
            {
                let mut s = st.borrow_mut();
                s.browser_effect = eff_clone.clone();
                s.last_ov_browser_sig.clear();
                s.last_panel_pool_sig.clear();
            }
            hud_c.ov_effect_revealer.set_reveal_child(false);
            hud_c.sync_effect_buttons(eff_clone.as_deref());
            let target_idx = eff_clone
                .as_deref()
                .and_then(|name| ALL_EFFECT_FILTERS.iter().position(|&x| x == name))
                .unwrap_or(0) as u32;
            if eff_dd.selected() != target_idx {
                eff_dd.set_selected(target_idx);
            }
        });
    }

    // --- Wire Panel Header Controls ---
    {
        let st = Rc::clone(&state);
        panel.header_overlay_cb.connect_toggled(move |cb| {
            st.borrow_mut().overlay_user_visible = cb.is_active();
        });
    }
    {
        let st = Rc::clone(&state);
        panel.header_preview_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.preview_mode = cb.is_active();
            s.last_odds_sig.clear();
            s.last_top_right_sig.clear();
            s.last_lobby_sig.clear();
            s.last_opp_sig.clear();
            s.last_friendly_sig.clear();
            s.last_popup_sig.clear();
            s.last_ov_browser_sig.clear();
            s.last_ov_tribes_sig.clear();
            s.last_recap_sig.clear();
            s.last_live_sig.clear();
        });
    }
    {
        let app_c = app.clone();
        let st = Rc::clone(&state);
        panel.quit_btn.connect_clicked(move |_| {
            let _ = st.borrow().config.save();
            app_c.quit();
        });
    }

    // --- Wire Settings Signals (debounced saves!) ---
    macro_rules! bind_bool {
        ($cb:expr, $field:ident) => {{
            let st = Rc::clone(&state);
            $cb.connect_toggled(move |cb| {
                {
                    let mut s = st.borrow_mut();
                    s.config.$field = cb.is_active();
                    s.last_lobby_sig.clear();
                    s.last_ov_browser_sig.clear();
                    s.last_panel_pool_sig.clear();
                    s.last_recap_sig.clear();
                    s.last_odds_sig.clear();
                    s.last_top_right_sig.clear();
                }
                schedule_config_save(&st);
            });
        }};
    }
    bind_bool!(panel.ct_cb, click_through);
    bind_bool!(panel.bob_combat_cb, show_bobs_buddy_during_combat);
    bind_bool!(panel.bob_shop_cb, show_bobs_buddy_during_shopping);
    bind_bool!(panel.hero_select_cb, show_hero_select_overlay);
    bind_bool!(panel.hover_cb, interactive_lobby_hover);
    {
        let st = Rc::clone(&state);
        panel.preview_hero_select_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.preview_hero_select = cb.is_active();
            s.last_hero_select_sig.clear();
        });
    }
    bind_bool!(panel.tier_tribe_cb, show_leaderboard_tier_and_tribe);
    bind_bool!(panel.show_lobby_cb, show_lobby_in_overlay);
    bind_bool!(panel.browser_btn_cb, show_minion_browser_button);
    bind_bool!(panel.recap_menu_cb, show_session_recap_between_games);
    bind_bool!(panel.recap_game_cb, show_session_recap_in_game);
    bind_bool!(panel.show_opp_cb, show_opponent_board_hud);
    bind_bool!(panel.show_friendly_cb, show_friendly_board_hud);
    bind_bool!(panel.show_buff_tracker_cb, show_buff_tracker);

    {
        let st = Rc::clone(&state);
        panel.only_hs_cb.connect_toggled(move |cb| {
            let active = cb.is_active();
            {
                let mut s = st.borrow_mut();
                s.config.only_show_over_hearthstone = active;
                s.only_hs_flag.store(active, Ordering::Relaxed);
                if !active {
                    s.hs_ws_visible = true;
                }
            }
            schedule_config_save(&st);
        });
    }
    {
        let st = Rc::clone(&state);
        let hud_c = Rc::clone(&hud);
        panel.tier7_cb.connect_toggled(move |cb| {
            let inc_t7 = cb.is_active();
            let sel_tier = {
                let mut s = st.borrow_mut();
                s.config.show_tavern_tier_7 = inc_t7;
                if !inc_t7 && s.browser_tier == Some(7) {
                    s.browser_tier = None;
                }
                s.last_ov_browser_sig.clear();
                s.last_panel_pool_sig.clear();
                s.browser_tier
            };
            hud_c.sync_tier_buttons(sel_tier, inc_t7);
            schedule_config_save(&st);
        });
    }
    {
        let st = Rc::clone(&state);
        panel.theme_dd.connect_selected_notify(move |dd| {
            let theme = OverlayTheme::from_index(dd.selected());
            {
                let mut s = st.borrow_mut();
                s.config.overlay_theme = theme;
                let op = s.config.overlay_opacity;
                if let Some(ref provider) = s.css_provider {
                    theme::load_theme_css(provider, theme, op);
                }
            }
            schedule_config_save(&st);
        });
    }
    {
        let st = Rc::clone(&state);
        panel.opacity_scale.connect_value_changed(move |sc| {
            let v = sc.value();
            {
                let mut s = st.borrow_mut();
                s.config.overlay_opacity = v;
                let theme = s.config.overlay_theme;
                if let Some(ref provider) = s.css_provider {
                    theme::load_theme_css(provider, theme, v);
                }
            }
            schedule_config_save(&st);
        });
    }
    {
        let st = Rc::clone(&state);
        panel.delay_spin.connect_value_changed(move |sp| {
            st.borrow_mut().config.overlay_mouseover_trigger_delay_ms = sp.value() as u64;
            schedule_config_save(&st);
        });
    }
    {
        let st = Rc::clone(&state);
        panel.sim_spin.connect_value_changed(move |sp| {
            let iters = sp.value() as usize;
            {
                let mut s = st.borrow_mut();
                s.config.sim_iterations = iters;
                s.tracker.sim_iterations = iters;
            }
            schedule_config_save(&st);
        });
    }

    macro_rules! bind_cal {
        ($sp:expr, $field:ident) => {{
            let st = Rc::clone(&state);
            let hud_c = Rc::clone(&hud);
            $sp.connect_value_changed(move |sp| {
                {
                    let mut s = st.borrow_mut();
                    s.config.$field = sp.value();
                    s.last_lobby_sig.clear();
                }
                hud_c.invalidate_input_region();
                schedule_config_save(&st);
            });
        }};
    }
    bind_cal!(panel.col_x_spin, portrait_col_x);
    bind_cal!(panel.col_y_spin, portrait_col_y);
    bind_cal!(panel.col_w_spin, portrait_col_w);
    bind_cal!(panel.col_h_spin, portrait_col_h);
    {
        let st = Rc::clone(&state);
        panel.hero_select_y_spin.connect_value_changed(move |sp| {
            let mut s = st.borrow_mut();
            s.config.hero_select_y = sp.value();
            s.last_hero_select_sig.clear();
            schedule_config_save(&st);
        });
    }

    {
        let st = Rc::clone(&state);
        let p_c = Rc::clone(&panel);
        let hud_c = Rc::clone(&hud);
        panel.reset_cal_btn.connect_clicked(move |_| {
            let (x, y, w, h, hy) = {
                let mut s = st.borrow_mut();
                s.config.reset_portrait_calibration();
                s.last_lobby_sig.clear();
                s.last_hero_select_sig.clear();
                (
                    s.config.portrait_col_x,
                    s.config.portrait_col_y,
                    s.config.portrait_col_w,
                    s.config.portrait_col_h,
                    s.config.hero_select_y,
                )
            };
            p_c.col_x_spin.set_value(x);
            p_c.col_y_spin.set_value(y);
            p_c.col_w_spin.set_value(w);
            p_c.col_h_spin.set_value(h);
            p_c.hero_select_y_spin.set_value(hy);
            hud_c.invalidate_input_region();
            p_c.action_status_lbl
                .set_text("Calibration reset to 16:10 defaults.");
            schedule_config_save(&st);
        });
    }

    // --- Wire Pool Filter Controls ---
    {
        let st = Rc::clone(&state);
        panel.search_entry.connect_changed(move |e| {
            let mut s = st.borrow_mut();
            s.browser_search = e.text().to_string();
            s.last_ov_browser_sig.clear();
            s.last_panel_pool_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        let hud_c = Rc::clone(&hud);
        panel.tier_dd.connect_selected_notify(move |dd| {
            let tier = match dd.selected() {
                1..=7 => Some(dd.selected() as u8),
                _ => None,
            };
            let inc_t7 = {
                let mut s = st.borrow_mut();
                s.browser_tier = tier;
                s.last_ov_browser_sig.clear();
                s.last_panel_pool_sig.clear();
                s.config.show_tavern_tier_7
            };
            hud_c.sync_tier_buttons(tier, inc_t7);
        });
    }
    {
        let st = Rc::clone(&state);
        panel.tribe_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            let mut s = st.borrow_mut();
            s.browser_tribe = if idx == 0 {
                None
            } else {
                TRIBE_FILTER_NAMES.get(idx).map(|x| (*x).to_string())
            };
            s.last_ov_browser_sig.clear();
            s.last_ov_tribes_sig.clear();
            s.last_panel_pool_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        let hud_c = Rc::clone(&hud);
        panel.effect_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            let eff = if idx == 0 {
                None
            } else {
                ALL_EFFECT_FILTERS.get(idx).map(|x| (*x).to_string())
            };
            {
                let mut s = st.borrow_mut();
                s.browser_effect = eff.clone();
                s.last_ov_browser_sig.clear();
                s.last_panel_pool_sig.clear();
            }
            hud_c.sync_effect_buttons(eff.as_deref());
        });
    }

    // --- Maintenance Buttons ---
    {
        let st = Rc::clone(&state);
        let msg = panel.action_status_lbl.clone();
        panel.fix_cfg_btn.connect_clicked(move |_| {
            let cfg = st.borrow().config.clone();
            match ensure_hearthstone_log_configs(&cfg) {
                Ok(lines) => msg.set_text(&lines.join(" · ")),
                Err(e) => msg.set_text(&format!("Error: {e}")),
            }
        });
    }

    let (bg_tx, bg_rx) = mpsc::channel::<BgResult>();
    {
        let tx = bg_tx.clone();
        let st = Rc::clone(&state);
        let msg = panel.action_status_lbl.clone();
        panel.rebuild_btn.connect_clicked(move |_| {
            let path = st.borrow().config.local_card_defs_path.clone();
            if let Some(p) = path {
                msg.set_text("Rebuilding cache from local CardDefs.base.xml…");
                let tx2 = tx.clone();
                thread::spawn(move || {
                    let _ = tx2.send(BgResult::CardsRefreshed(CardDb::rebuild_from_local_xml(&p)));
                });
            } else {
                msg.set_text("No local CardDefs.base.xml configured.");
            }
        });
    }
    {
        let tx = bg_tx.clone();
        let msg = panel.action_status_lbl.clone();
        panel.fetch_btn.connect_clicked(move |_| {
            msg.set_text("Downloading latest cards from HearthstoneJSON…");
            let tx2 = tx.clone();
            thread::spawn(move || {
                let _ = tx2.send(BgResult::CardsRefreshed(CardDb::refresh_from_network()));
            });
        });
    }
    {
        let tx = bg_tx.clone();
        let st = Rc::clone(&state);
        let msg = panel.action_status_lbl.clone();
        panel.fetch_heroes_btn.connect_clicked(move |_| {
            let pct = st.borrow().config.hero_stats_mmr_percentile;
            msg.set_text(&format!("Fetching BG hero tier stats (Top {pct}%)…"));
            let tx2 = tx.clone();
            thread::spawn(move || {
                let _ = tx2.send(BgResult::HeroStatsRefreshed(HeroStatsDb::fetch_live(pct)));
            });
        });
    }
    {
        let tx = bg_tx.clone();
        let msg = panel.action_status_lbl.clone();
        panel.fetch_comps_btn.connect_clicked(move |_| {
            msg.set_text("Fetching BG meta comps tier list…");
            let tx2 = tx.clone();
            thread::spawn(move || {
                let _ = tx2.send(BgResult::CompStatsRefreshed(CompStatsDb::fetch_live()));
            });
        });
    }
    // Wire Comps tab search, lobby-only toggle, and sort dropdown
    {
        let st = Rc::clone(&state);
        panel.comp_search_entry.connect_changed(move |e| {
            let mut s = st.borrow_mut();
            s.comp_search = e.text().to_string();
            s.last_comps_tab_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        panel.comp_lobby_only_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.comp_lobby_only = cb.is_active();
            s.last_comps_tab_sig.clear();
            s.last_ov_comps_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        panel.comp_sort_dd.connect_selected_notify(move |dd| {
            let mut s = st.borrow_mut();
            s.comp_sort_idx = dd.selected();
            s.last_comps_tab_sig.clear();
        });
    }
    // Wire Heroes tab search/sort + synced MMR dropdowns
    {
        let st = Rc::clone(&state);
        panel.hero_search_entry.connect_changed(move |e| {
            let mut s = st.borrow_mut();
            s.hero_search = e.text().to_string();
            s.last_heroes_tab_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        panel.hero_sort_dd.connect_selected_notify(move |dd| {
            let mut s = st.borrow_mut();
            s.hero_sort_idx = dd.selected();
            s.last_heroes_tab_sig.clear();
        });
    }
    {
        let mmr_group = vec![
            panel.hero_mmr_dd.clone(),
            panel.comp_mmr_dd.clone(),
            panel.hero_mmr_settings_dd.clone(),
        ];
        for source_dd in &mmr_group {
            let st = Rc::clone(&state);
            let tx = bg_tx.clone();
            let msg = panel.action_status_lbl.clone();
            let group_c = mmr_group.clone();
            let src_ptr = source_dd.as_ptr();
            source_dd.connect_selected_notify(move |dd| {
                let idx = dd.selected();
                let pct = mmr_percentile_from_index(idx);
                for other in &group_c {
                    if other.as_ptr() != src_ptr && other.selected() != idx {
                        other.set_selected(idx);
                    }
                }
                let changed = {
                    let mut s = st.borrow_mut();
                    if s.config.hero_stats_mmr_percentile == pct {
                        false
                    } else {
                        s.config.hero_stats_mmr_percentile = pct;
                        if let Some(cached) = HeroStatsDb::load_cached(pct) {
                            s.hero_stats = cached;
                        }
                        s.last_hero_select_sig.clear();
                        s.last_heroes_tab_sig.clear();
                        s.last_comps_tab_sig.clear();
                        s.last_ov_comps_sig.clear();
                        true
                    }
                };
                if changed {
                    schedule_config_save(&st);
                    msg.set_text(&format!("Fetching BG hero stats (Top {pct}%)…"));
                    let tx2 = tx.clone();
                    thread::spawn(move || {
                        let _ = tx2.send(BgResult::HeroStatsRefreshed(
                            HeroStatsDb::load_or_fetch_sync(pct),
                        ));
                    });
                }
            });
        }
    }
    // Kick off non-blocking startup hero & comp stats fetch if cache is missing or stale
    {
        let (need_heroes, need_comps, pct) = {
            let s = state.borrow();
            (
                s.hero_stats.is_stale(),
                s.comp_stats.is_stale(),
                s.config.hero_stats_mmr_percentile,
            )
        };
        if need_heroes {
            let tx = bg_tx.clone();
            thread::spawn(move || {
                let _ = tx.send(BgResult::HeroStatsRefreshed(HeroStatsDb::fetch_live(pct)));
            });
        }
        if need_comps {
            let tx = bg_tx.clone();
            thread::spawn(move || {
                let _ = tx.send(BgResult::CompStatsRefreshed(CompStatsDb::fetch_live()));
            });
        }
    }

    // --- Background Hyprland Workspace Watcher (never blocks GTK thread!) ---
    let (ws_tx, ws_rx) = mpsc::channel::<bool>();
    {
        let only_hs_flag = Arc::clone(&state.borrow().only_hs_flag);
        thread::spawn(move || loop {
            if only_hs_flag.load(Ordering::Relaxed) {
                let vis = is_hearthstone_on_active_workspace();
                if ws_tx.send(vis).is_err() {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(450));
        });
    }

    // --- Background Native dotnet Bob's Buddy Worker (warm-up + job coalescing!) ---
    let bb_slot: Arc<(Mutex<Option<(CombatSimJob, usize)>>, Condvar)> =
        Arc::new((Mutex::new(None), Condvar::new()));
    let (bb_msg_tx, bb_msg_rx) = mpsc::channel::<BbMsg>();
    if BobsBuddyClient::is_available() {
        let slot = Arc::clone(&bb_slot);
        thread::spawn(move || {
            let mut client = BobsBuddyClient::new();
            let _ = client.warm_up();
            let _ = bb_msg_tx.send(BbMsg::Status(client.status_label()));
            loop {
                let (job, iters) = {
                    let (lock, cv) = &*slot;
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    while guard.is_none() {
                        guard = match cv.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    guard.take().unwrap()
                };
                match client.simulate(
                    &job.friendly,
                    &job.opponent,
                    job.friendly_tier,
                    job.opponent_tier,
                    job.friendly_hp,
                    job.opponent_hp,
                    job.turn,
                    job.damage_cap,
                    job.is_duos,
                    &job.available_races,
                    &job.friendly_buffs,
                    &job.opponent_buffs,
                    iters.max(2000),
                    1800,
                ) {
                    Ok(odds) => {
                        let _ = bb_msg_tx.send(BbMsg::Status(client.status_label()));
                        if bb_msg_tx.send(BbMsg::Result(job.seq, odds)).is_err() {
                            break;
                        }
                    }
                    Err(_) => {
                        let _ = bb_msg_tx.send(BbMsg::Status(client.status_label()));
                    }
                }
            }
        });
    }

    // --- Main GTK Poll Loop (100ms, heavily dirty-checked) ---
    let poll_ms = state.borrow().config.poll_interval_ms.max(50);
    let mut tick_count: u64 = 0;
    let log_cfg_status_c = log_cfg_status.clone();

    glib::timeout_add_local(Duration::from_millis(poll_ms), move || {
        tick_count += 1;

        // 1. Drain workspace visibility updates
        while let Ok(vis) = ws_rx.try_recv() {
            state.borrow_mut().hs_ws_visible = vis;
        }

        // 2. Drain Bob's Buddy results & status updates
        while let Ok(msg) = bb_msg_rx.try_recv() {
            match msg {
                BbMsg::Status(status) => {
                    let changed = {
                        let mut s = state.borrow_mut();
                        if s.bb_status != status {
                            s.bb_status = status;
                            true
                        } else {
                            false
                        }
                    };
                    if changed && panel.win.is_visible() {
                        panel
                            .diag_lbl
                            .set_text(&format_diag_text(&state.borrow(), &log_cfg_status_c));
                    }
                }
                BbMsg::Result(seq, odds) => {
                    let mut s = state.borrow_mut();
                    let SharedAppState {
                        tracker,
                        db,
                        last_snapshot,
                        ..
                    } = &mut *s;
                    tracker.apply_external_odds(seq, odds);
                    *last_snapshot = Rc::new(tracker.snapshot(db));
                    s.last_odds_sig.clear();
                }
            }
        }

        // 3. Drain CardDb refreshes
        while let Ok(res) = bg_rx.try_recv() {
            match res {
                BgResult::CardsRefreshed(Ok(new_db)) => {
                    panel.action_status_lbl.set_text(&format!(
                        "Loaded {} cards from {} (build {})",
                        new_db.len(),
                        new_db.source_label,
                        new_db.build
                    ));
                    {
                        let mut s = state.borrow_mut();
                        s.db = new_db;
                        s.last_ov_browser_sig.clear();
                        s.last_panel_pool_sig.clear();
                    }
                    panel
                        .diag_lbl
                        .set_text(&format_diag_text(&state.borrow(), &log_cfg_status_c));
                }
                BgResult::CardsRefreshed(Err(e)) => {
                    panel
                        .action_status_lbl
                        .set_text(&format!("Card refresh failed: {e}"));
                }
                BgResult::HeroStatsRefreshed(Ok(hdb)) => {
                    let cur_pct = state.borrow().config.hero_stats_mmr_percentile;
                    if hdb.mmr_percentile == cur_pct {
                        panel.action_status_lbl.set_text(&format!(
                            "Loaded {} hero stats ({})",
                            hdb.len(),
                            hdb.mmr_label()
                        ));
                        let mut s = state.borrow_mut();
                        s.hero_stats = hdb;
                        s.last_hero_select_sig.clear();
                        s.last_heroes_tab_sig.clear();
                    }
                    panel
                        .diag_lbl
                        .set_text(&format_diag_text(&state.borrow(), &log_cfg_status_c));
                }
                BgResult::HeroStatsRefreshed(Err(e)) => {
                    panel
                        .action_status_lbl
                        .set_text(&format!("Hero stats fetch failed: {e}"));
                }
                BgResult::CompStatsRefreshed(Ok(cdb)) => {
                    panel.action_status_lbl.set_text(&format!(
                        "Loaded {} meta comps ({} games)",
                        cdb.len(),
                        cdb.total_data_points
                    ));
                    {
                        let mut s = state.borrow_mut();
                        s.comp_stats = cdb;
                        s.last_comps_tab_sig.clear();
                        s.last_ov_comps_sig.clear();
                    }
                    panel
                        .diag_lbl
                        .set_text(&format_diag_text(&state.borrow(), &log_cfg_status_c));
                }
                BgResult::CompStatsRefreshed(Err(e)) => {
                    panel
                        .action_status_lbl
                        .set_text(&format!("Meta comps fetch failed: {e}"));
                }
            }
        }

        // 4. Drain ArtCache arrivals (immediate for popup/opp, debounced 250ms for FlowBox grids!)
        if state.borrow_mut().art.poll_ready() {
            let mut s = state.borrow_mut();
            s.last_opp_sig.clear();
            s.last_popup_sig.clear();
            s.last_live_sig.clear();
            s.last_hist_sig.clear();
            s.last_hero_select_sig.clear();
            s.last_buff_popup_sig.clear();
            if s.art_refresh_timer.is_none() {
                let st_deb = Rc::clone(&state);
                let id = glib::timeout_add_local_once(Duration::from_millis(250), move || {
                    let mut s = st_deb.borrow_mut();
                    s.art_refresh_timer = None;
                    s.last_ov_browser_sig.clear();
                    s.last_panel_pool_sig.clear();
                    s.last_heroes_tab_sig.clear();
                    s.last_comps_tab_sig.clear();
                    s.last_ov_comps_sig.clear();
                });
                s.art_refresh_timer = Some(id);
            }
        }

        // 5. Tail Power.log & read flags
        let (
            only_hs,
            user_vis,
            hs_ws_vis,
            is_preview,
            ct,
            hv,
            show_lobby,
            show_tier_tribe,
            show_opp,
            show_friendly,
            bob_combat,
            bob_shop,
            show_browser_btn,
            browser_expanded,
            include_t7,
            recap_menu,
            recap_game,
            col_fx,
            col_fy,
            col_fw,
            col_fh,
            active_key,
            is_pinned_active,
        ) = {
            let mut s = state.borrow_mut();
            let SharedAppState {
                tailer,
                tracker,
                db,
                history,
                last_snapshot,
                hovered_player_key,
                pinned_player_key,
                ..
            } = &mut *s;
            let did_change = tailer.poll(tracker, db, history);
            if let Some(job) = tracker.pending_bobs_buddy_job.take() {
                let (lock, cv) = &*bb_slot;
                if let Ok(mut guard) = lock.lock() {
                    *guard = Some((job, tracker.sim_iterations.max(4000)));
                    cv.notify_one();
                }
            }
            if did_change || tick_count == 1 {
                *last_snapshot = Rc::new(tracker.snapshot(db));
            }
            let (active, pinned) = if let Some(ref hk) = hovered_player_key {
                (Some(hk.clone()), pinned_player_key.as_deref() == Some(hk.as_str()))
            } else if let Some(ref pk) = pinned_player_key {
                (Some(pk.clone()), true)
            } else {
                (None, false)
            };
            let c = &s.config;
            (
                c.only_show_over_hearthstone,
                s.overlay_user_visible,
                s.hs_ws_visible,
                s.preview_mode,
                c.click_through,
                c.interactive_lobby_hover,
                c.show_lobby_in_overlay,
                c.show_leaderboard_tier_and_tribe,
                c.show_opponent_board_hud,
                c.show_friendly_board_hud,
                c.show_bobs_buddy_during_combat,
                c.show_bobs_buddy_during_shopping,
                c.show_minion_browser_button,
                s.browser_expanded,
                c.show_tavern_tier_7,
                c.show_session_recap_between_games,
                c.show_session_recap_in_game,
                c.portrait_col_x,
                c.portrait_col_y,
                c.portrait_col_w,
                c.portrait_col_h,
                active,
                pinned,
            )
        };

        let should_show_overlay = user_vis && (is_preview || !only_hs || hs_ws_vis);
        if hud.win.is_visible() != should_show_overlay {
            hud.win.set_visible(should_show_overlay);
            if should_show_overlay {
                hud.invalidate_input_region();
            }
        }

        let hud_snap: Rc<UiSnapshot> = if is_preview {
            Rc::clone(&preview_snap_rc)
        } else {
            Rc::clone(&state.borrow().last_snapshot)
        };

        // Hide `GameOver` from the live HUD (keep showing `Combat` + odds bar) so the log's
        // server-side outcome never spoils the final fight while animations are still playing!
        let display_phase = if hud_snap.phase == BgPhase::GameOver && hud_snap.turn > 0 {
            BgPhase::Combat
        } else {
            hud_snap.phase
        };
        let in_match = is_preview
            || (hud_snap.is_battlegrounds
                && display_phase != BgPhase::Menu
                && hud_snap.turn > 0);

        // --- ZONE 1: Bob's Buddy Pill (dirty-checked!) ---
        let show_bob = in_match
            && ((display_phase == BgPhase::Combat && bob_combat)
                || (display_phase == BgPhase::Recruit && bob_shop));
        if hud.odds_banner.is_visible() != show_bob {
            hud.odds_banner.set_visible(show_bob);
        }
        let odds_sig = match &hud_snap.last_combat_odds {
            Some(o) => format!(
                "{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                hud_snap.phase,
                o.iterations,
                o.wins,
                o.ties,
                o.losses,
                o.lethal_for,
                o.lethal_against,
                o.max_damage_for,
                o.max_damage_against,
                o.total_damage_delta,
                o.engine,
                o.approx
            ),
            None => format!("{:?}|none", hud_snap.phase),
        };
        let odds_changed = odds_sig != state.borrow().last_odds_sig;

        if odds_changed {
            state.borrow_mut().last_odds_sig = odds_sig;
            let is_recruit = hud_snap.phase == BgPhase::Recruit;
            if is_recruit {
                hud.odds_banner.add_css_class("hud-odds-compact");
                hud.odds_banner.set_size_request(-1, -1);
                hud.odds_prefix_lbl.set_text("Last:");
                hud.odds_bar.set_visible(false);
                hud.odds_detail_row.set_visible(false);
                hud.odds_meta_lbl.set_visible(true);
            } else {
                hud.odds_banner.remove_css_class("hud-odds-compact");
                hud.odds_banner.set_size_request(420, -1);
                hud.odds_prefix_lbl.set_text("");
                hud.odds_bar.set_visible(true);
                hud.odds_detail_row.set_visible(true);
                hud.odds_meta_lbl.set_visible(false);
            }
            if let Some(ref odds) = hud_snap.last_combat_odds {
                let win_p = odds.win_pct();
                let tie_p = odds.tie_pct();
                let loss_p = odds.loss_pct();
                let kill_p = odds.lethal_for_pct();
                let die_p = odds.lethal_against_pct();
                let avg = odds.avg_damage();
                let iters_lbl = if odds.iterations >= 1000 {
                    format!("{:.1}k", odds.iterations as f64 / 1000.0)
                } else {
                    format!("{}", odds.iterations)
                };
                let eng_tag = if odds.engine == "Bob's Buddy" {
                    "BB"
                } else if odds.approx {
                    "≈"
                } else {
                    "Rust"
                };

                hud.win_lbl.set_text(&format!("WIN {win_p:.1}%"));
                hud.tie_lbl.set_text(&format!("TIE {tie_p:.1}%"));
                hud.loss_lbl.set_text(&format!("LOSS {loss_p:.1}%"));

                // Compact inline summary for Recruit "Last:" pill
                hud.odds_meta_lbl.set_text(&format!(
                    "Avg {avg:+.1} · Kill {kill_p:.1}% · Die {die_p:.1}% · {eng_tag}"
                ));

                // Detailed telemetry row during Combat
                hud.odds_avg_pill.set_text(&format!("Avg {avg:+.1}"));
                hud.odds_kill_pill.set_text(&format!("Kill {kill_p:.1}%"));
                if kill_p > 0.0 {
                    hud.odds_kill_pill.add_css_class("odds-lethal-for");
                } else {
                    hud.odds_kill_pill.remove_css_class("odds-lethal-for");
                }
                hud.odds_die_pill.set_text(&format!("Die {die_p:.1}%"));
                if die_p > 0.0 {
                    hud.odds_die_pill.add_css_class("odds-lethal-against");
                } else {
                    hud.odds_die_pill.remove_css_class("odds-lethal-against");
                }
                hud.odds_range_pill.set_text(&format!(
                    "Dmg -{}..+{}",
                    odds.max_damage_against, odds.max_damage_for
                ));
                hud.odds_engine_pill
                    .set_text(&format!("{eng_tag} · {iters_lbl}"));

                *hud.odds_ratios.borrow_mut() = (win_p, tie_p, loss_p);
            } else {
                hud.win_lbl.set_text("WIN —");
                hud.tie_lbl.set_text("TIE —");
                hud.loss_lbl.set_text("LOSS —");
                hud.odds_meta_lbl.set_text("waiting");
                hud.odds_avg_pill.set_text("Avg —");
                hud.odds_kill_pill.set_text("Kill —");
                hud.odds_kill_pill.remove_css_class("odds-lethal-for");
                hud.odds_die_pill.set_text("Die —");
                hud.odds_die_pill.remove_css_class("odds-lethal-against");
                hud.odds_range_pill.set_text("Dmg —");
                hud.odds_engine_pill.set_text("—");
                *hud.odds_ratios.borrow_mut() = (0.0, 0.0, 0.0);
            }
            hud.odds_bar.queue_draw();
        }

        // --- ZONE 2: Top-Right Bar (dirty-checked, no spoilers & no timer!) ---
        let drawer_mode = state.borrow().drawer_mode;
        let top_right_sig = format!(
            "{}|{}|{:?}|{}|{}|{}|{:?}",
            hud_snap.is_battlegrounds,
            hud_snap.is_duos,
            display_phase,
            hud_snap.turn,
            show_browser_btn,
            browser_expanded,
            drawer_mode,
        );
        if top_right_sig != state.borrow().last_top_right_sig {
            state.borrow_mut().last_top_right_sig = top_right_sig;
            if hud_snap.is_battlegrounds && hud_snap.turn > 0 {
                let mode = if hud_snap.is_duos { "Duos " } else { "T" };
                hud.turn_lbl.set_text(&format!("{mode}{}", hud_snap.turn));
            } else {
                hud.turn_lbl.set_text("hdt-rs");
            }
            hud.phase_lbl.set_text(display_phase.label());
            hud.phase_lbl.remove_css_class("phase-combat");
            hud.phase_lbl.remove_css_class("phase-recruit");
            match display_phase {
                BgPhase::Combat => hud.phase_lbl.add_css_class("phase-combat"),
                BgPhase::Recruit => hud.phase_lbl.add_css_class("phase-recruit"),
                _ => {}
            }
            hud.pool_chip_btn.set_visible(show_browser_btn);
            hud.comps_chip_btn.set_visible(show_browser_btn);
            if browser_expanded && drawer_mode == DrawerMode::Pool {
                hud.pool_chip_btn.add_css_class("hud-chip-active");
                hud.pool_chip_btn.set_label("POOL ▴");
            } else {
                hud.pool_chip_btn.remove_css_class("hud-chip-active");
                hud.pool_chip_btn.set_label("POOL ▾");
            }
            if browser_expanded && drawer_mode == DrawerMode::Comps {
                hud.comps_chip_btn.add_css_class("hud-chip-active");
                hud.comps_chip_btn.set_label("COMPS ▴");
            } else {
                hud.comps_chip_btn.remove_css_class("hud-chip-active");
                hud.comps_chip_btn.set_label("COMPS ▾");
            }
        }

        // --- ZONE 3: Left Portrait Hover Strip (to the left of Hearthstone's portraits) ---
        let ow = hud.win.width() as f64;
        let oh = hud.win.height() as f64;
        let col_x = if ow > 200.0 { (ow * col_fx).round() as i32 } else { 9 };
        let col_y = if oh > 200.0 { (oh * col_fy).round() as i32 } else { 140 };
        let col_w = if ow > 200.0 { (ow * col_fw).round().max(54.0) as i32 } else { 100 };
        let col_h = if oh > 200.0 { (oh * col_fh).round().max(300.0) as i32 } else { 669 };
        // Place popup to the right of Hearthstone's in-game portrait column so hovering the
        // left strip doesn't cover the hero face, HP, armor, or medallion.
        let popup_x = if ow > 200.0 {
            (col_x + col_w + 12).max((ow * 0.158).round() as i32)
        } else {
            col_x + col_w + 12
        };

        let show_portrait_layer = hud_snap.phase != BgPhase::Mulligan
            && !state.borrow().preview_hero_select
            && (hv || show_lobby || show_tier_tribe)
            && (is_preview || !hud_snap.lobby.is_empty());
        if hud.portrait_col.is_visible() != show_portrait_layer {
            hud.portrait_col.set_visible(show_portrait_layer);
        }

        let lobby_sig = format!(
            "{:?}|{}|{}|{}|{}|{}x{}|{:.3},{:.3},{:.3},{:.3}|{}",
            active_key,
            is_preview,
            show_lobby,
            show_tier_tribe,
            hv,
            ow.round() as i32,
            oh.round() as i32,
            col_fx,
            col_fy,
            col_fw,
            col_fh,
            hud_snap
                .lobby
                .iter()
                .map(|p| format!(
                    "{}:{}:{}:{}:{}:{:?}",
                    p.card_id,
                    p.leaderboard_place,
                    p.tech_level,
                    p.is_dead,
                    p.last_seen_turn.unwrap_or(0),
                    p.main_tribe
                ))
                .collect::<Vec<_>>()
                .join(",")
        );
        if show_portrait_layer && lobby_sig != state.borrow().last_lobby_sig {
            state.borrow_mut().last_lobby_sig = lobby_sig;
            hud.portrait_col.set_margin_start(col_x);
            hud.portrait_col.set_margin_top(col_y);
            hud.portrait_col.set_size_request(col_w, col_h);
            hud.hover_popup.set_margin_start(popup_x);
            if is_preview {
                hud.portrait_col.add_css_class("portrait-col-preview");
            } else {
                hud.portrait_col.remove_css_class("portrait-col-preview");
            }
            clear_children(&hud.portrait_col);
            for idx in 0..8 {
                let maybe_p = hud_snap.lobby.get(idx);
                let slot = Overlay::new();
                slot.add_css_class("portrait-slot");
                slot.set_vexpand(true);
                slot.set_hexpand(true);
                if is_preview {
                    slot.add_css_class("portrait-slot-preview");
                }
                let bg = GtkBox::new(Orientation::Vertical, 0);
                slot.set_child(Some(&bg));
                if let Some(p) = maybe_p {
                    let pkey = player_key(p);
                    let is_active = active_key.as_deref() == Some(pkey.as_str());
                    let is_next = p.is_next_opponent && p.is_alive();
                    if is_active {
                        slot.add_css_class("portrait-slot-active");
                    } else if is_next {
                        slot.add_css_class("portrait-slot-next");
                    }
                    let side_pill = GtkBox::new(Orientation::Vertical, 2);
                    side_pill.add_css_class("portrait-side-pill");
                    if is_active {
                        side_pill.add_css_class("portrait-side-pill-active");
                    } else if is_next {
                        side_pill.add_css_class("portrait-side-pill-next");
                    }
                    side_pill.set_halign(Align::End);
                    side_pill.set_valign(Align::Center);
                    side_pill.set_margin_end(2);

                    let mut has_chip = false;
                    if show_lobby {
                        if let Some(t) = p.last_seen_turn {
                            let seen_txt = if is_next {
                                format!("⚔ T{t}")
                            } else {
                                format!("T{t}")
                            };
                            let seen = Label::new(Some(&seen_txt));
                            seen.add_css_class("portrait-seen-chip");
                            seen.set_halign(Align::End);
                            side_pill.append(&seen);
                            has_chip = true;
                        } else if is_next {
                            let next = Label::new(Some("⚔"));
                            next.add_css_class("portrait-seen-chip");
                            next.set_halign(Align::End);
                            side_pill.append(&next);
                            has_chip = true;
                        }
                    }
                    if show_tier_tribe {
                        let txt = match p.main_tribe {
                            Some((ref tr, cnt)) => {
                                format!("★{} {}×{cnt}", p.tech_level, race_short(tr))
                            }
                            None => format!("★{}", p.tech_level),
                        };
                        let tt = Label::new(Some(&txt));
                        tt.add_css_class("portrait-tribe-chip");
                        tt.set_halign(Align::End);
                        side_pill.append(&tt);
                        has_chip = true;
                    }
                    if !has_chip && hv {
                        let hint = Label::new(Some("▸"));
                        hint.add_css_class("portrait-tribe-chip");
                        side_pill.append(&hint);
                    }
                    slot.add_overlay(&side_pill);
                }
                hud.portrait_col.append(&slot);
            }
        }

        // --- ZONE 3B: Y-aligned Hover Popup ---
        let selected_entry = active_key.as_deref().and_then(|k| {
            hud_snap
                .lobby
                .iter()
                .enumerate()
                .find(|(_, p)| player_key(p) == k)
        });
        if let Some((row_idx, p)) = selected_entry {
            let popup_sig = format!(
                "{}|{}|{}|{}|{:?}|{:?}|{}",
                player_key(p),
                row_idx,
                is_pinned_active,
                p.total_hp(),
                p.last_seen_turn,
                p.head_to_head,
                p.last_seen_board
                    .iter()
                    .map(|m| format!("{}:{}:{}:{}:{}", m.card_id, m.atk, m.health, m.is_golden, m.badges()))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if popup_sig != state.borrow().last_popup_sig {
                state.borrow_mut().last_popup_sig = popup_sig;
                let slot_h = col_h as f64 / 8.0;
                let target_y = col_y + (row_idx as f64 * slot_h).round() as i32;
                let max_y = (oh.round() as i32 - 220).max(12);
                hud.hover_popup.set_margin_top(target_y.clamp(12, max_y));
                hud.hover_popup.set_margin_start(popup_x);

                clear_children(&hud.hover_popup);
                let on_close: Option<Box<dyn Fn()>> = if is_pinned_active {
                    let st_c = Rc::clone(&state);
                    Some(Box::new(move || {
                        let mut s = st_c.borrow_mut();
                        s.pinned_player_key = None;
                        s.last_lobby_sig.clear();
                        s.last_popup_sig.clear();
                    }))
                } else {
                    None
                };
                let mut st = state.borrow_mut();
                render_hover_board_popup(&hud.hover_popup, p, is_pinned_active, on_close, &mut st.art);
            }
            if !hud.hover_popup.is_visible() {
                hud.hover_popup.set_visible(true);
            }
        } else if hud.hover_popup.is_visible() {
            hud.hover_popup.set_visible(false);
        }

        // --- ZONE 4: Contextual Single Right-Edge Drawer (Pool or Comps) ---
        let show_ov_drawer = show_browser_btn && browser_expanded;
        let show_ov_browser = show_ov_drawer && drawer_mode == DrawerMode::Pool;
        let show_ov_comps = show_ov_drawer && drawer_mode == DrawerMode::Comps;
        if hud.browser_card.is_visible() != show_ov_drawer {
            hud.browser_card.set_visible(show_ov_drawer);
        }
        if hud.ov_pool_content.is_visible() != show_ov_browser {
            hud.ov_pool_content.set_visible(show_ov_browser);
        }
        if hud.ov_comps_content.is_visible() != show_ov_comps {
            hud.ov_comps_content.set_visible(show_ov_comps);
        }
        if show_ov_browser {
            hud.browser_hdr_lbl.set_text("MINION POOL");
            hud.browser_hint_lbl.set_text("click to pin");
        } else if show_ov_comps {
            hud.browser_hdr_lbl.set_text("META COMPS");
            let pct = state.borrow().config.hero_stats_mmr_percentile;
            hud.browser_hint_lbl.set_text(&format!("Top {pct}%"));
        }
        let show_opp_drawer = !show_ov_drawer
            && show_opp
            && (is_preview || !hud_snap.current_opponent_board.is_empty());
        if hud.opp_card.is_visible() != show_opp_drawer {
            hud.opp_card.set_visible(show_opp_drawer);
        }

        // Interactive overlay tribe filter chips (when pool drawer is open)
        if show_ov_browser {
            let cur_tribe = state.borrow().browser_tribe.clone();
            let tribes_sig = format!("{}|{:?}", hud_snap.available_tribes.join(","), cur_tribe);
            if tribes_sig != state.borrow().last_ov_tribes_sig {
                state.borrow_mut().last_ov_tribes_sig = tribes_sig;
                clear_children(&hud.ov_tribes_box);
                let all_btn = Button::with_label("All");
                all_btn.add_css_class("filter-chip");
                all_btn.set_focus_on_click(false);
                all_btn.set_can_focus(false);
                if cur_tribe.is_none() {
                    all_btn.add_css_class("filter-chip-active");
                }
                {
                    let st = Rc::clone(&state);
                    let dd = panel.tribe_dd.clone();
                    all_btn.connect_clicked(move |_| {
                        {
                            let mut s = st.borrow_mut();
                            s.browser_tribe = None;
                            s.last_ov_browser_sig.clear();
                            s.last_ov_tribes_sig.clear();
                            s.last_panel_pool_sig.clear();
                        }
                        if dd.selected() != 0 {
                            dd.set_selected(0);
                        }
                    });
                }
                hud.ov_tribes_box.append(&all_btn);
                for tr in &hud_snap.available_tribes {
                    let b = Button::with_label(race_short(tr));
                    b.add_css_class("filter-chip");
                    b.set_focus_on_click(false);
                    b.set_can_focus(false);
                    b.set_tooltip_text(Some(tr));
                    if cur_tribe.as_deref() == Some(tr.as_str()) {
                        b.add_css_class("filter-chip-active");
                    }
                    let st = Rc::clone(&state);
                    let dd = panel.tribe_dd.clone();
                    let tr_owned = tr.clone();
                    b.connect_clicked(move |_| {
                        {
                            let mut s = st.borrow_mut();
                            s.browser_tribe = Some(tr_owned.clone());
                            s.last_ov_browser_sig.clear();
                            s.last_ov_tribes_sig.clear();
                            s.last_panel_pool_sig.clear();
                        }
                        if let Some(pos) = TRIBE_FILTER_NAMES.iter().position(|&n| n == tr_owned) {
                            if dd.selected() != pos as u32 {
                                dd.set_selected(pos as u32);
                            }
                        }
                    });
                    hud.ov_tribes_box.append(&b);
                }
            }
        }

        // Split pool signatures so hidden grids never rebuild!
        let common_pool_key = {
            let s = state.borrow();
            format!(
                "{}|{:?}|{:?}|{:?}|{}|{}|{}",
                s.browser_search,
                s.browser_tier,
                s.browser_tribe,
                s.browser_effect,
                include_t7,
                s.config.pinned_minions.join(","),
                hud_snap.available_tribes.join(",")
            )
        };
        let need_ov_pool = show_ov_browser && common_pool_key != state.borrow().last_ov_browser_sig;
        let panel_vis = panel.win.is_visible();
        let active_tab = panel.stack.visible_child_name().unwrap_or_default();
        let need_panel_pool =
            panel_vis && active_tab == "pool" && common_pool_key != state.borrow().last_panel_pool_sig;

        if need_ov_pool || need_panel_pool {
            let active_set: HashSet<String> = hud_snap.available_tribes.iter().cloned().collect();
            let (tier_f, tribe_f, eff_f, search, pinned_set) = {
                let s = state.borrow();
                (
                    s.browser_tier,
                    s.browser_tribe.clone(),
                    s.browser_effect.clone(),
                    s.browser_search.clone(),
                    s.config.pinned_minions.iter().cloned().collect::<HashSet<_>>(),
                )
            };
            let mut cards: Vec<CardInfo> = state
                .borrow()
                .db
                .battlegrounds_pool(
                    include_t7,
                    &active_set,
                    tier_f,
                    tribe_f.as_deref(),
                    eff_f.as_deref(),
                    &search,
                )
                .into_iter()
                .cloned()
                .collect();
            cards.sort_by_key(|c| (!pinned_set.contains(&c.id), c.tech_level));

            if need_ov_pool {
                state.borrow_mut().last_ov_browser_sig = common_pool_key.clone();
                hud.ov_browser_grid.remove_all();
                let mut s = state.borrow_mut();
                for c in cards.iter().take(42) {
                    let art_p = s.art.get_or_fetch_with_priority(
                        ArtKind::Portrait,
                        &c.id,
                        ArtPriority::Bulk,
                    );
                    let st_pin = Rc::clone(&state);
                    let cnt_lbl = panel.pool_count_lbl.clone();
                    let total_cards = cards.len();
                    let w = make_pool_card(
                        c,
                        art_p.as_deref(),
                        pinned_set.contains(&c.id),
                        120,
                        156,
                        move |cid| {
                            let (now_pinned, pin_count) = {
                                let mut s = st_pin.borrow_mut();
                                s.config.toggle_pin_minion(cid);
                                s.last_panel_pool_sig.clear();
                                (
                                    s.config.pinned_minions.iter().any(|x| x == cid),
                                    s.config.pinned_minions.len(),
                                )
                            };
                            cnt_lbl.set_text(&format!(
                                "{total_cards} minions  ·  {pin_count} pinned  ·  click any card to pin/unpin"
                            ));
                            schedule_config_save(&st_pin);
                            now_pinned
                        },
                    );
                    hud.ov_browser_grid.insert(&w, -1);
                }
            }

            if need_panel_pool {
                state.borrow_mut().last_panel_pool_sig = common_pool_key;
                panel.pool_count_lbl.set_text(&format!(
                    "{} minions  ·  {} pinned  ·  click any card to pin/unpin",
                    cards.len(),
                    pinned_set.len()
                ));
                panel.pool_grid.remove_all();
                let mut s = state.borrow_mut();
                for c in cards.iter().take(120) {
                    let art_p = s.art.get_or_fetch_with_priority(
                        ArtKind::Portrait,
                        &c.id,
                        ArtPriority::Bulk,
                    );
                    let st_pin = Rc::clone(&state);
                    let cnt_lbl = panel.pool_count_lbl.clone();
                    let total_cards = cards.len();
                    let w = make_pool_card(
                        c,
                        art_p.as_deref(),
                        pinned_set.contains(&c.id),
                        120,
                        164,
                        move |cid| {
                            let (now_pinned, pin_count) = {
                                let mut s = st_pin.borrow_mut();
                                s.config.toggle_pin_minion(cid);
                                s.last_ov_browser_sig.clear();
                                (
                                    s.config.pinned_minions.iter().any(|x| x == cid),
                                    s.config.pinned_minions.len(),
                                )
                            };
                            cnt_lbl.set_text(&format!(
                                "{total_cards} minions  ·  {pin_count} pinned  ·  click any card to pin/unpin"
                            ));
                            schedule_config_save(&st_pin);
                            now_pinned
                        },
                    );
                    panel.pool_grid.insert(&w, -1);
                }
            }
        }

        // --- Overlay Comps Drawer View ---
        if show_ov_comps {
            let ov_comps_sig = {
                let s = state.borrow();
                format!(
                    "{}|{}|{}|{}|{:?}|{}",
                    s.config.hero_stats_mmr_percentile,
                    s.comp_stats.len(),
                    s.comp_stats.last_updated,
                    s.comp_lobby_only,
                    s.ov_selected_comp_id,
                    hud_snap.available_tribes.join(",")
                )
            };
            if ov_comps_sig != state.borrow().last_ov_comps_sig {
                state.borrow_mut().last_ov_comps_sig = ov_comps_sig;
                let active_set: HashSet<String> =
                    hud_snap.available_tribes.iter().cloned().collect();
                let (pct, lobby_only, sel_id) = {
                    let s = state.borrow();
                    (
                        s.config.hero_stats_mmr_percentile,
                        s.comp_lobby_only,
                        s.ov_selected_comp_id.clone(),
                    )
                };
                if lobby_only {
                    hud.ov_comps_pool_btn.add_css_class("filter-chip-active");
                    hud.ov_comps_all_btn.remove_css_class("filter-chip-active");
                } else {
                    hud.ov_comps_pool_btn.remove_css_class("filter-chip-active");
                    hud.ov_comps_all_btn.add_css_class("filter-chip-active");
                }
                let mut s = state.borrow_mut();
                let SharedAppState {
                    comp_stats,
                    db,
                    art,
                    ..
                } = &mut *s;
                let ranked = comp_stats.ranked_for_mmr(pct);
                let visible: Vec<_> = ranked
                    .into_iter()
                    .filter(|v| !lobby_only || v.entry.is_playable_in_lobby(&active_set))
                    .collect();

                if let Some(ref sid) = sel_id {
                    if let Some(view) = visible.iter().find(|v| &v.entry.comp_id == sid) {
                        hud.ov_comps_list_box.set_visible(false);
                        hud.ov_comps_detail_box.set_visible(true);
                        hud.ov_comps_back_btn.set_visible(true);
                        hud.ov_comps_hdr_lbl.set_text("");
                        clear_children(&hud.ov_comps_detail_box);
                        render_comp_detail_pane(
                            &hud.ov_comps_detail_box,
                            view,
                            db,
                            art,
                            120,
                            156,
                            2,
                        );
                    } else {
                        s.ov_selected_comp_id = None;
                        s.last_ov_comps_sig.clear();
                    }
                } else {
                    hud.ov_comps_back_btn.set_visible(false);
                    hud.ov_comps_detail_box.set_visible(false);
                    hud.ov_comps_list_box.set_visible(true);
                    let hdr = if comp_stats.len() == 0 {
                        "Loading…".to_string()
                    } else if !lobby_only {
                        format!("All {} comps", visible.len())
                    } else if active_set.is_empty() {
                        format!("{} (no lobby)", visible.len())
                    } else {
                        format!("{} in pool", visible.len())
                    };
                    hud.ov_comps_hdr_lbl.set_text(&hdr);
                    clear_children(&hud.ov_comps_list_box);
                    for view in &visible {
                        let cid = view.entry.comp_id.clone();
                        let in_pool = view.entry.is_playable_in_lobby(&active_set);
                        let st_c = Rc::clone(&state);
                        let row = make_overlay_comp_row(
                            view,
                            false,
                            in_pool,
                            move || {
                                let mut s = st_c.borrow_mut();
                                s.ov_selected_comp_id = Some(cid.clone());
                                s.last_ov_comps_sig.clear();
                            },
                            art,
                        );
                        hud.ov_comps_list_box.append(&row);
                    }
                }
            }
        }

        // --- Opponent Last-Seen Board ---
        if show_opp_drawer {
            let opp_sig = format!(
                "{}|{:?}|{}",
                hud_snap.next_opponent_name,
                hud_snap.last_opponent_seen_turn,
                hud_snap
                    .current_opponent_board
                    .iter()
                    .map(|m| format!("{}:{}:{}:{}", m.card_id, m.atk, m.health, m.badges()))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if opp_sig != state.borrow().last_opp_sig {
                state.borrow_mut().last_opp_sig = opp_sig;
                let opp_title = if !hud_snap.next_opponent_name.is_empty() {
                    match hud_snap.last_opponent_seen_turn {
                        Some(t) => {
                            format!("OPP: {} (T{t})", truncate(&hud_snap.next_opponent_name, 16))
                        }
                        None => format!("OPP: {}", truncate(&hud_snap.next_opponent_name, 16)),
                    }
                } else {
                    "OPPONENT BOARD".to_string()
                };
                hud.opp_hdr_lbl.set_text(&opp_title);
                clear_children(&hud.opp_board_box);
                let mut st = state.borrow_mut();
                for m in &hud_snap.current_opponent_board {
                    let tile = st.art.get_or_fetch_with_priority(
                        ArtKind::Tile,
                        &m.card_id,
                        ArtPriority::High,
                    );
                    hud.opp_board_box
                        .append(&make_tile_minion_row(m, tile.as_deref()));
                }
            }
        }

        // --- Session Recap (between games by default) ---
        let show_recap = (!in_match && recap_menu) || (in_match && recap_game);
        if hud.session_card.is_visible() != show_recap {
            hud.session_card.set_visible(show_recap);
        }
        if show_recap {
            let recap_sig = {
                let s = state.borrow();
                format!(
                    "{}|{}|{}|{}|{}|{}",
                    s.history.matches.len(),
                    hud_snap.available_tribes.join(","),
                    hud_snap.banned_tribes.join(","),
                    s.config.show_session_recap_latest_games,
                    s.config.show_session_recap_tribes_available,
                    s.config.show_session_recap_tribes_banned,
                )
            };
            if recap_sig != state.borrow().last_recap_sig {
                state.borrow_mut().last_recap_sig = recap_sig;
                let s = state.borrow();
                let sum = s.history.summary();
                hud.session_stats_lbl.set_text(&format!(
                    "{} games · Avg {:.2} · Top4 {:.0}% · 1st {:.0}%",
                    sum.total, sum.avg_placement, sum.top4_pct, sum.win_pct
                ));
                clear_children(&hud.session_tribes_in_box);
                if s.config.show_session_recap_tribes_available {
                    for tr in hud_snap.available_tribes.iter().take(5) {
                        let p = Label::new(Some(race_short(tr)));
                        p.add_css_class("tribe-pill-in");
                        hud.session_tribes_in_box.append(&p);
                    }
                }
                clear_children(&hud.session_tribes_out_box);
                if s.config.show_session_recap_tribes_banned {
                    for tr in hud_snap.banned_tribes.iter().take(6) {
                        let p = Label::new(Some(race_short(tr)));
                        p.add_css_class("tribe-pill-out");
                        hud.session_tribes_out_box.append(&p);
                    }
                }
                clear_children(&hud.session_games_box);
                if s.config.show_session_recap_latest_games {
                    for (rev_i, m) in s.history.matches.iter().rev().take(8).enumerate() {
                        let actual_idx = s.history.matches.len() - 1 - rev_i;
                        let place = if m.placement > 0 {
                            format!("#{}", m.placement)
                        } else {
                            "—".into()
                        };
                        let r = Label::new(Some(&format!(
                            "{place}  {}  (T{})",
                            truncate(&m.hero_name, 16),
                            m.turns
                        )));
                        r.add_css_class("recap-game-row");
                        r.set_xalign(0.0);
                        let st_c = Rc::clone(&state);
                        let p_c = Rc::clone(&panel);
                        let click = GestureClick::new();
                        click.connect_released(move |_, _, _, _| {
                            {
                                let mut s = st_c.borrow_mut();
                                s.hovered_match_idx = Some(actual_idx);
                                s.last_hist_sig.clear();
                            }
                            p_c.stack.set_visible_child_name("history");
                            present_control_panel(&p_c.win);
                        });
                        r.add_controller(click);
                        hud.session_games_box.append(&r);
                    }
                }
            }
        }

        // --- Bottom-Left Warband Power Pill ---
        let show_fr_pill = show_friendly && in_match && !hud_snap.current_friendly_board.is_empty();
        if hud.friendly_pill.is_visible() != show_fr_pill {
            hud.friendly_pill.set_visible(show_fr_pill);
        }
        if show_fr_pill {
            let fr_sig = hud_snap
                .current_friendly_board
                .iter()
                .map(|m| format!("{}:{}", m.atk, m.health))
                .collect::<Vec<_>>()
                .join(",");
            if fr_sig != state.borrow().last_friendly_sig {
                state.borrow_mut().last_friendly_sig = fr_sig;
                let total_atk: i32 = hud_snap.current_friendly_board.iter().map(|m| m.atk).sum();
                let total_hp: i32 = hud_snap.current_friendly_board.iter().map(|m| m.health).sum();
                hud.friendly_pill.set_text(&format!(
                    "Board {}/7  ·  Σ {total_atk}/{total_hp}",
                    hud_snap.current_friendly_board.len()
                ));
            }
        }

        // --- ZONE 5: Hero Select (Mulligan) Tier & Pick-Rate Strip ---
        let (show_hs_cfg, preview_hs, hero_sel_y) = {
            let s = state.borrow();
            (
                s.config.show_hero_select_overlay,
                s.preview_hero_select,
                s.config.hero_select_y,
            )
        };
        let hs_choices: Vec<HeroChoice> = if preview_hs {
            preview_hero_choices()
        } else if hud_snap.phase == BgPhase::Mulligan {
            hud_snap.hero_choices.clone()
        } else {
            Vec::new()
        };
        let show_hero_select = (preview_hs || show_hs_cfg) && !hs_choices.is_empty();
        if hud.hero_select_box.is_visible() != show_hero_select {
            hud.hero_select_box.set_visible(show_hero_select);
        }
        if hud.hero_select_hdr_lbl.is_visible() != show_hero_select {
            hud.hero_select_hdr_lbl.set_visible(show_hero_select);
        }
        if show_hero_select {
            let hs_sig = {
                let s = state.borrow();
                format!(
                    "{}|{}|{:.3}|{}|{}|{}",
                    preview_hs,
                    hud_snap.is_duos,
                    hero_sel_y,
                    s.hero_stats.mmr_percentile,
                    s.hero_stats.len(),
                    hs_choices
                        .iter()
                        .map(|c| format!("{}:{}", c.card_id, c.armor))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            };
            if hs_sig != state.borrow().last_hero_select_sig {
                state.borrow_mut().last_hero_select_sig = hs_sig;
                let top_y = if oh > 200.0 {
                    (oh * hero_sel_y).round() as i32
                } else {
                    197
                };
                hud.hero_select_box.set_margin_top(top_y);
                if ow > 200.0 {
                    // Scale gap to match Hearthstone's ~19.5% center-to-center hero spacing
                    let slot_gap = ((ow * 0.195) - 212.0).round().clamp(24.0, 140.0) as i32;
                    hud.hero_select_cards_row.set_spacing(slot_gap);
                }

                let (mmr_lbl, has_stats, best_idx) = {
                    let s = state.borrow();
                    let best = hs_choices
                        .iter()
                        .enumerate()
                        .filter_map(|(i, c)| {
                            s.hero_stats.lookup(&c.card_id).map(|st| (i, st.avg_placement))
                        })
                        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                        .map(|(i, _)| i);
                    (s.hero_stats.mmr_label(), s.hero_stats.len() > 0, best)
                };
                let mode_note = if hud_snap.is_duos { " · Solo stats" } else { "" };
                let hdr = if preview_hs {
                    format!("HERO SELECT (PREVIEW) · {mmr_lbl}{mode_note}")
                } else if has_stats {
                    format!("HERO SELECT · {mmr_lbl}{mode_note}")
                } else {
                    "HERO SELECT · loading meta stats…".to_string()
                };
                hud.hero_select_hdr_lbl.set_text(&hdr);

                clear_children(&hud.hero_select_cards_row);
                let mut s = state.borrow_mut();
                for (i, choice) in hs_choices.iter().enumerate() {
                    let stat = s.hero_stats.lookup(&choice.card_id).cloned();
                    let art_p = s.art.get_or_fetch_with_priority(
                        ArtKind::Portrait,
                        &choice.card_id,
                        ArtPriority::High,
                    );
                    let card = make_hero_select_card(
                        choice,
                        stat.as_ref(),
                        best_idx == Some(i),
                        art_p.as_deref(),
                    );
                    hud.hero_select_cards_row.append(&card);
                }
            }
        }

        // --- ZONE 6: Spell Power, Extra Gold, Blood Gem & Free Refresh Tracker (next to Hero Power) ---
        let (show_buff_cfg, active_buff_kind, is_buff_pinned) = {
            let s = state.borrow();
            let (kind, pinned) = if let Some(hk) = s.hovered_buff_kind {
                (Some(hk), s.pinned_buff_kind == Some(hk))
            } else if let Some(pk) = s.pinned_buff_kind {
                (Some(pk), true)
            } else {
                (None, false)
            };
            (s.config.show_buff_tracker, kind, pinned)
        };
        let show_buff_bar = show_buff_cfg && in_match && !show_hero_select;
        if hud.buff_bar.is_visible() != show_buff_bar {
            hud.buff_bar.set_visible(show_buff_bar);
        }
        if show_buff_bar && ow > 200.0 && oh > 200.0 {
            let bx = (ow * 0.676).round() as i32;
            let by = (oh * 0.680).round() as i32;
            if hud.buff_bar.margin_start() != bx {
                hud.buff_bar.set_margin_start(bx);
            }
            if hud.buff_bar.margin_top() != by {
                hud.buff_bar.set_margin_top(by);
            }
            let pop_bottom = (oh - by as f64 + 16.0).round().max(16.0) as i32;
            if hud.buff_popup.margin_bottom() != pop_bottom {
                hud.buff_popup.set_margin_bottom(pop_bottom);
            }
        }
        let has_quilboar = hud_snap.available_tribes.iter().any(|t| t == "Quilboar");
        let show_gem_pill = has_quilboar
            || hud_snap.buffs.blood_gem_atk > 0
            || hud_snap.buffs.blood_gem_hp > 0;
        let has_undead = hud_snap
            .available_tribes
            .iter()
            .any(|t| t.eq_ignore_ascii_case("Undead"));
        let show_undead_pill = has_undead;
        let show_refresh_pill = hud_snap.buffs.free_refreshes > 0;

        if show_buff_bar {
            let b = &hud_snap.buffs;
            let bar_sig = format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}",
                b.spell_buff_atk,
                b.spell_buff_hp,
                b.spells_played,
                b.extra_gold_next_turn,
                b.max_gold_bonus,
                b.current_max_gold,
                b.free_refreshes,
                b.blood_gem_atk,
                b.blood_gem_hp,
                b.undead_atk_buff,
                show_gem_pill,
                show_undead_pill,
                show_refresh_pill,
                active_buff_kind
            );
            if bar_sig != state.borrow().last_buff_bar_sig {
                state.borrow_mut().last_buff_bar_sig = bar_sig;

                hud.spell_pill
                    .set_text(&format!("✦ +{}/+{}", b.spell_buff_atk, b.spell_buff_hp));
                if b.spell_buff_atk > 0 || b.spell_buff_hp > 0 {
                    hud.spell_pill.add_css_class("buff-pill-spell");
                } else {
                    hud.spell_pill.remove_css_class("buff-pill-spell");
                }
                if active_buff_kind == Some(BuffKind::SpellPower) {
                    hud.spell_pill.add_css_class("buff-pill-active");
                } else {
                    hud.spell_pill.remove_css_class("buff-pill-active");
                }

                let gold_txt = match (b.max_gold_bonus, b.extra_gold_next_turn) {
                    (m, n) if m > 0 && n > 0 => format!("● +{m}+{n}g"),
                    (m, _) if m > 0 => format!("● +{m}g"),
                    (_, n) if n > 0 => format!("● +{n}g"),
                    _ => "● +0g".to_string(),
                };
                hud.gold_pill.set_text(&gold_txt);
                if b.max_gold_bonus > 0 || b.extra_gold_next_turn > 0 {
                    hud.gold_pill.add_css_class("buff-pill-gold");
                } else {
                    hud.gold_pill.remove_css_class("buff-pill-gold");
                }
                if active_buff_kind == Some(BuffKind::ExtraGold) {
                    hud.gold_pill.add_css_class("buff-pill-active");
                } else {
                    hud.gold_pill.remove_css_class("buff-pill-active");
                }

                hud.gem_pill.set_visible(show_gem_pill);
                hud.gem_pill
                    .set_text(&format!("◆ +{}/+{}", 1 + b.blood_gem_atk, 1 + b.blood_gem_hp));
                if b.blood_gem_atk > 0 || b.blood_gem_hp > 0 {
                    hud.gem_pill.add_css_class("buff-pill-gem");
                } else {
                    hud.gem_pill.remove_css_class("buff-pill-gem");
                }
                if active_buff_kind == Some(BuffKind::BloodGem) {
                    hud.gem_pill.add_css_class("buff-pill-active");
                } else {
                    hud.gem_pill.remove_css_class("buff-pill-active");
                }

                hud.undead_pill.set_visible(show_undead_pill);
                hud.undead_pill
                    .set_text(&format!("☠ +{}", b.undead_atk_buff));
                if b.undead_atk_buff > 0 {
                    hud.undead_pill.add_css_class("buff-pill-undead");
                } else {
                    hud.undead_pill.remove_css_class("buff-pill-undead");
                }
                if active_buff_kind == Some(BuffKind::UndeadAttack) {
                    hud.undead_pill.add_css_class("buff-pill-active");
                } else {
                    hud.undead_pill.remove_css_class("buff-pill-active");
                }

                hud.refresh_pill.set_visible(show_refresh_pill);
                hud.refresh_pill.set_text(&format!("↻ {}", b.free_refreshes));
            }
        }

        if show_buff_bar {
            if let Some(kind) = active_buff_kind {
                let b = &hud_snap.buffs;
                let popup_sig = format!(
                    "{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                    kind,
                    is_buff_pinned,
                    b.spell_buff_atk,
                    b.spell_buff_hp,
                    b.spells_played,
                    b.extra_gold_next_turn,
                    b.max_gold_bonus,
                    b.current_max_gold,
                    b.blood_gem_atk,
                    b.blood_gem_hp,
                    b.undead_atk_buff,
                    include_t7,
                    hud_snap.is_duos,
                    hud_snap.available_tribes.join(",")
                );
                if popup_sig != state.borrow().last_buff_popup_sig {
                    state.borrow_mut().last_buff_popup_sig = popup_sig;
                    let active_set: HashSet<String> =
                        hud_snap.available_tribes.iter().cloned().collect();
                    let minions: Vec<CardInfo> = state
                        .borrow()
                        .db
                        .buff_source_minions(kind, include_t7, &active_set, hud_snap.is_duos)
                        .into_iter()
                        .cloned()
                        .collect();
                    clear_children(&hud.buff_popup);
                    let on_close: Option<Box<dyn Fn()>> = if is_buff_pinned {
                        let st_c = Rc::clone(&state);
                        Some(Box::new(move || {
                            let mut s = st_c.borrow_mut();
                            s.pinned_buff_kind = None;
                            s.last_buff_bar_sig.clear();
                            s.last_buff_popup_sig.clear();
                        }))
                    } else {
                        None
                    };
                    let mut st = state.borrow_mut();
                    render_buff_sources_popup(
                        &hud.buff_popup,
                        kind,
                        b,
                        &minions,
                        is_buff_pinned,
                        on_close,
                        &mut st.art,
                    );
                }
                if !hud.buff_popup.is_visible() {
                    hud.buff_popup.set_visible(true);
                }
            } else if hud.buff_popup.is_visible() {
                hud.buff_popup.set_visible(false);
            }
        } else if hud.buff_popup.is_visible() {
            hud.buff_popup.set_visible(false);
        }

        // --- Cached Wayland Input Region ---
        if should_show_overlay {
            hud.update_input_region(
                ct,
                &[
                    (&hud.portrait_col, hv && !show_hero_select),
                    (&hud.hover_popup, is_pinned_active && hud.hover_popup.is_visible()),
                    (&hud.buff_bar, show_buff_bar),
                    (&hud.buff_popup, show_buff_bar && hud.buff_popup.is_visible()),
                    (&hud.top_right_bar, true),
                    (&hud.browser_card, show_ov_drawer),
                    (&hud.session_card, show_recap && !show_hero_select),
                ],
            );
        }

        // --- Control Panel Heroes Tier List Tab ---
        if panel_vis && active_tab == "heroes" {
            let heroes_tab_sig = {
                let s = state.borrow();
                format!(
                    "{}|{}|{}|{}|{}",
                    s.hero_stats.mmr_percentile,
                    s.hero_stats.len(),
                    s.hero_stats.last_updated,
                    s.hero_search,
                    s.hero_sort_idx
                )
            };
            if heroes_tab_sig != state.borrow().last_heroes_tab_sig {
                state.borrow_mut().last_heroes_tab_sig = heroes_tab_sig;
                let (summary_text, rows): (String, Vec<(String, String, HeroStat)>) = {
                    let s = state.borrow();
                    let q = s.hero_search.trim().to_ascii_lowercase();
                    let mut list: Vec<(String, String, HeroStat)> = s
                        .hero_stats
                        .by_card_id
                        .values()
                        .map(|st| {
                            let name = s.db.name_of(&st.card_id).to_string();
                            (st.card_id.clone(), name, st.clone())
                        })
                        .filter(|(cid, name, _)| {
                            q.is_empty()
                                || name.to_ascii_lowercase().contains(&q)
                                || cid.to_ascii_lowercase().contains(&q)
                        })
                        .collect();
                    match s.hero_sort_idx {
                        1 => list.sort_by(|a, b| {
                            b.2.pick_rate_pct
                                .partial_cmp(&a.2.pick_rate_pct)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        }),
                        2 => list.sort_by(|a, b| {
                            b.2.top4_pct
                                .partial_cmp(&a.2.top4_pct)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        }),
                        3 => list.sort_by(|a, b| {
                            b.2.win_pct
                                .partial_cmp(&a.2.win_pct)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        }),
                        _ => list.sort_by(|a, b| {
                            a.2.avg_placement
                                .partial_cmp(&b.2.avg_placement)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        }),
                    }
                    let summary = if s.hero_stats.len() > 0 {
                        format!(
                            "{} of {} heroes  ·  {}  ·  updated {}  ·  source: Firestone/ZeroToHeroes",
                            list.len(),
                            s.hero_stats.len(),
                            s.hero_stats.mmr_label(),
                            s.hero_stats.last_updated.chars().take(10).collect::<String>()
                        )
                    } else {
                        "Loading Battlegrounds hero meta stats…".into()
                    };
                    (summary, list)
                };
                panel.hero_stats_summary_lbl.set_text(&summary_text);
                clear_children(&panel.hero_list_box);
                let mut s = state.borrow_mut();
                for (cid, name, stat) in rows {
                    let art_p = s.art.get_or_fetch_with_priority(
                        ArtKind::Portrait,
                        &cid,
                        ArtPriority::Bulk,
                    );
                    panel
                        .hero_list_box
                        .append(&make_hero_list_row(&cid, &name, &stat, art_p.as_deref()));
                }
            }
        }

        // --- Control Panel Meta Comps Tier List Tab ---
        if panel_vis && active_tab == "comps" {
            let comps_tab_sig = {
                let s = state.borrow();
                format!(
                    "{}|{}|{}|{}|{}|{}|{:?}|{}",
                    s.config.hero_stats_mmr_percentile,
                    s.comp_stats.len(),
                    s.comp_stats.last_updated,
                    s.comp_search,
                    s.comp_lobby_only,
                    s.comp_sort_idx,
                    s.selected_comp_id,
                    hud_snap.available_tribes.join(",")
                )
            };
            if comps_tab_sig != state.borrow().last_comps_tab_sig {
                state.borrow_mut().last_comps_tab_sig = comps_tab_sig;
                let active_set: HashSet<String> =
                    hud_snap.available_tribes.iter().cloned().collect();
                let mut s = state.borrow_mut();
                let SharedAppState {
                    comp_stats,
                    db,
                    art,
                    config,
                    comp_search,
                    comp_lobby_only,
                    comp_sort_idx,
                    selected_comp_id,
                    ..
                } = &mut *s;
                let pct = config.hero_stats_mmr_percentile;
                let q = comp_search.trim().to_ascii_lowercase();
                let mut views: Vec<_> = comp_stats
                    .ranked_for_mmr(pct)
                    .into_iter()
                    .filter(|v| !*comp_lobby_only || v.entry.is_playable_in_lobby(&active_set))
                    .filter(|v| {
                        if q.is_empty() {
                            return true;
                        }
                        if v.entry.display_name.to_ascii_lowercase().contains(&q)
                            || v.entry.comp_id.to_ascii_lowercase().contains(&q)
                            || v.entry
                                .required_tribes
                                .iter()
                                .any(|t| t.to_ascii_lowercase().contains(&q))
                        {
                            return true;
                        }
                        v.entry
                            .strategy
                            .as_ref()
                            .map(|st| {
                                st.cards
                                    .iter()
                                    .any(|c| c.name.to_ascii_lowercase().contains(&q))
                            })
                            .unwrap_or(false)
                    })
                    .collect();

                match *comp_sort_idx {
                    1 => views.sort_by(|a, b| {
                        b.stat
                            .top4_pct
                            .partial_cmp(&a.stat.top4_pct)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    }),
                    2 => views.sort_by(|a, b| {
                        b.stat
                            .win_pct
                            .partial_cmp(&a.stat.win_pct)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    }),
                    3 => views.sort_by(|a, b| b.stat.data_points.cmp(&a.stat.data_points)),
                    _ => {} // already sorted best → worst avg_placement
                }

                // Auto-select top visible comp when nothing valid is selected
                let active_id = selected_comp_id
                    .as_deref()
                    .filter(|id| views.iter().any(|v| v.entry.comp_id == *id))
                    .map(|id| id.to_string())
                    .or_else(|| views.first().map(|v| v.entry.comp_id.clone()));
                *selected_comp_id = active_id.clone();

                let lobby_note = if !*comp_lobby_only {
                    " · all comps"
                } else if active_set.is_empty() {
                    " · no active lobby (showing all)"
                } else {
                    " · current pool"
                };
                let summary = if comp_stats.len() > 0 {
                    format!(
                        "{} of {} comps{lobby_note}  ·  Top {pct}% MMR  ·  updated {}  ·  source: Firestone/ZeroToHeroes",
                        views.len(),
                        comp_stats.len(),
                        comp_stats.last_updated.chars().take(10).collect::<String>()
                    )
                } else {
                    "Loading Battlegrounds meta comps…".into()
                };
                panel.comp_stats_summary_lbl.set_text(&summary);

                clear_children(&panel.comp_list_box);
                for view in &views {
                    let cid = view.entry.comp_id.clone();
                    let is_sel = active_id.as_deref() == Some(cid.as_str());
                    let in_pool = view.entry.is_playable_in_lobby(&active_set);
                    let st_c = Rc::clone(&state);
                    let row = make_comp_list_row(
                        view,
                        is_sel,
                        in_pool,
                        move || {
                            let mut s = st_c.borrow_mut();
                            s.selected_comp_id = Some(cid.clone());
                            s.last_comps_tab_sig.clear();
                        },
                        art,
                    );
                    panel.comp_list_box.append(&row);
                }
                if views.is_empty() && comp_stats.len() > 0 {
                    let lbl = Label::new(Some("No comps match your current filter."));
                    lbl.add_css_class("hud-muted");
                    lbl.set_xalign(0.0);
                    panel.comp_list_box.append(&lbl);
                }

                clear_children(&panel.comp_detail_box);
                if let Some(ref aid) = active_id {
                    if let Some(sel_view) = views.iter().find(|v| &v.entry.comp_id == aid) {
                        render_comp_detail_pane(
                            &panel.comp_detail_box,
                            sel_view,
                            db,
                            art,
                            116,
                            154,
                            4,
                        );
                    }
                }
            }
        }

        // --- Control Panel Live & History Tabs (only when visible & active!) ---
        if panel_vis && active_tab == "live" {
            let live_sig = format!(
                "{:?}|{}|{}|{}|{}|{}|{:?}|{}",
                hud_snap.phase,
                hud_snap.turn,
                hud_snap.scene_mode,
                hud_snap.status_message,
                hud_snap.available_tribes.join(","),
                hud_snap.banned_tribes.join(","),
                active_key,
                hud_snap
                    .lobby
                    .iter()
                    .map(|p| format!(
                        "{}:{}:{}:{}:{}:{}:{:?}:{:?}",
                        p.card_id,
                        p.leaderboard_place,
                        p.tech_level,
                        p.total_hp(),
                        p.is_next_opponent,
                        p.last_seen_turn.unwrap_or(0),
                        p.main_tribe,
                        p.head_to_head
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if live_sig != state.borrow().last_live_sig {
                state.borrow_mut().last_live_sig = live_sig;
                panel.live_status_lbl.set_text(&format!(
                    "{}  ·  Turn {}  ·  {}  ·  {} ({}+{} HP, Tier {})  ·  {} [{}]",
                    display_phase.label(),
                    hud_snap.turn,
                    if hud_snap.is_duos { "Duos" } else { "Solo" },
                    hud_snap.local_hero_name,
                    hud_snap.local_hp,
                    hud_snap.local_armor,
                    hud_snap.local_tech_level,
                    hud_snap.status_message,
                    hud_snap.scene_mode,
                ));
                panel.live_tribes_lbl.set_text(&format!(
                    "In: {}   |   Banned: {}",
                    if hud_snap.available_tribes.is_empty() {
                        "—".into()
                    } else {
                        hud_snap.available_tribes.join(", ")
                    },
                    if hud_snap.banned_tribes.is_empty() {
                        "—".into()
                    } else {
                        hud_snap.banned_tribes.join(", ")
                    }
                ));
                clear_children(&panel.live_lobby_box);
                for p in &hud_snap.lobby {
                    let seen = match p.last_seen_turn {
                        Some(t) => format!("seen T{t} ({})", p.last_seen_board.len()),
                        None => "not seen".into(),
                    };
                    let tr = p
                        .main_tribe
                        .as_ref()
                        .map(|(n, c)| format!(" · {n}×{c}"))
                        .unwrap_or_default();
                    let (w, t, l) = p.head_to_head;
                    let h2h = if w + t + l > 0 {
                        format!(" · {w}-{t}-{l}")
                    } else {
                        String::new()
                    };
                    let next_tag = if p.is_next_opponent && p.is_alive() {
                        " ⚔"
                    } else if !p.is_alive() {
                        " ☠"
                    } else {
                        ""
                    };
                    let btn = Button::with_label(&format!(
                        "#{} {}{next_tag} — ★{} · {} (+{}) HP{tr}{h2h} · {seen}",
                        p.leaderboard_place, p.name, p.tech_level, p.health, p.armor
                    ));
                    let st = Rc::clone(&state);
                    let pk = player_key(p);
                    btn.connect_clicked(move |_| {
                        let mut s = st.borrow_mut();
                        s.pinned_player_key = Some(pk.clone());
                        s.last_popup_sig.clear();
                        s.last_live_sig.clear();
                    });
                    panel.live_lobby_box.append(&btn);
                }
                clear_children(&panel.live_cards_box);
                if let Some((_, p)) = selected_entry {
                    let mut st = state.borrow_mut();
                    render_hover_board_popup(
                        &panel.live_cards_box,
                        p,
                        is_pinned_active,
                        None,
                        &mut st.art,
                    );
                }
            }
        }

        if panel_vis && active_tab == "history" {
            let hist_sig = format!(
                "{}|{:?}",
                state.borrow().history.matches.len(),
                state.borrow().hovered_match_idx
            );
            if hist_sig != state.borrow().last_hist_sig {
                state.borrow_mut().last_hist_sig = hist_sig;
                let (summary, matches_clone, sel_idx) = {
                    let s = state.borrow();
                    (
                        s.history.summary(),
                        s.history.matches.clone(),
                        s.hovered_match_idx,
                    )
                };
                panel.hist_summary_lbl.set_text(&format!(
                    "Matches: {}   |   Avg Place: {:.2}   |   Top 4: {:.1}%   |   1st: {:.1}%",
                    summary.total, summary.avg_placement, summary.top4_pct, summary.win_pct
                ));
                clear_children(&panel.hist_list_box);
                for (rev_i, m) in matches_clone.iter().rev().take(25).enumerate() {
                    let actual_idx = matches_clone.len() - 1 - rev_i;
                    let mode = if m.is_duos { "Duos" } else { "Solo" };
                    let place = if m.placement > 0 {
                        format!("#{}", m.placement)
                    } else {
                        "—".into()
                    };
                    let btn = Button::with_label(&format!(
                        "{place}  {} ({mode}, T{}, {} minions) — {}",
                        m.hero_name,
                        m.turns,
                        m.final_board.len(),
                        m.timestamp_utc.chars().take(10).collect::<String>()
                    ));
                    let st = Rc::clone(&state);
                    btn.connect_clicked(move |_| {
                        let mut s = st.borrow_mut();
                        s.hovered_match_idx = Some(actual_idx);
                        s.last_hist_sig.clear();
                    });
                    panel.hist_list_box.append(&btn);
                }
                if matches_clone.is_empty() {
                    let lbl = Label::new(Some("No completed matches recorded yet."));
                    lbl.add_css_class("hud-muted");
                    lbl.set_xalign(0.0);
                    panel.hist_list_box.append(&lbl);
                }
                clear_children(&panel.hist_board_preview);
                if let Some(idx) = sel_idx {
                    if let Some(m) = matches_clone.get(idx) {
                        let mut st = state.borrow_mut();
                        render_match_final_board(&panel.hist_board_preview, m, &mut st.art);
                    }
                }
            }
        }

        glib::ControlFlow::Continue
    });
}
