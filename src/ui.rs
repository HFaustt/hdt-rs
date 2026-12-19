use crate::art_cache::{ArtCache, ArtKind};
use crate::bobs_buddy::BobsBuddyClient;
use crate::card_defs::{race_short, CardDb, CardInfo};
use crate::config::{
    ensure_hearthstone_log_configs, logs_dir_size_bytes, AppConfig, OverlayTheme,
};
use crate::history::{CompletedMatch, MatchHistory};
use crate::simulator::CombatOdds;
use crate::state::{
    BgPhase, CombatSimJob, GameTracker, LobbyPlayer, LogTailer, MinionSnapshot, UiSnapshot,
};
use gtk4::cairo;
use gtk4::gdk;
use gtk4::gdk_pixbuf::Pixbuf;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, CssProvider,
    DrawingArea, DropDown, Entry, EventControllerMotion, GestureClick, Label, Orientation,
    Overlay, Scale, ScrolledWindow, SpinButton, Stack, StackSwitcher, StringList,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use std::collections::HashSet;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const APP_ID: &str = "dev.faust.hdt-rs";

fn theme_css(theme: OverlayTheme) -> String {
    let (panel_bg, panel_border, accent, text, muted, row_bg) = match theme {
        OverlayTheme::Dark => (
            "rgba(14, 17, 26, 0.88)",
            "rgba(148, 163, 184, 0.28)",
            "#f59e0b",
            "#e6ebf5",
            "#94a3b8",
            "rgba(24, 30, 44, 0.88)",
        ),
        OverlayTheme::Classic => (
            "rgba(32, 23, 16, 0.90)",
            "rgba(217, 169, 89, 0.55)",
            "#fbbf24",
            "#fef3c7",
            "#d6c19e",
            "rgba(52, 37, 24, 0.88)",
        ),
        OverlayTheme::Frost => (
            "rgba(16, 28, 44, 0.84)",
            "rgba(125, 211, 252, 0.45)",
            "#38bdf8",
            "#e0f2fe",
            "#93c5fd",
            "rgba(23, 44, 68, 0.86)",
        ),
        OverlayTheme::Minimal => (
            "rgba(12, 12, 14, 0.72)",
            "rgba(255, 255, 255, 0.14)",
            "#e2e8f0",
            "#f8fafc",
            "#a1a1aa",
            "rgba(28, 28, 32, 0.70)",
        ),
    };

    format!(
        r#"
window.overlay-win {{
    background-color: transparent;
}}
.hud-panel {{
    background-color: {panel_bg};
    border: 1px solid {panel_border};
    border-radius: 10px;
    padding: 7px 10px;
    color: {text};
    font-family: "JetBrains Mono", "Inter", monospace;
}}
.hud-odds-banner {{
    background-color: {panel_bg};
    border: 1px solid {panel_border};
    border-radius: 12px;
    padding: 6px 15px;
    color: {text};
    font-family: "JetBrains Mono", "Inter", monospace;
}}
.hud-odds-compact {{
    padding: 4px 12px;
    border-radius: 9px;
}}
.hud-pill {{
    background-color: {panel_bg};
    border: 1px solid {panel_border};
    border-radius: 9px;
    padding: 5px 10px;
    color: {text};
    font-family: "JetBrains Mono", "Inter", monospace;
}}
.hud-micro {{
    background-color: {panel_bg};
    border: 1px solid {panel_border};
    border-radius: 6px;
    padding: 2px 7px;
    font-size: 10px;
    color: {muted};
    font-family: "JetBrains Mono", "Inter", monospace;
}}
.hud-action-chip {{
    background-color: {panel_bg};
    border: 1px solid {accent};
    border-radius: 7px;
    padding: 3px 8px;
    font-size: 10px;
    font-weight: 700;
    color: {text};
    font-family: "JetBrains Mono", "Inter", monospace;
}}
.hud-action-chip:hover {{
    background-color: rgba(245, 158, 11, 0.25);
}}
.hover-popup {{
    background-color: {panel_bg};
    border: 1px solid {accent};
    border-radius: 12px;
    padding: 8px 10px;
    color: {text};
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.65);
    font-family: "JetBrains Mono", "Inter", monospace;
}}
.hs-card {{
    background: linear-gradient(180deg, #1f2536 0%, #111520 100%);
    border: 2px solid #475569;
    border-radius: 9px;
    padding: 3px;
}}
.hs-card-golden {{
    border: 2px solid #fbbf24;
    background: linear-gradient(180deg, #3b2d0a 0%, #1b1608 100%);
}}
.hs-card-ds {{
    box-shadow: 0 0 8px rgba(56, 189, 248, 0.65);
}}
.hs-card-taunt {{
    border-color: #cbd5e1;
    border-width: 3px;
}}
.hs-card-name {{
    background-color: rgba(15, 23, 42, 0.92);
    border-radius: 4px;
    padding: 1px 3px;
    font-size: 9px;
    font-weight: 700;
    color: #f8fafc;
}}
.hs-stat-atk {{
    background-color: #d97706;
    border: 1.5px solid #fef3c7;
    border-radius: 999px;
    color: #ffffff;
    font-weight: 800;
    font-size: 10.5px;
    padding: 0px 5px;
}}
.hs-stat-hp {{
    background-color: #b91c1c;
    border: 1.5px solid #fecaca;
    border-radius: 999px;
    color: #ffffff;
    font-weight: 800;
    font-size: 10.5px;
    padding: 0px 5px;
}}
.hs-tier-pip {{
    background-color: rgba(245, 158, 11, 0.92);
    border: 1px solid #fef3c7;
    border-radius: 999px;
    color: #1c1917;
    font-weight: 800;
    font-size: 9px;
    padding: 0px 4px;
}}
.hs-kw-pill {{
    background-color: rgba(59, 130, 246, 0.30);
    border: 1px solid rgba(147, 197, 253, 0.40);
    border-radius: 4px;
    color: #dbeafe;
    font-size: 8px;
    font-weight: 700;
    padding: 0px 3px;
}}
.hud-title {{ font-weight: 700; font-size: 12px; color: {text}; }}
.hud-muted {{ font-size: 10px; color: {muted}; }}
.hud-timer {{ font-size: 14px; font-weight: 700; color: {accent}; }}
.hud-timer-alert {{ font-size: 14px; font-weight: 800; color: #f87171; }}
.phase-pill {{
    background-color: rgba(99, 102, 241, 0.28);
    border: 1px solid rgba(129, 140, 248, 0.45);
    border-radius: 5px;
    padding: 1px 6px;
    font-size: 10px;
    font-weight: 700;
    color: #c7d2fe;
}}
.phase-combat {{
    background-color: rgba(239, 68, 68, 0.30);
    border-color: rgba(248, 113, 113, 0.60);
    color: #fecaca;
}}
.phase-recruit {{
    background-color: rgba(16, 185, 129, 0.26);
    border-color: rgba(52, 211, 153, 0.55);
    color: #a7f3d0;
}}
.odds-win {{ color: #34d399; font-weight: 700; font-size: 13px; }}
.odds-tie {{ color: #fbbf24; font-weight: 700; font-size: 13px; }}
.odds-loss {{ color: #f87171; font-weight: 700; font-size: 13px; }}
.odds-meta {{ color: {text}; font-size: 11px; }}
.section-hdr {{
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: {muted};
    margin-bottom: 3px;
}}
.minion-row {{
    background-color: {row_bg};
    border: 1px solid {panel_border};
    border-radius: 6px;
    padding: 0px;
    margin-bottom: 2px;
    font-size: 10.5px;
}}
.minion-row-golden {{
    border-color: rgba(251, 191, 36, 0.70);
}}
.minion-row-pinned {{
    border-color: #fbbf24;
    border-width: 1.5px;
}}
.minion-scrim {{
    background: linear-gradient(90deg, rgba(10, 13, 20, 0.90) 0%, rgba(10, 13, 20, 0.62) 60%, rgba(10, 13, 20, 0.88) 100%);
    border-radius: 5px;
    padding: 2px 6px;
}}
.minion-chip {{
    background-color: {row_bg};
    border: 1px solid {panel_border};
    border-radius: 6px;
    padding: 2px 6px;
    font-size: 10px;
}}
.tier-badge {{
    background-color: rgba(245, 158, 11, 0.28);
    color: #fde68a;
    border-radius: 4px;
    padding: 0px 4px;
    font-size: 9px;
    font-weight: 700;
}}
.tribe-pill-in {{
    background-color: rgba(16, 185, 129, 0.22);
    border: 1px solid rgba(52, 211, 153, 0.45);
    color: #a7f3d0;
    border-radius: 4px;
    padding: 1px 5px;
    font-size: 9.5px;
    font-weight: 700;
}}
.tribe-pill-out {{
    background-color: rgba(239, 68, 68, 0.16);
    border: 1px solid rgba(248, 113, 113, 0.34);
    color: #fca5a5;
    border-radius: 4px;
    padding: 1px 5px;
    font-size: 9.5px;
}}
.kw-badge {{ color: #93c5fd; font-size: 9px; font-weight: 600; }}
.portrait-col {{ background-color: rgba(0, 0, 0, 0.006); }}
.portrait-col-preview {{
    background-color: rgba(245, 158, 11, 0.08);
    border: 1px dashed rgba(251, 191, 36, 0.60);
    border-radius: 10px;
}}
.portrait-slot {{
    background-color: transparent;
    border-radius: 8px;
    border: 1.5px solid transparent;
}}
.portrait-slot-preview {{
    border: 1px dashed rgba(148, 163, 184, 0.42);
}}
.portrait-slot-active {{
    border-color: {accent};
    background-color: rgba(245, 158, 11, 0.12);
}}
.portrait-seen-chip {{
    background-color: rgba(11, 15, 25, 0.88);
    border: 1px solid rgba(56, 189, 248, 0.72);
    border-radius: 4px;
    color: #7dd3fc;
    font-size: 8.5px;
    font-weight: 800;
    padding: 0px 3px;
}}
.portrait-tribe-chip {{
    background-color: rgba(11, 15, 25, 0.86);
    border: 1px solid rgba(251, 191, 36, 0.50);
    border-radius: 4px;
    color: #fde68a;
    font-size: 8px;
    font-weight: 700;
    padding: 0px 3px;
}}
.stat-card {{
    background-color: alpha(currentColor, 0.06);
    border-radius: 8px;
    padding: 8px 12px;
}}
.recap-game-row {{
    padding: 3px 6px;
    border-radius: 5px;
    font-size: 10.5px;
    background-color: {row_bg};
    margin-bottom: 2px;
}}
.recap-game-row:hover {{
    border: 1px solid {accent};
}}
"#
    )
}

struct SharedAppState {
    config: AppConfig,
    db: CardDb,
    tracker: GameTracker,
    tailer: LogTailer,
    history: MatchHistory,
    art: ArtCache,
    last_snapshot: UiSnapshot,
    preview_mode: bool,
    overlay_user_visible: bool,
    browser_expanded: bool,
    browser_tier: Option<u8>,
    browser_tribe: Option<String>,
    browser_search: String,
    // Hover delay handling (matching HDT's OverlayMouseOverTriggerDelay)
    pending_hover_key: Option<String>,
    pending_hover_since: Option<Instant>,
    hovered_player_key: Option<String>,
    pinned_player_key: Option<String>,
    hovered_match_idx: Option<usize>,
    last_lobby_sig: String,
    last_opp_sig: String,
    last_friendly_sig: String,
    last_popup_sig: String,
    last_browser_sig: String,
    last_recap_sig: String,
    art_dirty: bool,
    css_provider: Option<CssProvider>,
}

enum BgResult {
    CardsRefreshed(Result<CardDb, String>),
}

pub fn run_gui(config: AppConfig, db: CardDb, history: MatchHistory) {
    let app = Application::builder().application_id(APP_ID).build();

    let state = Rc::new(RefCell::new(SharedAppState {
        tailer: LogTailer::new(config.hearthstone_logs_dir.clone()),
        tracker: GameTracker::new(config.sim_iterations),
        css_provider: None,
        config,
        db,
        history,
        art: ArtCache::new(),
        last_snapshot: UiSnapshot::default(),
        preview_mode: false,
        overlay_user_visible: true,
        browser_expanded: false,
        browser_tier: None,
        browser_tribe: None,
        browser_search: String::new(),
        pending_hover_key: None,
        pending_hover_since: None,
        hovered_player_key: None,
        pinned_player_key: None,
        hovered_match_idx: None,
        last_lobby_sig: String::new(),
        last_opp_sig: String::new(),
        last_friendly_sig: String::new(),
        last_popup_sig: String::new(),
        last_browser_sig: String::new(),
        last_recap_sig: String::new(),
        art_dirty: false,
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
            apply_theme(&provider, s.config.overlay_theme);
            s.css_provider = Some(provider);
        }
        build_windows(app, Rc::clone(&state));
    });

    app.run();
}

fn apply_theme(provider: &CssProvider, theme: OverlayTheme) {
    provider.load_from_string(&theme_css(theme));
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Union exact Wayland input rectangles for ONLY our interactive widgets.
/// Everything else on Hearthstone remains 100% click-through!
fn update_input_region(win: &ApplicationWindow, click_through: bool, targets: &[(&GtkBox, bool)]) {
    let Some(surface) = win.surface() else {
        return;
    };
    if !click_through {
        let rect = cairo::RectangleInt::new(0, 0, win.width().max(1), win.height().max(1));
        let full = cairo::Region::create_rectangle(&rect);
        surface.set_input_region(Some(&full));
        return;
    }
    let region = cairo::Region::create();
    for (widget, enabled) in targets {
        if *enabled && widget.is_visible() {
            if let Some(bounds) = widget.compute_bounds(win) {
                let rect = cairo::RectangleInt::new(
                    bounds.x().floor() as i32,
                    bounds.y().floor() as i32,
                    bounds.width().ceil().max(1.0) as i32,
                    bounds.height().ceil().max(1.0) as i32,
                );
                let _ = region.union_rectangle(&rect);
            }
        }
    }
    surface.set_input_region(Some(&region));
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

fn player_key(p: &LobbyPlayer) -> String {
    if !p.card_id.is_empty() {
        p.card_id.clone()
    } else {
        p.name.clone()
    }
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
        local_hero_name: "Aranna, Unleashed".into(),
        local_hp: 26,
        local_armor: 5,
        local_tech_level: 5,
        next_opponent_name: "Tavernwave Tavish".into(),
        current_friendly_board: board_b.clone(),
        current_opponent_board: board_a.clone(),
        last_combat_odds: Some(CombatOdds {
            iterations: 2000,
            wins: 1284,
            ties: 360,
            losses: 356,
            lethal_for: 240,
            lethal_against: 62,
            total_damage_delta: 10800,
            max_damage_for: 19,
            max_damage_against: 14,
            approx: false,
            engine: "Bob's Buddy".into(),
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
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "TB_BaconShop_HERO_57_SKIN_C4".into(),
                name: "Nozdormu".into(),
                health: 15,
                armor: 0,
                tech_level: 4,
                leaderboard_place: 4,
                main_tribe: Some(("Dragon".into(), 3)),
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "BG31_HERO_811".into(),
                name: "Kerrigan".into(),
                health: 11,
                armor: 0,
                tech_level: 4,
                leaderboard_place: 5,
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "TB_BaconShop_HERO_55".into(),
                name: "Flurgl".into(),
                health: 8,
                armor: 0,
                tech_level: 5,
                leaderboard_place: 6,
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "BG37_HERO_301".into(),
                name: "Eternus".into(),
                health: 0,
                armor: 0,
                tech_level: 4,
                leaderboard_place: 7,
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "BG22_HERO_004_SKIN_G".into(),
                name: "Varden".into(),
                health: 0,
                armor: 0,
                tech_level: 3,
                leaderboard_place: 8,
                ..Default::default()
            },
        ],
        active_log_session: "preview".into(),
        lines_parsed: 68719,
        status_message: "Preview active — hover portraits on the left!".into(),
    }
}

fn build_windows(app: &Application, state: Rc<RefCell<SharedAppState>>) {
    let (init_opacity, init_log_cfg_status, init_cards_info) = {
        let st = state.borrow();
        let cfg_status = if st.config.auto_manage_log_config {
            match ensure_hearthstone_log_configs(&st.config) {
                Ok(msgs) => msgs.join(" · "),
                Err(e) => format!("Config warning: {e}"),
            }
        } else {
            "Auto log.config management disabled".into()
        };
        let cards_info = format!(
            "{} ({} cards, build {})",
            st.db.source_label,
            st.db.len(),
            if st.db.build.is_empty() {
                "?"
            } else {
                &st.db.build
            }
        );
        (st.config.overlay_opacity, cfg_status, cards_info)
    };

    // --- 1. Full-screen transparent Wayland Layer-Shell Spatial HUD ---
    let overlay_win = ApplicationWindow::builder()
        .application(app)
        .title("hdt-rs Overlay")
        .decorated(false)
        .build();
    overlay_win.add_css_class("overlay-win");
    overlay_win.set_opacity(init_opacity);

    if gtk4_layer_shell::is_supported() {
        overlay_win.init_layer_shell();
        overlay_win.set_namespace(Some("hdt-rs-overlay"));
        overlay_win.set_layer(Layer::Overlay);
        overlay_win.set_keyboard_mode(KeyboardMode::None);
        overlay_win.set_exclusive_zone(-1);
        overlay_win.set_anchor(Edge::Top, true);
        overlay_win.set_anchor(Edge::Bottom, true);
        overlay_win.set_anchor(Edge::Left, true);
        overlay_win.set_anchor(Edge::Right, true);
    }

    let hud_overlay = Overlay::new();
    let transparent_bg = GtkBox::new(Orientation::Vertical, 0);
    transparent_bg.set_hexpand(true);
    transparent_bg.set_vexpand(true);
    hud_overlay.set_child(Some(&transparent_bg));
    overlay_win.set_child(Some(&hud_overlay));

    // ZONE 1: TOP-CENTER — Bob's Buddy Odds Bar (`BgsTopBar`)
    let odds_banner = GtkBox::new(Orientation::Vertical, 3);
    odds_banner.add_css_class("hud-odds-banner");
    odds_banner.set_halign(Align::Center);
    odds_banner.set_valign(Align::Start);
    odds_banner.set_margin_top(10);
    odds_banner.set_size_request(390, -1);

    let odds_top_row = GtkBox::new(Orientation::Horizontal, 12);
    odds_top_row.set_halign(Align::Center);
    let odds_prefix_lbl = Label::new(Some(""));
    odds_prefix_lbl.add_css_class("hud-muted");
    let win_lbl = Label::new(Some("WIN —"));
    win_lbl.add_css_class("odds-win");
    let tie_lbl = Label::new(Some("TIE —"));
    tie_lbl.add_css_class("odds-tie");
    let loss_lbl = Label::new(Some("LOSS —"));
    loss_lbl.add_css_class("odds-loss");
    let odds_meta_lbl = Label::new(Some(""));
    odds_meta_lbl.add_css_class("odds-meta");
    odds_top_row.append(&odds_prefix_lbl);
    odds_top_row.append(&win_lbl);
    odds_top_row.append(&tie_lbl);
    odds_top_row.append(&loss_lbl);
    odds_top_row.append(&odds_meta_lbl);

    let odds_ratios: Rc<RefCell<(f64, f64, f64)>> = Rc::new(RefCell::new((0.0, 0.0, 0.0)));
    let odds_bar = DrawingArea::new();
    odds_bar.set_content_height(6);
    odds_bar.set_hexpand(true);
    {
        let ratios = Rc::clone(&odds_ratios);
        odds_bar.set_draw_func(move |_area, cr, w, h| {
            let wf = w as f64;
            let hf = h as f64;
            let (win, tie, loss) = *ratios.borrow();
            let sum = win + tie + loss;
            cr.set_source_rgba(0.20, 0.25, 0.35, 0.70);
            cr.rectangle(0.0, 0.0, wf, hf);
            let _ = cr.fill();
            if sum > 0.0 {
                let w_win = wf * (win / sum);
                let w_tie = wf * (tie / sum);
                let w_loss = wf - w_win - w_tie;
                if w_win > 0.0 {
                    cr.set_source_rgba(0.20, 0.83, 0.60, 0.95);
                    cr.rectangle(0.0, 0.0, w_win, hf);
                    let _ = cr.fill();
                }
                if w_tie > 0.0 {
                    cr.set_source_rgba(0.98, 0.75, 0.14, 0.95);
                    cr.rectangle(w_win, 0.0, w_tie, hf);
                    let _ = cr.fill();
                }
                if w_loss > 0.0 {
                    cr.set_source_rgba(0.97, 0.44, 0.44, 0.95);
                    cr.rectangle(w_win + w_tie, 0.0, w_loss, hf);
                    let _ = cr.fill();
                }
            }
        });
    }
    odds_banner.append(&odds_top_row);
    odds_banner.append(&odds_bar);
    hud_overlay.add_overlay(&odds_banner);

    // ZONE 2: TOP-RIGHT — Match Status Pill + Turn Timer
    let status_card = GtkBox::new(Orientation::Vertical, 2);
    status_card.add_css_class("hud-pill");
    status_card.set_halign(Align::End);
    status_card.set_valign(Align::Start);
    status_card.set_margin_top(12);
    status_card.set_margin_end(14);

    let status_top_row = GtkBox::new(Orientation::Horizontal, 8);
    let turn_mode_lbl = Label::new(Some("hdt-rs"));
    turn_mode_lbl.add_css_class("hud-title");
    let phase_lbl = Label::new(Some("Menu"));
    phase_lbl.add_css_class("phase-pill");
    status_top_row.append(&turn_mode_lbl);
    status_top_row.append(&phase_lbl);

    let hero_stat_lbl = Label::new(Some("Waiting for match..."));
    hero_stat_lbl.add_css_class("hud-muted");
    hero_stat_lbl.set_halign(Align::End);
    status_card.append(&status_top_row);
    status_card.append(&hero_stat_lbl);
    hud_overlay.add_overlay(&status_card);

    let timer_pill = GtkBox::new(Orientation::Horizontal, 6);
    timer_pill.add_css_class("hud-pill");
    timer_pill.set_halign(Align::End);
    timer_pill.set_valign(Align::Start);
    timer_pill.set_margin_top(68);
    timer_pill.set_margin_end(14);
    let timer_icon_lbl = Label::new(Some("⏱"));
    timer_icon_lbl.add_css_class("hud-muted");
    let timer_lbl = Label::new(Some("0:00"));
    timer_lbl.add_css_class("hud-timer");
    timer_pill.append(&timer_icon_lbl);
    timer_pill.append(&timer_lbl);
    hud_overlay.add_overlay(&timer_pill);

    // ZONE 3: LEFT EDGE — Invisible Hover Hitboxes over Hearthstone's 8 portraits
    let portrait_col = GtkBox::new(Orientation::Vertical, 0);
    portrait_col.add_css_class("portrait-col");
    portrait_col.set_halign(Align::Start);
    portrait_col.set_valign(Align::Start);
    portrait_col.set_margin_start(141);
    portrait_col.set_margin_top(168);
    portrait_col.set_size_request(74, 648);
    hud_overlay.add_overlay(&portrait_col);

    {
        // Single rock-solid motion controller on portrait_col (survives child rebuilds!)
        let st = Rc::clone(&state);
        let pc = portrait_col.clone();
        let motion = EventControllerMotion::new();
        let handle_pos = move |y: f64| {
            let mut s = st.borrow_mut();
            let h = (pc.height() as f64).max(1.0);
            let idx = ((y / h) * 8.0).floor().clamp(0.0, 7.0) as usize;
            let lobby_src = if s.preview_mode {
                preview_snapshot().lobby
            } else {
                s.last_snapshot.lobby.clone()
            };
            if let Some(p) = lobby_src.get(idx) {
                let pk = player_key(p);
                if !s.config.interactive_lobby_hover {
                    return;
                }
                if s.config.overlay_mouseover_trigger_delay_ms == 0 {
                    s.hovered_player_key = Some(pk);
                    s.pending_hover_key = None;
                    s.pending_hover_since = None;
                } else if s.hovered_player_key.as_deref() == Some(pk.as_str()) {
                    // Already showing this hero — do nothing
                } else if s.pending_hover_key.as_deref() != Some(pk.as_str()) {
                    // If already showing another hero, switch instantaneously for crisp UX
                    if s.hovered_player_key.is_some() {
                        s.hovered_player_key = Some(pk);
                        s.pending_hover_key = None;
                        s.pending_hover_since = None;
                    } else {
                        s.pending_hover_key = Some(pk);
                        s.pending_hover_since = Some(Instant::now());
                    }
                }
            }
        };
        let hp_enter = handle_pos.clone();
        motion.connect_enter(move |_, _, y| hp_enter(y));
        motion.connect_motion(move |_, _, y| handle_pos(y));
        let st_leave = Rc::clone(&state);
        motion.connect_leave(move |_| {
            let mut s = st_leave.borrow_mut();
            s.pending_hover_key = None;
            s.pending_hover_since = None;
            s.hovered_player_key = None;
        });
        portrait_col.add_controller(motion);

        // Single click handler to pin/unpin the clicked hero's board popup
        let st_click = Rc::clone(&state);
        let pc_click = portrait_col.clone();
        let click = GestureClick::new();
        click.connect_released(move |_, _, _, y| {
            let mut s = st_click.borrow_mut();
            if !s.config.interactive_lobby_hover {
                return;
            }
            let h = (pc_click.height() as f64).max(1.0);
            let idx = ((y / h) * 8.0).floor().clamp(0.0, 7.0) as usize;
            let lobby_src = if s.preview_mode {
                preview_snapshot().lobby
            } else {
                s.last_snapshot.lobby.clone()
            };
            if let Some(p) = lobby_src.get(idx) {
                let pk = player_key(p);
                if s.pinned_player_key.as_deref() == Some(pk.as_str()) {
                    s.pinned_player_key = None;
                } else {
                    s.pinned_player_key = Some(pk);
                }
                s.last_lobby_sig.clear();
            }
        });
        portrait_col.add_controller(click);
    }

    // ZONE 3B: HOVER POPUP — Visual Last-Seen Board Cards
    let hover_popup = GtkBox::new(Orientation::Vertical, 5);
    hover_popup.add_css_class("hover-popup");
    hover_popup.set_halign(Align::Start);
    hover_popup.set_valign(Align::Center);
    hover_popup.set_margin_start(228);
    hover_popup.set_visible(false);
    hud_overlay.add_overlay(&hover_popup);

    // ZONE 4: RIGHT EDGE — Opponent Board + Collapsible Tavern Minion Pool Browser
    let right_stack_box = GtkBox::new(Orientation::Vertical, 6);
    right_stack_box.set_halign(Align::End);
    right_stack_box.set_valign(Align::Center);
    right_stack_box.set_margin_end(12);

    // Collapsible Pool Browser Toggle Button Chip (interactive!)
    let pool_btn_wrap = GtkBox::new(Orientation::Horizontal, 4);
    pool_btn_wrap.set_halign(Align::End);
    let pool_chip_btn = GtkBox::new(Orientation::Horizontal, 4);
    pool_chip_btn.add_css_class("hud-action-chip");
    let pool_chip_lbl = Label::new(Some("POOL ▾"));
    pool_chip_btn.append(&pool_chip_lbl);
    {
        let st = Rc::clone(&state);
        let click = GestureClick::new();
        click.connect_released(move |_, _, _, _| {
            let mut s = st.borrow_mut();
            s.browser_expanded = !s.browser_expanded;
            s.last_browser_sig.clear();
        });
        pool_chip_btn.add_controller(click);
    }
    pool_btn_wrap.append(&pool_chip_btn);
    right_stack_box.append(&pool_btn_wrap);

    // Expandable Minion Pool Browser Card (interactive!)
    let browser_card = GtkBox::new(Orientation::Vertical, 4);
    browser_card.add_css_class("hud-panel");
    browser_card.set_size_request(252, 340);
    browser_card.set_visible(false);

    let ov_browser_hdr = Label::new(Some("MINION POOL (click to pin)"));
    ov_browser_hdr.add_css_class("section-hdr");
    ov_browser_hdr.set_halign(Align::Start);
    browser_card.append(&ov_browser_hdr);

    let ov_tribes_box = GtkBox::new(Orientation::Horizontal, 3);
    browser_card.append(&ov_tribes_box);

    let ov_tier_row = GtkBox::new(Orientation::Horizontal, 2);
    for t in [None, Some(1u8), Some(2), Some(3), Some(4), Some(5), Some(6)] {
        let lbl = match t {
            None => "All".to_string(),
            Some(n) => format!("T{n}"),
        };
        let b = Button::with_label(&lbl);
        b.add_css_class("hud-micro");
        let st = Rc::clone(&state);
        b.connect_clicked(move |_| {
            let mut s = st.borrow_mut();
            s.browser_tier = t;
            s.last_browser_sig.clear();
        });
        ov_tier_row.append(&b);
    }
    browser_card.append(&ov_tier_row);

    let ov_browser_scroll = ScrolledWindow::new();
    ov_browser_scroll.set_vexpand(true);
    ov_browser_scroll.set_size_request(238, 255);
    let ov_browser_list = GtkBox::new(Orientation::Vertical, 2);
    ov_browser_scroll.set_child(Some(&ov_browser_list));
    browser_card.append(&ov_browser_scroll);
    right_stack_box.append(&browser_card);

    // Opponent Last-Seen Board Card
    let opp_card = GtkBox::new(Orientation::Vertical, 2);
    opp_card.add_css_class("hud-panel");
    opp_card.set_size_request(236, -1);
    let opp_hdr_lbl = Label::new(Some("OPPONENT BOARD"));
    opp_hdr_lbl.add_css_class("section-hdr");
    opp_hdr_lbl.set_halign(Align::Start);
    let opp_board_box = GtkBox::new(Orientation::Vertical, 2);
    opp_card.append(&opp_hdr_lbl);
    opp_card.append(&opp_board_box);
    right_stack_box.append(&opp_card);

    hud_overlay.add_overlay(&right_stack_box);

    // ZONE 5: LEFT-BOTTOM — Session Recap Panel (Available/Banned Tribes + Last 8 Games!)
    let session_card = GtkBox::new(Orientation::Vertical, 4);
    session_card.add_css_class("hud-panel");
    session_card.set_halign(Align::Start);
    session_card.set_valign(Align::Start);
    session_card.set_margin_top(14);
    session_card.set_margin_start(14);
    session_card.set_size_request(248, -1);

    let session_hdr_lbl = Label::new(Some("SESSION RECAP"));
    session_hdr_lbl.add_css_class("section-hdr");
    session_hdr_lbl.set_halign(Align::Start);
    let session_stats_lbl = Label::new(Some(""));
    session_stats_lbl.add_css_class("hud-muted");
    session_stats_lbl.set_halign(Align::Start);
    let session_tribes_in_box = GtkBox::new(Orientation::Horizontal, 3);
    let session_tribes_out_box = GtkBox::new(Orientation::Horizontal, 3);
    let session_games_box = GtkBox::new(Orientation::Vertical, 2);
    session_card.append(&session_hdr_lbl);
    session_card.append(&session_stats_lbl);
    session_card.append(&session_tribes_in_box);
    session_card.append(&session_tribes_out_box);
    session_card.append(&session_games_box);
    hud_overlay.add_overlay(&session_card);

    // ZONE 6: BOTTOM-LEFT — Your Board Summary
    let friendly_card = GtkBox::new(Orientation::Vertical, 3);
    friendly_card.add_css_class("hud-panel");
    friendly_card.set_halign(Align::Start);
    friendly_card.set_valign(Align::End);
    friendly_card.set_margin_bottom(12);
    friendly_card.set_margin_start(12);

    let friendly_hdr_lbl = Label::new(Some("YOUR BOARD"));
    friendly_hdr_lbl.add_css_class("section-hdr");
    friendly_hdr_lbl.set_halign(Align::Start);
    let friendly_row_box = GtkBox::new(Orientation::Horizontal, 4);
    friendly_card.append(&friendly_hdr_lbl);
    friendly_card.append(&friendly_row_box);
    hud_overlay.add_overlay(&friendly_card);

    // ZONE 7: BOTTOM-RIGHT — Micro Status + 1-Click ⚙ Settings Chip (interactive!)
    let bottom_right_bar = GtkBox::new(Orientation::Horizontal, 6);
    bottom_right_bar.set_halign(Align::End);
    bottom_right_bar.set_valign(Align::End);
    bottom_right_bar.set_margin_bottom(10);
    bottom_right_bar.set_margin_end(12);

    let footer_pill = Label::new(Some("hdt-rs"));
    footer_pill.add_css_class("hud-micro");

    let gear_chip = GtkBox::new(Orientation::Horizontal, 0);
    gear_chip.add_css_class("hud-action-chip");
    gear_chip.append(&Label::new(Some("⚙")));

    bottom_right_bar.append(&footer_pill);
    bottom_right_bar.append(&gear_chip);
    hud_overlay.add_overlay(&bottom_right_bar);

    // --- 2. Interactive Control Panel (Live / Minion Pool / History / Settings) ---
    let panel_win = ApplicationWindow::builder()
        .application(app)
        .title("hdt-rs — Battlegrounds Companion")
        .default_width(720)
        .default_height(600)
        .build();

    {
        let pw = panel_win.clone();
        let click = GestureClick::new();
        click.connect_released(move |_, _, _, _| {
            pw.present();
        });
        gear_chip.add_controller(click);
    }

    let panel_root = GtkBox::new(Orientation::Vertical, 8);
    panel_root.set_margin_top(10);
    panel_root.set_margin_bottom(10);
    panel_root.set_margin_start(12);
    panel_root.set_margin_end(12);
    panel_win.set_child(Some(&panel_root));

    let stack = Stack::new();
    let switcher = StackSwitcher::new();
    switcher.set_stack(Some(&stack));
    panel_root.append(&switcher);
    panel_root.append(&stack);

    // TAB 1: Live
    let live_scroll = ScrolledWindow::new();
    live_scroll.set_vexpand(true);
    let live_box = GtkBox::new(Orientation::Vertical, 8);
    live_box.set_margin_top(6);
    live_scroll.set_child(Some(&live_box));
    let live_status_lbl = Label::new(Some("Waiting for Hearthstone..."));
    live_status_lbl.set_halign(Align::Start);
    live_status_lbl.set_wrap(true);
    let live_tribes_lbl = Label::new(Some(""));
    live_tribes_lbl.set_halign(Align::Start);
    live_tribes_lbl.set_wrap(true);
    let live_lobby_box = GtkBox::new(Orientation::Vertical, 4);
    let live_cards_box = GtkBox::new(Orientation::Vertical, 6);
    live_box.append(&live_status_lbl);
    live_box.append(&live_tribes_lbl);
    live_box.append(&live_lobby_box);
    live_box.append(&live_cards_box);
    stack.add_titled(&live_scroll, Some("live"), "Live");

    // TAB 2: Minion Pool Browser
    let pool_tab = GtkBox::new(Orientation::Vertical, 6);
    pool_tab.set_margin_top(6);
    let pool_filter_row = GtkBox::new(Orientation::Horizontal, 6);
    let search_entry = Entry::new();
    search_entry.set_placeholder_text(Some("Search minions or text..."));
    search_entry.set_hexpand(true);
    let tier_dd = DropDown::new(
        Some(StringList::new(&[
            "All Tiers",
            "Tier 1",
            "Tier 2",
            "Tier 3",
            "Tier 4",
            "Tier 5",
            "Tier 6",
            "Tier 7",
        ])),
        None::<gtk4::Expression>,
    );
    let tribe_names = [
        "All Tribes",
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
        "Neutral",
    ];
    let tribe_dd = DropDown::new(
        Some(StringList::new(&tribe_names)),
        None::<gtk4::Expression>,
    );
    pool_filter_row.append(&search_entry);
    pool_filter_row.append(&tier_dd);
    pool_filter_row.append(&tribe_dd);
    pool_tab.append(&pool_filter_row);

    let pool_count_lbl = Label::new(Some(""));
    pool_count_lbl.add_css_class("hud-muted");
    pool_count_lbl.set_halign(Align::Start);
    pool_tab.append(&pool_count_lbl);

    let pool_scroll = ScrolledWindow::new();
    pool_scroll.set_vexpand(true);
    let pool_list_box = GtkBox::new(Orientation::Vertical, 3);
    pool_scroll.set_child(Some(&pool_list_box));
    pool_tab.append(&pool_scroll);
    stack.add_titled(&pool_tab, Some("pool"), "Minion Pool");

    // TAB 3: History
    let hist_scroll = ScrolledWindow::new();
    hist_scroll.set_vexpand(true);
    let hist_box = GtkBox::new(Orientation::Vertical, 8);
    hist_box.set_margin_top(6);
    hist_scroll.set_child(Some(&hist_box));
    let hist_summary_lbl = Label::new(Some(""));
    hist_summary_lbl.add_css_class("stat-card");
    hist_summary_lbl.set_halign(Align::Fill);
    hist_summary_lbl.set_xalign(0.0);
    let hist_list_box = GtkBox::new(Orientation::Vertical, 4);
    let hist_board_preview = GtkBox::new(Orientation::Vertical, 4);
    hist_box.append(&hist_summary_lbl);
    hist_box.append(&hist_list_box);
    hist_box.append(&hist_board_preview);
    stack.add_titled(&hist_scroll, Some("history"), "History");

    // TAB 4: Settings (Full HDT Options!)
    let settings_scroll = ScrolledWindow::new();
    settings_scroll.set_vexpand(true);
    let settings_box = GtkBox::new(Orientation::Vertical, 7);
    settings_box.set_margin_top(6);
    settings_scroll.set_child(Some(&settings_box));

    let theme_row = GtkBox::new(Orientation::Horizontal, 8);
    theme_row.append(&Label::new(Some("Overlay theme:")));
    let theme_dd = DropDown::new(
        Some(StringList::new(&["Dark", "Classic", "Frost", "Minimal"])),
        None::<gtk4::Expression>,
    );
    theme_dd.set_selected(match state.borrow().config.overlay_theme {
        OverlayTheme::Dark => 0,
        OverlayTheme::Classic => 1,
        OverlayTheme::Frost => 2,
        OverlayTheme::Minimal => 3,
    });
    theme_row.append(&theme_dd);

    let opacity_row = GtkBox::new(Orientation::Horizontal, 8);
    opacity_row.append(&Label::new(Some("Opacity:")));
    let opacity_scale = Scale::with_range(Orientation::Horizontal, 0.35, 1.0, 0.05);
    opacity_scale.set_value(init_opacity);
    opacity_scale.set_hexpand(true);
    opacity_row.append(&opacity_scale);

    let show_overlay_cb = CheckButton::with_label("Enable full-screen spatial HUD overlay");
    show_overlay_cb.set_active(true);
    let only_hs_cb =
        CheckButton::with_label("Only show overlay on Hearthstone's workspace (Hyprland)");
    only_hs_cb.set_active(state.borrow().config.only_show_over_hearthstone);
    let preview_cb = CheckButton::with_label("Preview & Calibrate all HUD zones (dashed outlines)");
    preview_cb.set_active(false);
    let ct_cb = CheckButton::with_label("Click-through Hearthstone board (selective hover zones)");
    ct_cb.set_active(state.borrow().config.click_through);

    let bob_combat_cb = CheckButton::with_label("Bob's Buddy: Show during Combat");
    bob_combat_cb.set_active(state.borrow().config.show_bobs_buddy_during_combat);
    let bob_shop_cb = CheckButton::with_label("Bob's Buddy: Show compact Last Battle during Shopping");
    bob_shop_cb.set_active(state.borrow().config.show_bobs_buddy_during_shopping);

    let hover_cb = CheckButton::with_label("Hover in-game portraits for last-seen board cards");
    hover_cb.set_active(state.borrow().config.interactive_lobby_hover);
    let tier_tribe_cb =
        CheckButton::with_label("Show Tier & main Tribe chips beside in-game portraits");
    tier_tribe_cb.set_active(state.borrow().config.show_leaderboard_tier_and_tribe);
    let show_lobby_cb = CheckButton::with_label("Show 'T#' seen badges on in-game portraits");
    show_lobby_cb.set_active(state.borrow().config.show_lobby_in_overlay);

    let delay_row = GtkBox::new(Orientation::Horizontal, 8);
    delay_row.append(&Label::new(Some("Portrait hover delay (ms):")));
    let delay_spin = SpinButton::with_range(0.0, 1000.0, 50.0);
    delay_spin.set_value(state.borrow().config.overlay_mouseover_trigger_delay_ms as f64);
    delay_row.append(&delay_spin);

    let browser_btn_cb = CheckButton::with_label("Show collapsible Minion Pool button on right edge");
    browser_btn_cb.set_active(state.borrow().config.show_minion_browser_button);
    let tier7_cb = CheckButton::with_label("Include Tavern Tier 7 minions in Pool Browser");
    tier7_cb.set_active(state.borrow().config.show_tavern_tier_7);

    let recap_menu_cb = CheckButton::with_label("Session Recap: Show between games (Menu)");
    recap_menu_cb.set_active(state.borrow().config.show_session_recap_between_games);
    let recap_game_cb = CheckButton::with_label("Session Recap: Show during matches");
    recap_game_cb.set_active(state.borrow().config.show_session_recap_in_game);
    let show_opp_cb = CheckButton::with_label("Show Opponent Board (right edge)");
    show_opp_cb.set_active(state.borrow().config.show_opponent_board_hud);
    let show_friendly_cb = CheckButton::with_label("Show Your Board summary (bottom-left)");
    show_friendly_cb.set_active(state.borrow().config.show_friendly_board_hud);

    let hide_timers_cb = CheckButton::with_label("Hide Turn Timer");
    hide_timers_cb.set_active(state.borrow().config.hide_timers);
    let timer_alert_row = GtkBox::new(Orientation::Horizontal, 8);
    let timer_alert_cb = CheckButton::with_label("Alert timer color after (sec):");
    timer_alert_cb.set_active(state.borrow().config.timer_alert);
    let timer_alert_spin = SpinButton::with_range(10.0, 150.0, 5.0);
    timer_alert_spin.set_value(state.borrow().config.timer_alert_seconds as f64);
    timer_alert_row.append(&timer_alert_cb);
    timer_alert_row.append(&timer_alert_spin);

    let sim_row = GtkBox::new(Orientation::Horizontal, 8);
    sim_row.append(&Label::new(Some("Combat sim iterations:")));
    let sim_spin = SpinButton::with_range(200.0, 20000.0, 200.0);
    sim_spin.set_value(state.borrow().config.sim_iterations as f64);
    sim_row.append(&sim_spin);

    // Portrait Column Alignment Calibration (persisted!)
    let cal_hdr = Label::new(Some("Portrait Hitbox Calibration (screen fraction):"));
    cal_hdr.add_css_class("section-hdr");
    cal_hdr.set_halign(Align::Start);
    let cal_row = GtkBox::new(Orientation::Horizontal, 6);
    let col_x_spin = SpinButton::with_range(0.0, 0.5, 0.002);
    col_x_spin.set_digits(3);
    col_x_spin.set_value(state.borrow().config.portrait_col_x);
    let col_y_spin = SpinButton::with_range(0.0, 0.5, 0.002);
    col_y_spin.set_digits(3);
    col_y_spin.set_value(state.borrow().config.portrait_col_y);
    let col_w_spin = SpinButton::with_range(0.02, 0.2, 0.002);
    col_w_spin.set_digits(3);
    col_w_spin.set_value(state.borrow().config.portrait_col_w);
    let col_h_spin = SpinButton::with_range(0.3, 0.9, 0.005);
    col_h_spin.set_digits(3);
    col_h_spin.set_value(state.borrow().config.portrait_col_h);
    cal_row.append(&Label::new(Some("X:")));
    cal_row.append(&col_x_spin);
    cal_row.append(&Label::new(Some("Y:")));
    cal_row.append(&col_y_spin);
    cal_row.append(&Label::new(Some("W:")));
    cal_row.append(&col_w_spin);
    cal_row.append(&Label::new(Some("H:")));
    cal_row.append(&col_h_spin);

    let btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let fix_cfg_btn = Button::with_label("Verify log.config");
    let rebuild_btn = Button::with_label("Reload Local XML");
    let fetch_btn = Button::with_label("Update Cards (HSJSON)");
    btn_row.append(&fix_cfg_btn);
    btn_row.append(&rebuild_btn);
    btn_row.append(&fetch_btn);

    let diag_lbl = Label::new(Some(&format!(
        "Cards: {init_cards_info}\nBob's Buddy DLL bridge: {}\nLog config: {init_log_cfg_status}\nLogs dir: {} ({:.1} MB)\nLayer-shell: {} · Art cache: ~/.local/share/hdt-rs/art/",
        if BobsBuddyClient::is_available() {
            "Ready (native dotnet)"
        } else {
            "Not found (using Rust fallback)"
        },
        state.borrow().config.hearthstone_logs_dir.display(),
        logs_dir_size_bytes(&state.borrow().config.hearthstone_logs_dir) as f64 / (1024.0 * 1024.0),
        gtk4_layer_shell::is_supported()
    )));
    diag_lbl.add_css_class("stat-card");
    diag_lbl.set_xalign(0.0);
    diag_lbl.set_wrap(true);
    diag_lbl.set_selectable(true);

    let action_status_lbl = Label::new(Some(""));
    action_status_lbl.add_css_class("hud-muted");
    action_status_lbl.set_xalign(0.0);
    action_status_lbl.set_wrap(true);

    settings_box.append(&theme_row);
    settings_box.append(&opacity_row);
    settings_box.append(&show_overlay_cb);
    settings_box.append(&only_hs_cb);
    settings_box.append(&preview_cb);
    settings_box.append(&ct_cb);
    settings_box.append(&bob_combat_cb);
    settings_box.append(&bob_shop_cb);
    settings_box.append(&hover_cb);
    settings_box.append(&tier_tribe_cb);
    settings_box.append(&show_lobby_cb);
    settings_box.append(&delay_row);
    settings_box.append(&browser_btn_cb);
    settings_box.append(&tier7_cb);
    settings_box.append(&recap_menu_cb);
    settings_box.append(&recap_game_cb);
    settings_box.append(&show_opp_cb);
    settings_box.append(&show_friendly_cb);
    settings_box.append(&hide_timers_cb);
    settings_box.append(&timer_alert_row);
    settings_box.append(&sim_row);
    settings_box.append(&cal_hdr);
    settings_box.append(&cal_row);
    settings_box.append(&btn_row);
    settings_box.append(&diag_lbl);
    settings_box.append(&action_status_lbl);
    stack.add_titled(&settings_scroll, Some("settings"), "Settings");

    overlay_win.present();
    panel_win.present();

    // --- Wire signals ---
    macro_rules! bind_bool {
        ($cb:expr, $field:ident) => {{
            let st = Rc::clone(&state);
            $cb.connect_toggled(move |cb| {
                let mut s = st.borrow_mut();
                s.config.$field = cb.is_active();
                s.last_lobby_sig.clear();
                s.last_browser_sig.clear();
                s.last_recap_sig.clear();
                let _ = s.config.save();
            });
        }};
    }
    bind_bool!(only_hs_cb, only_show_over_hearthstone);
    bind_bool!(ct_cb, click_through);
    bind_bool!(bob_combat_cb, show_bobs_buddy_during_combat);
    bind_bool!(bob_shop_cb, show_bobs_buddy_during_shopping);
    bind_bool!(hover_cb, interactive_lobby_hover);
    bind_bool!(tier_tribe_cb, show_leaderboard_tier_and_tribe);
    bind_bool!(show_lobby_cb, show_lobby_in_overlay);
    bind_bool!(browser_btn_cb, show_minion_browser_button);
    bind_bool!(tier7_cb, show_tavern_tier_7);
    bind_bool!(recap_menu_cb, show_session_recap_between_games);
    bind_bool!(recap_game_cb, show_session_recap_in_game);
    bind_bool!(show_opp_cb, show_opponent_board_hud);
    bind_bool!(show_friendly_cb, show_friendly_board_hud);
    bind_bool!(hide_timers_cb, hide_timers);
    bind_bool!(timer_alert_cb, timer_alert);

    {
        let st = Rc::clone(&state);
        show_overlay_cb.connect_toggled(move |cb| {
            st.borrow_mut().overlay_user_visible = cb.is_active();
        });
    }
    {
        let st = Rc::clone(&state);
        preview_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.preview_mode = cb.is_active();
            s.last_lobby_sig.clear();
            s.last_opp_sig.clear();
            s.last_friendly_sig.clear();
            s.last_popup_sig.clear();
            s.last_browser_sig.clear();
            s.last_recap_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        theme_dd.connect_selected_notify(move |dd| {
            let theme = match dd.selected() {
                1 => OverlayTheme::Classic,
                2 => OverlayTheme::Frost,
                3 => OverlayTheme::Minimal,
                _ => OverlayTheme::Dark,
            };
            let mut s = st.borrow_mut();
            s.config.overlay_theme = theme;
            if let Some(ref provider) = s.css_provider {
                apply_theme(provider, theme);
            }
            let _ = s.config.save();
        });
    }
    {
        let ov = overlay_win.clone();
        let st = Rc::clone(&state);
        opacity_scale.connect_value_changed(move |sc| {
            let v = sc.value();
            ov.set_opacity(v);
            let mut s = st.borrow_mut();
            s.config.overlay_opacity = v;
            let _ = s.config.save();
        });
    }
    {
        let st = Rc::clone(&state);
        delay_spin.connect_value_changed(move |sp| {
            let mut s = st.borrow_mut();
            s.config.overlay_mouseover_trigger_delay_ms = sp.value() as u64;
            let _ = s.config.save();
        });
    }
    {
        let st = Rc::clone(&state);
        timer_alert_spin.connect_value_changed(move |sp| {
            let mut s = st.borrow_mut();
            s.config.timer_alert_seconds = sp.value() as u64;
            let _ = s.config.save();
        });
    }
    {
        let st = Rc::clone(&state);
        sim_spin.connect_value_changed(move |sp| {
            let iters = sp.value() as usize;
            let mut s = st.borrow_mut();
            s.config.sim_iterations = iters;
            s.tracker.sim_iterations = iters;
            let _ = s.config.save();
        });
    }
    macro_rules! bind_cal {
        ($sp:expr, $field:ident) => {{
            let st = Rc::clone(&state);
            $sp.connect_value_changed(move |sp| {
                let mut s = st.borrow_mut();
                s.config.$field = sp.value();
                s.last_lobby_sig.clear();
                let _ = s.config.save();
            });
        }};
    }
    bind_cal!(col_x_spin, portrait_col_x);
    bind_cal!(col_y_spin, portrait_col_y);
    bind_cal!(col_w_spin, portrait_col_w);
    bind_cal!(col_h_spin, portrait_col_h);

    {
        let st = Rc::clone(&state);
        search_entry.connect_changed(move |e| {
            let mut s = st.borrow_mut();
            s.browser_search = e.text().to_string();
            s.last_browser_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        tier_dd.connect_selected_notify(move |dd| {
            let mut s = st.borrow_mut();
            s.browser_tier = match dd.selected() {
                1..=7 => Some(dd.selected() as u8),
                _ => None,
            };
            s.last_browser_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        tribe_dd.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            let mut s = st.borrow_mut();
            s.browser_tribe = if idx == 0 {
                None
            } else {
                tribe_names.get(idx).map(|x| (*x).to_string())
            };
            s.last_browser_sig.clear();
        });
    }
    {
        let st = Rc::clone(&state);
        let msg = action_status_lbl.clone();
        fix_cfg_btn.connect_clicked(move |_| {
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
        let msg = action_status_lbl.clone();
        rebuild_btn.connect_clicked(move |_| {
            let path = st.borrow().config.local_card_defs_path.clone();
            if let Some(p) = path {
                msg.set_text("Rebuilding cache from local CardDefs.base.xml...");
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
        let msg = action_status_lbl.clone();
        fetch_btn.connect_clicked(move |_| {
            msg.set_text("Downloading latest cards from HearthstoneJSON...");
            let tx2 = tx.clone();
            thread::spawn(move || {
                let _ = tx2.send(BgResult::CardsRefreshed(CardDb::refresh_from_network()));
            });
        });
    }

    // Dedicated background thread hosting the persistent native `dotnet BobsBuddyBridge.exe`
    let (bb_tx, bb_rx) = mpsc::channel::<(CombatSimJob, usize)>();
    let (bb_res_tx, bb_res_rx) = mpsc::channel::<(u64, CombatOdds)>();
    if BobsBuddyClient::is_available() {
        thread::spawn(move || {
            let mut client = BobsBuddyClient::new();
            for (job, iters) in bb_rx {
                if let Ok(odds) = client.simulate(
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
                    iters.max(2000),
                    1800,
                ) {
                    let _ = bb_res_tx.send((job.seq, odds));
                }
            }
        });
    }

    // --- Main GTK Poll Loop (100ms) ---
    let poll_ms = state.borrow().config.poll_interval_ms.max(50);
    let mut tick_count: u64 = 0;
    let mut hs_ws_visible = true;
    glib::timeout_add_local(Duration::from_millis(poll_ms), move || {
        tick_count += 1;

        while let Ok((seq, odds)) = bb_res_rx.try_recv() {
            let mut s = state.borrow_mut();
            let SharedAppState {
                tracker,
                db,
                last_snapshot,
                ..
            } = &mut *s;
            tracker.apply_external_odds(seq, odds);
            *last_snapshot = tracker.snapshot(db);
        }

        while let Ok(res) = bg_rx.try_recv() {
            match res {
                BgResult::CardsRefreshed(Ok(new_db)) => {
                    action_status_lbl.set_text(&format!(
                        "Loaded {} cards from {} (build {})",
                        new_db.len(),
                        new_db.source_label,
                        new_db.build
                    ));
                    let mut s = state.borrow_mut();
                    s.db = new_db;
                    s.last_browser_sig.clear();
                }
                BgResult::CardsRefreshed(Err(e)) => {
                    action_status_lbl.set_text(&format!("Card refresh failed: {e}"));
                }
            }
        }

        // Poll downloaded card art images
        {
            let mut s = state.borrow_mut();
            if s.art.poll_ready() {
                s.art_dirty = true;
                s.last_opp_sig.clear();
                s.last_popup_sig.clear();
                s.last_browser_sig.clear();
            }
        }

        // Resolve HDT hover delay timer (OverlayMouseOverTriggerDelay)
        {
            let mut s = state.borrow_mut();
            let delay = Duration::from_millis(s.config.overlay_mouseover_trigger_delay_ms);
            if let (Some(pk), Some(since)) =
                (s.pending_hover_key.clone(), s.pending_hover_since)
            {
                if since.elapsed() >= delay {
                    s.hovered_player_key = Some(pk);
                    s.pending_hover_key = None;
                    s.pending_hover_since = None;
                }
            }
        }

        let (
            only_hs,
            user_vis,
            is_preview,
            ct,
            hv,
            show_lobby,
            show_tier_tribe,
            show_opp,
            show_friendly,
            hide_timers,
            timer_alert,
            timer_alert_secs,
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
        ) = {
            let s = state.borrow();
            let c = &s.config;
            (
                c.only_show_over_hearthstone,
                s.overlay_user_visible,
                s.preview_mode,
                c.click_through,
                c.interactive_lobby_hover,
                c.show_lobby_in_overlay,
                c.show_leaderboard_tier_and_tribe,
                c.show_opponent_board_hud,
                c.show_friendly_board_hud,
                c.hide_timers,
                c.timer_alert,
                c.timer_alert_seconds,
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
            )
        };

        if only_hs && !is_preview && (tick_count == 1 || tick_count % 4 == 0) {
            hs_ws_visible = is_hearthstone_on_active_workspace();
        }
        let should_show_overlay = user_vis && (is_preview || !only_hs || hs_ws_visible);
        if overlay_win.is_visible() != should_show_overlay {
            overlay_win.set_visible(should_show_overlay);
        }

        let (real_snap, active_key) = {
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
                let _ = bb_tx.send((job, tracker.sim_iterations.max(4000)));
            }
            if did_change || tick_count == 1 {
                *last_snapshot = tracker.snapshot(db);
            }
            let active = hovered_player_key
                .clone()
                .or_else(|| pinned_player_key.clone());
            (last_snapshot.clone(), active)
        };

        let hud_snap = if is_preview {
            preview_snapshot()
        } else {
            let mut s = real_snap.clone();
            s.phase_elapsed_secs = state
                .borrow()
                .tracker
                .phase_started_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0);
            s
        };

        let in_match = is_preview
            || (hud_snap.is_battlegrounds
                && hud_snap.phase != BgPhase::Menu
                && hud_snap.phase != BgPhase::GameOver
                && hud_snap.turn > 0);

        // --- ZONE 1: Bob's Buddy (`BgsTopBar`) ---
        let show_bob = in_match
            && ((hud_snap.phase == BgPhase::Combat && bob_combat)
                || (hud_snap.phase == BgPhase::Recruit && bob_shop));
        odds_banner.set_visible(show_bob);
        if hud_snap.phase == BgPhase::Recruit {
            odds_banner.add_css_class("hud-odds-compact");
            odds_prefix_lbl.set_text("Last Battle:");
            odds_bar.set_visible(false);
        } else {
            odds_banner.remove_css_class("hud-odds-compact");
            odds_prefix_lbl.set_text("");
            odds_bar.set_visible(true);
        }
        if let Some(ref odds) = hud_snap.last_combat_odds {
            win_lbl.set_text(&format!("WIN {:.1}%", odds.win_pct()));
            tie_lbl.set_text(&format!("TIE {:.1}%", odds.tie_pct()));
            loss_lbl.set_text(&format!("LOSS {:.1}%", odds.loss_pct()));
            let mut meta = format!("Avg {:+.1}", odds.avg_damage());
            if odds.lethal_for > 0 {
                meta.push_str(&format!("  ·  Lethal {:.0}%", odds.lethal_for_pct()));
            }
            if odds.lethal_against > 0 {
                meta.push_str(&format!("  ·  Die {:.0}%", odds.lethal_against_pct()));
            }
            if odds.engine == "Bob's Buddy" {
                meta.push_str(&format!("  ·  BB ({})", odds.iterations));
            } else if odds.approx {
                meta.push_str("  ·  ≈ stats-only");
            }
            odds_meta_lbl.set_text(&meta);
            *odds_ratios.borrow_mut() = (odds.win_pct(), odds.tie_pct(), odds.loss_pct());
        } else {
            win_lbl.set_text("WIN —");
            tie_lbl.set_text("TIE —");
            loss_lbl.set_text("LOSS —");
            odds_meta_lbl.set_text("Waiting for combat");
            *odds_ratios.borrow_mut() = (0.0, 0.0, 0.0);
        }
        odds_bar.queue_draw();

        // --- ZONE 2: Status & Timer ---
        if hud_snap.is_battlegrounds && hud_snap.turn > 0 {
            let mode = if hud_snap.is_duos { "Duos" } else { "BG" };
            let cap_s = hud_snap
                .damage_cap
                .map(|c| format!(" · Cap {c}"))
                .unwrap_or_default();
            turn_mode_lbl.set_text(&format!("{mode} Turn {}{cap_s}", hud_snap.turn));
            hero_stat_lbl.set_text(&format!(
                "{}  ·  T{}  ·  {}+{} HP",
                hud_snap.local_hero_name,
                hud_snap.local_tech_level,
                hud_snap.local_hp,
                hud_snap.local_armor
            ));
        } else {
            turn_mode_lbl.set_text("hdt-rs");
            hero_stat_lbl.set_text(&hud_snap.status_message);
        }
        phase_lbl.set_text(hud_snap.phase.label());
        phase_lbl.remove_css_class("phase-combat");
        phase_lbl.remove_css_class("phase-recruit");
        match hud_snap.phase {
            BgPhase::Combat => phase_lbl.add_css_class("phase-combat"),
            BgPhase::Recruit => phase_lbl.add_css_class("phase-recruit"),
            _ => {}
        }

        timer_pill.set_visible(!hide_timers && in_match);
        let secs = hud_snap.phase_elapsed_secs;
        timer_lbl.set_text(&format!("{}:{:02}", secs / 60, secs % 60));
        let is_alert = hud_snap.phase == BgPhase::Recruit && timer_alert && secs >= timer_alert_secs;
        if is_alert {
            timer_lbl.remove_css_class("hud-timer");
            timer_lbl.add_css_class("hud-timer-alert");
        } else {
            timer_lbl.remove_css_class("hud-timer-alert");
            timer_lbl.add_css_class("hud-timer");
        }

        // --- ZONE 3: Left Portrait Hover Hitboxes + Tier/Tribe Chips ---
        let ow = overlay_win.width() as f64;
        let oh = overlay_win.height() as f64;
        if ow > 200.0 && oh > 200.0 {
            let col_x = (ow * col_fx).round() as i32;
            let col_y = (oh * col_fy).round() as i32;
            let col_w = (ow * col_fw).round().max(54.0) as i32;
            let col_h = (oh * col_fh).round().max(300.0) as i32;
            portrait_col.set_margin_start(col_x);
            portrait_col.set_margin_top(col_y);
            portrait_col.set_size_request(col_w, col_h);
            hover_popup.set_margin_start(col_x + col_w + 12);
        }
        if is_preview {
            portrait_col.add_css_class("portrait-col-preview");
        } else {
            portrait_col.remove_css_class("portrait-col-preview");
        }
        let show_portrait_layer =
            (hv || show_lobby || show_tier_tribe) && (is_preview || !hud_snap.lobby.is_empty());
        portrait_col.set_visible(show_portrait_layer);

        let lobby_sig = format!(
            "{:?}|{}|{}|{}|{}|{}|{:.3},{:.3},{:.3},{:.3}|{}",
            active_key,
            is_preview,
            show_lobby,
            show_tier_tribe,
            hv,
            overlay_win.height(),
            col_fx,
            col_fy,
            col_fw,
            col_fh,
            hud_snap
                .lobby
                .iter()
                .map(|p| format!(
                    "{}:{}:{}:{}:{:?}",
                    p.card_id,
                    p.leaderboard_place,
                    p.tech_level,
                    p.last_seen_turn.unwrap_or(0),
                    p.main_tribe
                ))
                .collect::<Vec<_>>()
                .join(",")
        );
        if show_portrait_layer && lobby_sig != state.borrow().last_lobby_sig {
            state.borrow_mut().last_lobby_sig = lobby_sig;
            clear_children(&portrait_col);
            let slot_h = (overlay_win.height() as f64 * col_fh / 8.0)
                .round()
                .max(36.0) as i32;
            for idx in 0..8 {
                let maybe_p = hud_snap.lobby.get(idx);
                let slot = Overlay::new();
                slot.add_css_class("portrait-slot");
                slot.set_size_request(-1, slot_h);
                slot.set_vexpand(true);
                slot.set_hexpand(true);
                if is_preview {
                    slot.add_css_class("portrait-slot-preview");
                }
                let bg = GtkBox::new(Orientation::Vertical, 0);
                slot.set_child(Some(&bg));

                if let Some(p) = maybe_p {
                    let pkey = player_key(p);
                    if active_key.as_deref() == Some(pkey.as_str()) {
                        slot.add_css_class("portrait-slot-active");
                    }
                    // Tiny top-left T# seen chip
                    if show_lobby {
                        if let Some(t) = p.last_seen_turn {
                            let seen = Label::new(Some(&format!("T{t}")));
                            seen.add_css_class("portrait-seen-chip");
                            seen.set_halign(Align::Start);
                            seen.set_valign(Align::Start);
                            seen.set_margin_top(2);
                            seen.set_margin_start(2);
                            slot.add_overlay(&seen);
                        }
                    }
                    // Tiny bottom-right Tier + Main Tribe chip (matching HDT's LeaderboardTierAndTribe!)
                    if show_tier_tribe {
                        let txt = match p.main_tribe {
                            Some((ref tr, cnt)) => format!("★{} {}×{cnt}", p.tech_level, race_short(tr)),
                            None => format!("★{}", p.tech_level),
                        };
                        let tt = Label::new(Some(&txt));
                        tt.add_css_class("portrait-tribe-chip");
                        tt.set_halign(Align::End);
                        tt.set_valign(Align::End);
                        tt.set_margin_bottom(2);
                        tt.set_margin_end(2);
                        slot.add_overlay(&tt);
                    }
                }
                portrait_col.append(&slot);
            }
        }

        // --- ZONE 3B: Hover Last-Board Visual Card Popup ---
        let selected_player = active_key
            .as_deref()
            .and_then(|k| hud_snap.lobby.iter().find(|p| player_key(p) == k));
        if let Some(p) = selected_player {
            let popup_sig = format!(
                "{}|{}|{:?}|{}",
                player_key(p),
                p.total_hp(),
                p.last_seen_turn,
                p.last_seen_board
                    .iter()
                    .map(|m| format!("{}:{}:{}:{}:{}", m.card_id, m.atk, m.health, m.is_golden, m.badges()))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if popup_sig != state.borrow().last_popup_sig {
                state.borrow_mut().last_popup_sig = popup_sig;
                clear_children(&hover_popup);
                let mut st = state.borrow_mut();
                render_hover_board_popup(&hover_popup, p, &mut st.art);
            }
            hover_popup.set_visible(true);
        } else {
            hover_popup.set_visible(false);
        }

        // --- ZONE 4: Right Edge — Minion Pool Browser + Opponent Board ---
        pool_btn_wrap.set_visible(show_browser_btn);
        pool_chip_lbl.set_text(if browser_expanded { "POOL ▴" } else { "POOL ▾" });
        browser_card.set_visible(show_browser_btn && browser_expanded);

        let browser_sig = {
            let s = state.borrow();
            format!(
                "{}|{}|{:?}|{:?}|{}|{}|{}",
                s.browser_expanded,
                s.browser_search,
                s.browser_tier,
                s.browser_tribe,
                include_t7,
                s.config.pinned_minions.join(","),
                hud_snap.available_tribes.join(",")
            )
        };
        if browser_sig != state.borrow().last_browser_sig {
            state.borrow_mut().last_browser_sig = browser_sig;
            let active_set: HashSet<String> = hud_snap.available_tribes.iter().cloned().collect();
            let (tier_f, tribe_f, search, pinned_set) = {
                let s = state.borrow();
                (
                    s.browser_tier,
                    s.browser_tribe.clone(),
                    s.browser_search.clone(),
                    s.config.pinned_minions.iter().cloned().collect::<HashSet<_>>(),
                )
            };

            // Populate overlay browser tribes & cards
            if show_browser_btn && browser_expanded {
                clear_children(&ov_tribes_box);
                for tr in hud_snap.available_tribes.iter().take(5) {
                    let pill = Label::new(Some(race_short(tr)));
                    pill.add_css_class("tribe-pill-in");
                    ov_tribes_box.append(&pill);
                }
                clear_children(&ov_browser_list);
                let mut s = state.borrow_mut();
                let mut cards: Vec<CardInfo> = s
                    .db
                    .battlegrounds_pool(include_t7, &active_set, tier_f, tribe_f.as_deref(), &search)
                    .into_iter()
                    .cloned()
                    .collect();
                cards.sort_by_key(|c| (!pinned_set.contains(&c.id), c.tech_level));
                for c in cards.into_iter().take(40) {
                    let tile = s.art.get_or_fetch(ArtKind::Tile, &c.id);
                    let row = make_pool_row(&c, tile.as_deref(), pinned_set.contains(&c.id), Rc::clone(&state));
                    ov_browser_list.append(&row);
                }
            }

            // Populate Control Panel Minion Pool tab
            clear_children(&pool_list_box);
            let mut s = state.borrow_mut();
            let mut cards: Vec<CardInfo> = s
                .db
                .battlegrounds_pool(include_t7, &active_set, tier_f, tribe_f.as_deref(), &search)
                .into_iter()
                .cloned()
                .collect();
            cards.sort_by_key(|c| (!pinned_set.contains(&c.id), c.tech_level));
            pool_count_lbl.set_text(&format!(
                "{} minions in pool (click a row to pin/unpin)",
                cards.len()
            ));
            for c in cards.into_iter().take(150) {
                let tile = s.art.get_or_fetch(ArtKind::Tile, &c.id);
                let row = make_pool_row(&c, tile.as_deref(), pinned_set.contains(&c.id), Rc::clone(&state));
                pool_list_box.append(&row);
            }
        }

        // Opponent Board
        opp_card.set_visible(
            show_opp && (is_preview || !hud_snap.current_opponent_board.is_empty()),
        );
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
                    Some(t) => format!("OPP: {} (T{t})", truncate(&hud_snap.next_opponent_name, 18)),
                    None => format!("OPP: {}", truncate(&hud_snap.next_opponent_name, 18)),
                }
            } else {
                "OPPONENT BOARD".to_string()
            };
            opp_hdr_lbl.set_text(&opp_title);
            clear_children(&opp_board_box);
            let mut st = state.borrow_mut();
            for m in &hud_snap.current_opponent_board {
                let tile = st.art.get_or_fetch(ArtKind::Tile, &m.card_id);
                opp_board_box.append(&make_tile_minion_row(m, tile.as_deref()));
            }
        }

        // --- ZONE 5: Session Recap Panel ---
        let show_recap = is_preview || (!in_match && recap_menu) || (in_match && recap_game);
        session_card.set_visible(show_recap);
        if show_recap {
            let recap_sig = format!(
                "{}|{}|{}|{}",
                state.borrow().history.matches.len(),
                hud_snap.available_tribes.join(","),
                hud_snap.banned_tribes.join(","),
                state.borrow().config.show_session_recap_latest_games
            );
            if recap_sig != state.borrow().last_recap_sig {
                state.borrow_mut().last_recap_sig = recap_sig;
                let s = state.borrow();
                let sum = s.history.summary();
                session_stats_lbl.set_text(&format!(
                    "Games: {} · Avg: {:.2} · Top4: {:.0}% · 1st: {:.0}%",
                    sum.total, sum.avg_placement, sum.top4_pct, sum.win_pct
                ));
                clear_children(&session_tribes_in_box);
                if s.config.show_session_recap_tribes_available {
                    for tr in hud_snap.available_tribes.iter().take(5) {
                        let p = Label::new(Some(race_short(tr)));
                        p.add_css_class("tribe-pill-in");
                        session_tribes_in_box.append(&p);
                    }
                }
                clear_children(&session_tribes_out_box);
                if s.config.show_session_recap_tribes_banned {
                    for tr in hud_snap.banned_tribes.iter().take(6) {
                        let p = Label::new(Some(race_short(tr)));
                        p.add_css_class("tribe-pill-out");
                        session_tribes_out_box.append(&p);
                    }
                }
                clear_children(&session_games_box);
                if s.config.show_session_recap_latest_games {
                    for (rev_i, m) in s.history.matches.iter().rev().take(8).enumerate() {
                        let actual_idx = s.history.matches.len() - 1 - rev_i;
                        let r = Label::new(Some(&format!(
                            "#{}  {}  (T{})",
                            m.placement,
                            truncate(&m.hero_name, 16),
                            m.turns
                        )));
                        r.add_css_class("recap-game-row");
                        r.set_xalign(0.0);
                        let st_c = Rc::clone(&state);
                        let pw_c = panel_win.clone();
                        let click = GestureClick::new();
                        click.connect_released(move |_, _, _, _| {
                            st_c.borrow_mut().hovered_match_idx = Some(actual_idx);
                            pw_c.present();
                        });
                        r.add_controller(click);
                        session_games_box.append(&r);
                    }
                }
            }
        }

        // --- ZONE 6: Bottom-Left Your Board Summary ---
        friendly_card.set_visible(
            show_friendly && (is_preview || !hud_snap.current_friendly_board.is_empty()),
        );
        let fr_sig = hud_snap
            .current_friendly_board
            .iter()
            .map(|m| format!("{}:{}:{}", m.name, m.atk, m.health))
            .collect::<Vec<_>>()
            .join(",");
        if fr_sig != state.borrow().last_friendly_sig {
            state.borrow_mut().last_friendly_sig = fr_sig;
            let total_atk: i32 = hud_snap.current_friendly_board.iter().map(|m| m.atk).sum();
            let total_hp: i32 = hud_snap
                .current_friendly_board
                .iter()
                .map(|m| m.health)
                .sum();
            friendly_hdr_lbl.set_text(&format!(
                "YOUR BOARD  ({}/7)  ·  Σ {}/{}",
                hud_snap.current_friendly_board.len(),
                total_atk,
                total_hp
            ));
            clear_children(&friendly_row_box);
            for m in &hud_snap.current_friendly_board {
                let chip = GtkBox::new(Orientation::Vertical, 0);
                chip.add_css_class("minion-chip");
                let name = Label::new(Some(&truncate(&m.name, 10)));
                name.add_css_class("hud-muted");
                let stats = Label::new(Some(&format!("{}/{}", m.atk, m.health)));
                chip.append(&name);
                chip.append(&stats);
                friendly_row_box.append(&chip);
            }
        }

        // --- ZONE 7: Bottom-Right Footer + Selective Wayland Input Region ---
        let preview_tag = if is_preview { " · PREVIEW" } else { "" };
        footer_pill.set_text(&format!(
            "hdt-rs · {} · {} ev{preview_tag}",
            if hud_snap.active_log_session.is_empty() {
                "no log"
            } else {
                &hud_snap.active_log_session
            },
            hud_snap.lines_parsed
        ));

        if should_show_overlay {
            update_input_region(
                &overlay_win,
                ct,
                &[
                    (&portrait_col, hv),
                    (&pool_btn_wrap, show_browser_btn),
                    (&browser_card, show_browser_btn && browser_expanded),
                    (&session_card, show_recap),
                    (&bottom_right_bar, true),
                ],
            );
        }

        // --- Update Control Panel Live & History Tabs ---
        if tick_count == 1 || tick_count % 5 == 0 || state.borrow().art_dirty {
            state.borrow_mut().art_dirty = false;
            live_status_lbl.set_text(&format!(
                "Scene: {} | Phase: {} | Turn: {} | Hero: {} ({}+{} HP, T{}) | {}",
                real_snap.scene_mode,
                real_snap.phase.label(),
                real_snap.turn,
                real_snap.local_hero_name,
                real_snap.local_hp,
                real_snap.local_armor,
                real_snap.local_tech_level,
                real_snap.status_message
            ));
            live_tribes_lbl.set_text(&format!(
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
            clear_children(&live_lobby_box);
            let panel_snap = if is_preview { &hud_snap } else { &real_snap };
            for p in &panel_snap.lobby {
                let seen = match p.last_seen_turn {
                    Some(t) => format!("seen T{t} ({} minions)", p.last_seen_board.len()),
                    None => "not seen".into(),
                };
                let tr = p
                    .main_tribe
                    .as_ref()
                    .map(|(n, c)| format!(" · {n}×{c}"))
                    .unwrap_or_default();
                let btn = Button::with_label(&format!(
                    "#{} {} — Tier {} | {} (+{}) HP{tr} | {seen}",
                    p.leaderboard_place, p.name, p.tech_level, p.health, p.armor
                ));
                let st = Rc::clone(&state);
                let pk = player_key(p);
                btn.connect_clicked(move |_| {
                    let mut s = st.borrow_mut();
                    s.pinned_player_key = Some(pk.clone());
                    s.last_popup_sig.clear();
                });
                live_lobby_box.append(&btn);
            }

            clear_children(&live_cards_box);
            let target = active_key
                .as_deref()
                .and_then(|k| panel_snap.lobby.iter().find(|p| player_key(p) == k));
            if let Some(p) = target {
                let mut st = state.borrow_mut();
                render_hover_board_popup(&live_cards_box, p, &mut st.art);
            }

            render_history(
                &state.borrow().history,
                state.borrow().hovered_match_idx,
                &hist_summary_lbl,
                &hist_list_box,
                &hist_board_preview,
                Rc::clone(&state),
            );
        }

        glib::ControlFlow::Continue
    });
}

fn make_pool_row(
    c: &CardInfo,
    tile_path: Option<&std::path::Path>,
    pinned: bool,
    state: Rc<RefCell<SharedAppState>>,
) -> Overlay {
    let ov = Overlay::new();
    ov.add_css_class("minion-row");
    if pinned {
        ov.add_css_class("minion-row-pinned");
    }
    ov.set_vexpand(false);

    let bg = make_cropped_art(tile_path, 226, 26, 4.0, "");
    ov.set_child(Some(&bg));

    let fg = GtkBox::new(Orientation::Horizontal, 4);
    fg.add_css_class("minion-scrim");
    let tier = Label::new(Some(&format!("{}", c.tech_level)));
    tier.add_css_class("tier-badge");
    let star = Label::new(Some(if pinned { "★" } else { "" }));
    star.add_css_class("kw-badge");
    let name = Label::new(Some(&truncate(&c.name, 16)));
    name.set_hexpand(true);
    name.set_halign(Align::Start);
    let stats = Label::new(Some(&format!("{}/{}", c.atk, c.health)));
    fg.append(&tier);
    if pinned {
        fg.append(&star);
    }
    fg.append(&name);
    fg.append(&stats);
    ov.add_overlay(&fg);

    let cid = c.id.clone();
    let click = GestureClick::new();
    click.connect_released(move |_, _, _, _| {
        let mut s = state.borrow_mut();
        s.config.toggle_pin_minion(&cid);
        s.last_browser_sig.clear();
    });
    ov.add_controller(click);
    ov
}

fn make_cropped_art(
    path: Option<&std::path::Path>,
    width: i32,
    height: i32,
    radius: f64,
    placeholder_text: &str,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(width);
    area.set_content_height(height);
    area.set_hexpand(false);
    area.set_vexpand(false);
    let pixbuf = path.and_then(|p| Pixbuf::from_file(p).ok());
    let ph = placeholder_text.to_string();

    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        let r = radius.min(wf / 2.0).min(hf / 2.0);
        if r > 0.0 {
            let deg = std::f64::consts::PI / 180.0;
            cr.new_sub_path();
            cr.arc(wf - r, r, r, -90.0 * deg, 0.0);
            cr.arc(wf - r, hf - r, r, 0.0, 90.0 * deg);
            cr.arc(r, hf - r, r, 90.0 * deg, 180.0 * deg);
            cr.arc(r, r, r, 180.0 * deg, 270.0 * deg);
            cr.close_path();
            cr.clip();
        }
        if let Some(ref pb) = pixbuf {
            let pw = pb.width() as f64;
            let ph_px = pb.height() as f64;
            if pw > 0.0 && ph_px > 0.0 {
                let scale = (wf / pw).max(hf / ph_px) * 1.12;
                let dx = (wf - pw * scale) / 2.0;
                let dy = (hf - ph_px * scale) / 2.0;
                cr.save().ok();
                cr.translate(dx, dy);
                cr.scale(scale, scale);
                cr.set_source_pixbuf(pb, 0.0, 0.0);
                let _ = cr.paint();
                cr.restore().ok();
                return;
            }
        }
        cr.set_source_rgba(0.08, 0.10, 0.16, 0.92);
        cr.rectangle(0.0, 0.0, wf, hf);
        let _ = cr.fill();
        if !ph.is_empty() {
            cr.set_source_rgba(0.58, 0.64, 0.72, 0.9);
            cr.set_font_size(12.0);
            if let Ok(ext) = cr.text_extents(&ph) {
                cr.move_to((wf - ext.width()) / 2.0, (hf + ext.height()) / 2.0);
                let _ = cr.show_text(&ph);
            }
        }
    });
    area
}

fn render_hover_board_popup(container: &GtkBox, p: &LobbyPlayer, art: &mut ArtCache) {
    let hdr = GtkBox::new(Orientation::Horizontal, 8);
    let hero_path = art.get_or_fetch(ArtKind::Portrait, &p.card_id);
    let avatar = make_cropped_art(hero_path.as_deref(), 36, 36, 6.0, "?");
    hdr.append(&avatar);

    let title_col = GtkBox::new(Orientation::Vertical, 1);
    title_col.set_hexpand(true);
    let name_lbl = Label::new(Some(&format!("#{}  {}", p.leaderboard_place, p.name)));
    name_lbl.add_css_class("hud-title");
    name_lbl.set_halign(Align::Start);

    let tribe_s = p
        .main_tribe
        .as_ref()
        .map(|(n, c)| format!("  ·  {n} ×{c}"))
        .unwrap_or_default();
    let meta_str = match p.last_seen_turn {
        Some(t) => format!(
            "Tier {}  ·  {}+{} HP{tribe_s}  ·  Seen T{t}",
            p.tech_level, p.health, p.armor
        ),
        None => format!("Tier {}  ·  {}+{} HP  ·  Not seen yet", p.tech_level, p.health, p.armor),
    };
    let meta_lbl = Label::new(Some(&meta_str));
    meta_lbl.add_css_class("hud-muted");
    meta_lbl.set_halign(Align::Start);
    title_col.append(&name_lbl);
    title_col.append(&meta_lbl);
    hdr.append(&title_col);
    container.append(&hdr);

    if p.last_seen_board.is_empty() {
        let empty = Label::new(Some("Fight this player to capture their warband cards."));
        empty.add_css_class("hud-muted");
        empty.set_halign(Align::Start);
        empty.set_margin_top(4);
        container.append(&empty);
        return;
    }

    let cards_row = GtkBox::new(Orientation::Horizontal, 5);
    for m in &p.last_seen_board {
        let art_path = art.get_or_fetch(ArtKind::Portrait, &m.card_id);
        cards_row.append(&make_visual_card(m, art_path.as_deref()));
    }
    container.append(&cards_row);
}

fn make_visual_card(m: &MinionSnapshot, art_path: Option<&std::path::Path>) -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 2);
    card.add_css_class("hs-card");
    if m.is_golden {
        card.add_css_class("hs-card-golden");
    }
    if m.divine_shield {
        card.add_css_class("hs-card-ds");
    }
    if m.taunt {
        card.add_css_class("hs-card-taunt");
    }
    card.set_size_request(92, 122);
    card.set_hexpand(false);
    card.set_vexpand(false);

    let art_ov = Overlay::new();
    let art_img = make_cropped_art(art_path, 84, 60, 5.0, "?");
    art_ov.set_child(Some(&art_img));

    let tier_pip = Label::new(Some(&format!("★{}", m.tech_level)));
    tier_pip.add_css_class("hs-tier-pip");
    tier_pip.set_halign(Align::Start);
    tier_pip.set_valign(Align::Start);
    tier_pip.set_margin_top(2);
    tier_pip.set_margin_start(2);
    art_ov.add_overlay(&tier_pip);

    if m.is_golden {
        let g = Label::new(Some("G"));
        g.add_css_class("hs-tier-pip");
        g.set_halign(Align::End);
        g.set_valign(Align::Start);
        g.set_margin_top(2);
        g.set_margin_end(2);
        art_ov.add_overlay(&g);
    }
    card.append(&art_ov);

    let name = Label::new(Some(&truncate(&m.name, 13)));
    name.add_css_class("hs-card-name");
    name.set_max_width_chars(12);
    card.append(&name);

    let kw_row = GtkBox::new(Orientation::Horizontal, 2);
    kw_row.set_halign(Align::Center);
    kw_row.set_vexpand(true);
    let mut kws = Vec::new();
    if m.taunt {
        kws.push("T");
    }
    if m.divine_shield {
        kws.push("DS");
    }
    if m.poisonous {
        kws.push("PSN");
    } else if m.venomous {
        kws.push("VNM");
    }
    if m.reborn {
        kws.push("RB");
    }
    if m.mega_windfury {
        kws.push("MWF");
    } else if m.windfury {
        kws.push("WF");
    }
    if m.stealth {
        kws.push("STL");
    }
    if m.cleave {
        kws.push("CLV");
    }
    if m.deathrattle {
        kws.push("DR");
    }
    for kw in kws.into_iter().take(3) {
        let b = Label::new(Some(kw));
        b.add_css_class("hs-kw-pill");
        kw_row.append(&b);
    }
    card.append(&kw_row);

    let stats_row = GtkBox::new(Orientation::Horizontal, 0);
    let atk = Label::new(Some(&format!("{}", m.atk)));
    atk.add_css_class("hs-stat-atk");
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let hp = Label::new(Some(&format!("{}", m.health)));
    hp.add_css_class("hs-stat-hp");
    stats_row.append(&atk);
    stats_row.append(&spacer);
    stats_row.append(&hp);
    card.append(&stats_row);
    card
}

fn make_tile_minion_row(m: &MinionSnapshot, tile_path: Option<&std::path::Path>) -> Overlay {
    let ov = Overlay::new();
    ov.add_css_class("minion-row");
    if m.is_golden {
        ov.add_css_class("minion-row-golden");
    }
    ov.set_vexpand(false);
    let bg = make_cropped_art(tile_path, 226, 26, 4.0, "");
    ov.set_child(Some(&bg));

    let fg = GtkBox::new(Orientation::Horizontal, 5);
    fg.add_css_class("minion-scrim");
    let tier = Label::new(Some(&format!("{}", m.tech_level)));
    tier.add_css_class("tier-badge");
    let name = Label::new(Some(&truncate(&m.name, 16)));
    name.set_hexpand(true);
    name.set_halign(Align::Start);
    let badges = m.badges();
    let stats = Label::new(Some(&format!("{}/{}", m.atk, m.health)));
    fg.append(&tier);
    fg.append(&name);
    if !badges.is_empty() {
        let kw = Label::new(Some(&badges));
        kw.add_css_class("kw-badge");
        fg.append(&kw);
    }
    fg.append(&stats);
    ov.add_overlay(&fg);
    ov
}

fn render_history(
    history: &MatchHistory,
    selected_idx: Option<usize>,
    summary_lbl: &Label,
    list_box: &GtkBox,
    board_preview: &GtkBox,
    state: Rc<RefCell<SharedAppState>>,
) {
    let s = history.summary();
    summary_lbl.set_text(&format!(
        "Matches: {}   |   Avg Place: {:.2}   |   Top 4: {:.1}%   |   1st: {:.1}%",
        s.total, s.avg_placement, s.top4_pct, s.win_pct
    ));
    clear_children(list_box);
    for (rev_i, m) in history.matches.iter().rev().take(25).enumerate() {
        let actual_idx = history.matches.len() - 1 - rev_i;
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
            st.borrow_mut().hovered_match_idx = Some(actual_idx);
        });
        list_box.append(&btn);
    }
    if history.matches.is_empty() {
        let lbl = Label::new(Some("No completed matches recorded yet."));
        lbl.add_css_class("hud-muted");
        lbl.set_xalign(0.0);
        list_box.append(&lbl);
    }

    clear_children(board_preview);
    if let Some(idx) = selected_idx {
        if let Some(m) = history.matches.get(idx) {
            render_match_final_board(board_preview, m, &mut state.borrow_mut().art);
        }
    }
}

fn render_match_final_board(container: &GtkBox, m: &CompletedMatch, art: &mut ArtCache) {
    let hdr = Label::new(Some(&format!(
        "Final Board — #{} {} (Turn {})",
        m.placement, m.hero_name, m.turns
    )));
    hdr.add_css_class("hud-title");
    hdr.set_halign(Align::Start);
    container.append(&hdr);

    let row = GtkBox::new(Orientation::Horizontal, 5);
    for minion in &m.final_board {
        let art_path = art.get_or_fetch(ArtKind::Portrait, &minion.card_id);
        row.append(&make_visual_card(minion, art_path.as_deref()));
    }
    container.append(&row);
}

fn clear_children(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
