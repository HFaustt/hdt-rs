use crate::art_cache::{ArtCache, ArtKind};
use crate::card_defs::CardDb;
use crate::config::{ensure_hearthstone_log_configs, logs_dir_size_bytes, AppConfig};
use crate::history::MatchHistory;
use crate::simulator::CombatOdds;
use crate::state::{BgPhase, GameTracker, LobbyPlayer, LogTailer, MinionSnapshot, UiSnapshot};
use gtk4::cairo;
use gtk4::gdk;
use gtk4::gdk_pixbuf::Pixbuf;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, CssProvider,
    DrawingArea, EventControllerMotion, GestureClick, Label, Orientation, Overlay, Scale,
    ScrolledWindow, SpinButton, Stack, StackSwitcher,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const APP_ID: &str = "dev.faust.hdt-rs";

const CSS: &str = r#"
window.overlay-win {
    background-color: transparent;
}
.hud-panel {
    background-color: rgba(14, 17, 26, 0.86);
    border: 1px solid rgba(148, 163, 184, 0.28);
    border-radius: 10px;
    padding: 7px 10px;
    color: #e6ebf5;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.hud-odds-banner {
    background-color: rgba(14, 17, 26, 0.88);
    border: 1px solid rgba(148, 163, 184, 0.34);
    border-radius: 12px;
    padding: 7px 16px;
    color: #f1f5f9;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.hud-pill {
    background-color: rgba(14, 17, 26, 0.84);
    border: 1px solid rgba(148, 163, 184, 0.26);
    border-radius: 9px;
    padding: 5px 10px;
    color: #e2e8f0;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.hud-micro {
    background-color: rgba(14, 17, 26, 0.64);
    border: 1px solid rgba(148, 163, 184, 0.18);
    border-radius: 6px;
    padding: 2px 7px;
    font-size: 10px;
    color: #94a3b8;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.hover-popup {
    background-color: rgba(11, 14, 22, 0.95);
    border: 1px solid rgba(245, 158, 11, 0.55);
    border-radius: 14px;
    padding: 10px 12px;
    color: #f1f5f9;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.65);
    font-family: "JetBrains Mono", "Inter", monospace;
}
.hs-card {
    background: linear-gradient(180deg, #1f2536 0%, #111520 100%);
    border: 2px solid #475569;
    border-radius: 10px;
    padding: 3px;
}
.hs-card-golden {
    border: 2px solid #fbbf24;
    background: linear-gradient(180deg, #3b2d0a 0%, #1b1608 100%);
    box-shadow: 0 0 10px rgba(251, 191, 36, 0.45);
}
.hs-card-ds {
    box-shadow: 0 0 10px rgba(56, 189, 248, 0.65);
}
.hs-card-taunt {
    border-color: #cbd5e1;
    border-width: 3px;
}
.hs-card-art-wrap {
    border-radius: 7px;
    background-color: #0b0e17;
    overflow: hidden;
}
.hs-card-name {
    background-color: rgba(15, 23, 42, 0.92);
    border-radius: 4px;
    padding: 2px 3px;
    font-size: 9.5px;
    font-weight: 700;
    color: #f8fafc;
}
.hs-stat-atk {
    background-color: #d97706;
    border: 1.5px solid #fef3c7;
    border-radius: 999px;
    color: #ffffff;
    font-weight: 800;
    font-size: 11px;
    padding: 1px 6px;
}
.hs-stat-hp {
    background-color: #b91c1c;
    border: 1.5px solid #fecaca;
    border-radius: 999px;
    color: #ffffff;
    font-weight: 800;
    font-size: 11px;
    padding: 1px 6px;
}
.hs-tier-pip {
    background-color: rgba(245, 158, 11, 0.92);
    border: 1px solid #fef3c7;
    border-radius: 999px;
    color: #1c1917;
    font-weight: 800;
    font-size: 9.5px;
    padding: 0px 5px;
}
.hs-kw-pill {
    background-color: rgba(59, 130, 246, 0.30);
    border: 1px solid rgba(147, 197, 253, 0.40);
    border-radius: 4px;
    color: #dbeafe;
    font-size: 8.5px;
    font-weight: 700;
    padding: 0px 3px;
}
.hud-title {
    font-weight: 700;
    font-size: 12px;
    color: #f8fafc;
}
.hud-muted {
    font-size: 10px;
    color: #94a3b8;
}
.hud-timer {
    font-size: 14px;
    font-weight: 700;
    color: #fde68a;
}
.phase-pill {
    background-color: rgba(99, 102, 241, 0.28);
    border: 1px solid rgba(129, 140, 248, 0.45);
    border-radius: 5px;
    padding: 1px 6px;
    font-size: 10px;
    font-weight: 700;
    color: #c7d2fe;
}
.phase-combat {
    background-color: rgba(239, 68, 68, 0.30);
    border-color: rgba(248, 113, 113, 0.60);
    color: #fecaca;
}
.phase-recruit {
    background-color: rgba(16, 185, 129, 0.26);
    border-color: rgba(52, 211, 153, 0.55);
    color: #a7f3d0;
}
.odds-win { color: #34d399; font-weight: 700; font-size: 13px; }
.odds-tie { color: #fbbf24; font-weight: 700; font-size: 13px; }
.odds-loss { color: #f87171; font-weight: 700; font-size: 13px; }
.odds-meta { color: #cbd5e1; font-size: 11px; }
.section-hdr {
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: #94a3b8;
    margin-bottom: 3px;
}
.minion-row {
    background-color: rgba(24, 30, 44, 0.88);
    border: 1px solid rgba(148, 163, 184, 0.24);
    border-radius: 6px;
    padding: 0px;
    margin-bottom: 2px;
    font-size: 11px;
}
.minion-row-golden {
    border-color: rgba(251, 191, 36, 0.60);
}
.minion-scrim {
    background: linear-gradient(90deg, rgba(12, 15, 24, 0.92) 0%, rgba(12, 15, 24, 0.68) 60%, rgba(12, 15, 24, 0.88) 100%);
    border-radius: 5px;
    padding: 2px 5px;
}
.minion-chip {
    background-color: rgba(30, 36, 52, 0.82);
    border: 1px solid rgba(148, 163, 184, 0.22);
    border-radius: 6px;
    padding: 2px 6px;
    font-size: 10.5px;
}
.tier-badge {
    background-color: rgba(245, 158, 11, 0.28);
    color: #fde68a;
    border-radius: 4px;
    padding: 0px 4px;
    font-size: 9.5px;
    font-weight: 700;
}
.seen-badge {
    background-color: rgba(56, 189, 248, 0.22);
    color: #7dd3fc;
    border-radius: 4px;
    padding: 0px 3px;
    font-size: 9px;
    font-weight: 600;
}
.kw-badge {
    color: #93c5fd;
    font-size: 9.5px;
    font-weight: 600;
}
.portrait-col {
    background-color: transparent;
}
.portrait-col-preview {
    background-color: rgba(245, 158, 11, 0.08);
    border: 1px dashed rgba(251, 191, 36, 0.55);
    border-radius: 10px;
}
.portrait-slot {
    background-color: transparent;
    border-radius: 8px;
    border: 1.5px solid transparent;
    transition: border-color 100ms ease, background-color 100ms ease;
}
.portrait-slot-preview {
    border: 1px dashed rgba(148, 163, 184, 0.40);
}
.portrait-slot-active {
    border-color: rgba(251, 191, 36, 0.85);
    background-color: rgba(245, 158, 11, 0.12);
}
.portrait-seen-chip {
    background-color: rgba(11, 15, 25, 0.86);
    border: 1px solid rgba(56, 189, 248, 0.70);
    border-radius: 4px;
    color: #7dd3fc;
    font-size: 9px;
    font-weight: 800;
    padding: 0px 4px;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.portrait-hp-chip {
    background-color: rgba(11, 15, 25, 0.82);
    border: 1px solid rgba(251, 191, 36, 0.45);
    border-radius: 4px;
    color: #fde68a;
    font-size: 8.5px;
    font-weight: 700;
    padding: 0px 3px;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.stat-card {
    background-color: alpha(currentColor, 0.06);
    border-radius: 8px;
    padding: 8px 12px;
}
.hero-thumb {
    border-radius: 5px;
    background-color: #1e293b;
}
"#;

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
    hovered_player_key: Option<String>,
    pinned_player_key: Option<String>,
    last_lobby_sig: String,
    last_opp_sig: String,
    last_friendly_sig: String,
    last_popup_sig: String,
    art_dirty: bool,
}

enum BgResult {
    CardsRefreshed(Result<CardDb, String>),
}

pub fn run_gui(config: AppConfig, db: CardDb, history: MatchHistory) {
    let app = Application::builder().application_id(APP_ID).build();

    let state = Rc::new(RefCell::new(SharedAppState {
        tailer: LogTailer::new(config.hearthstone_logs_dir.clone()),
        tracker: GameTracker::new(config.sim_iterations),
        config,
        db,
        history,
        art: ArtCache::new(),
        last_snapshot: UiSnapshot::default(),
        preview_mode: false,
        overlay_user_visible: true,
        hovered_player_key: None,
        pinned_player_key: None,
        last_lobby_sig: String::new(),
        last_opp_sig: String::new(),
        last_friendly_sig: String::new(),
        last_popup_sig: String::new(),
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
        load_css();
        build_windows(app, Rc::clone(&state));
    });

    app.run();
}

fn load_css() {
    let provider = CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Sets Wayland input region so Hearthstone stays 100% click-through EVERYWHERE
/// except the interactive Lobby Leaderboard card on the left edge (when enabled).
fn update_input_region(
    win: &ApplicationWindow,
    lobby_card: &GtkBox,
    click_through: bool,
    interactive_hover: bool,
) {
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
    if interactive_hover && lobby_card.is_visible() {
        if let Some(bounds) = lobby_card.compute_bounds(win) {
            let rect = cairo::RectangleInt::new(
                bounds.x().floor() as i32,
                bounds.y().floor() as i32,
                bounds.width().ceil().max(1.0) as i32,
                bounds.height().ceil().max(1.0) as i32,
            );
            let _ = region.union_rectangle(&rect);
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
        }),
        last_opponent_seen_turn: Some(7),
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
                ..Default::default()
            },
            LobbyPlayer {
                card_id: "TB_BaconShop_HERO_57_SKIN_C4".into(),
                name: "Nozdormu".into(),
                health: 15,
                armor: 0,
                tech_level: 4,
                leaderboard_place: 4,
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
        status_message: "Preview layout active — hover a hero on the left!".into(),
    }
}

fn build_windows(app: &Application, state: Rc<RefCell<SharedAppState>>) {
    let (init_opacity, init_ct, init_hover, init_log_cfg_status, init_cards_info) = {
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
        (
            st.config.overlay_opacity,
            st.config.click_through,
            st.config.interactive_lobby_hover,
            cfg_status,
            cards_info,
        )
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

    // ZONE 1: TOP-CENTER — Combat Odds Banner
    let odds_banner = GtkBox::new(Orientation::Vertical, 3);
    odds_banner.add_css_class("hud-odds-banner");
    odds_banner.set_halign(Align::Center);
    odds_banner.set_valign(Align::Start);
    odds_banner.set_margin_top(10);
    odds_banner.set_size_request(390, -1);

    let odds_top_row = GtkBox::new(Orientation::Horizontal, 14);
    odds_top_row.set_halign(Align::Center);
    let win_lbl = Label::new(Some("WIN —"));
    win_lbl.add_css_class("odds-win");
    let tie_lbl = Label::new(Some("TIE —"));
    tie_lbl.add_css_class("odds-tie");
    let loss_lbl = Label::new(Some("LOSS —"));
    loss_lbl.add_css_class("odds-loss");
    let odds_meta_lbl = Label::new(Some(""));
    odds_meta_lbl.add_css_class("odds-meta");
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

    // ZONE 2: TOP-RIGHT — Match Status Pill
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

    // ZONE 3: RIGHT (under status) — Live Turn Timer
    let timer_pill = GtkBox::new(Orientation::Horizontal, 6);
    timer_pill.add_css_class("hud-pill");
    timer_pill.set_halign(Align::End);
    timer_pill.set_valign(Align::Start);
    timer_pill.set_margin_top(70);
    timer_pill.set_margin_end(14);
    let timer_icon_lbl = Label::new(Some("⏱"));
    timer_icon_lbl.add_css_class("hud-muted");
    let timer_lbl = Label::new(Some("0:00"));
    timer_lbl.add_css_class("hud-timer");
    timer_pill.append(&timer_icon_lbl);
    timer_pill.append(&timer_lbl);
    hud_overlay.add_overlay(&timer_pill);

    // ZONE 4: INVISIBLE HOVER HITBOXES ALIGNED OVER HEARTHSTONE'S OWN 8 PORTRAITS!
    // Uses zero duplicate icons — only micro "T#" seen badges + hover detection.
    let portrait_col = GtkBox::new(Orientation::Vertical, 0);
    portrait_col.add_css_class("portrait-col");
    portrait_col.set_halign(Align::Start);
    portrait_col.set_valign(Align::Start);
    // Initial proportions tuned for 1536x960 (16:10); dynamically updated each tick from actual overlay size
    portrait_col.set_margin_start(116);
    portrait_col.set_margin_top(158);
    portrait_col.set_size_request(86, 596);
    let lobby_card = portrait_col.clone(); // alias for input-region updater
    let lobby_box = portrait_col.clone();
    hud_overlay.add_overlay(&portrait_col);

    // Clear hover when mouse leaves the portrait column
    {
        let st = Rc::clone(&state);
        let motion = EventControllerMotion::new();
        motion.connect_leave(move |_| {
            st.borrow_mut().hovered_player_key = None;
        });
        portrait_col.add_controller(motion);
    }

    // ZONE 4B: HOVER POPUP — Rich Last-Seen Board with compact Visual Hearthstone Cards!
    let hover_popup = GtkBox::new(Orientation::Vertical, 5);
    hover_popup.add_css_class("hover-popup");
    hover_popup.set_halign(Align::Start);
    hover_popup.set_valign(Align::Center);
    hover_popup.set_margin_start(222);
    hover_popup.set_visible(false);
    hud_overlay.add_overlay(&hover_popup);

    // ZONE 5: RIGHT-CENTER — Last-Seen Opponent Board (compact tile bars)
    let opp_card = GtkBox::new(Orientation::Vertical, 2);
    opp_card.add_css_class("hud-panel");
    opp_card.set_halign(Align::End);
    opp_card.set_valign(Align::Center);
    opp_card.set_margin_end(12);
    opp_card.set_size_request(236, -1);

    let opp_hdr_lbl = Label::new(Some("OPPONENT BOARD"));
    opp_hdr_lbl.add_css_class("section-hdr");
    opp_hdr_lbl.set_halign(Align::Start);
    let opp_board_box = GtkBox::new(Orientation::Vertical, 2);
    opp_card.append(&opp_hdr_lbl);
    opp_card.append(&opp_board_box);
    hud_overlay.add_overlay(&opp_card);

    // ZONE 6: BOTTOM-LEFT — Your Board Summary
    let friendly_card = GtkBox::new(Orientation::Vertical, 3);
    friendly_card.add_css_class("hud-panel");
    friendly_card.set_halign(Align::Start);
    friendly_card.set_valign(Align::End);
    friendly_card.set_margin_bottom(14);
    friendly_card.set_margin_start(12);

    let friendly_hdr_lbl = Label::new(Some("YOUR BOARD"));
    friendly_hdr_lbl.add_css_class("section-hdr");
    friendly_hdr_lbl.set_halign(Align::Start);
    let friendly_row_box = GtkBox::new(Orientation::Horizontal, 4);
    friendly_card.append(&friendly_hdr_lbl);
    friendly_card.append(&friendly_row_box);
    hud_overlay.add_overlay(&friendly_card);

    // ZONE 7: BOTTOM-RIGHT — Micro Status Pill
    let footer_pill = Label::new(Some("hdt-rs · waiting for log"));
    footer_pill.add_css_class("hud-micro");
    footer_pill.set_halign(Align::End);
    footer_pill.set_valign(Align::End);
    footer_pill.set_margin_bottom(12);
    footer_pill.set_margin_end(14);
    hud_overlay.add_overlay(&footer_pill);

    {
        let st_ct = Rc::clone(&state);
        let lc = lobby_card.clone();
        overlay_win.connect_map(move |w| {
            let s = st_ct.borrow();
            update_input_region(
                w,
                &lc,
                s.config.click_through,
                s.config.interactive_lobby_hover,
            );
        });
    }
    overlay_win.present();
    update_input_region(&overlay_win, &lobby_card, init_ct, init_hover);

    // --- 2. Interactive Control Panel / History Window ---
    let panel_win = ApplicationWindow::builder()
        .application(app)
        .title("hdt-rs — Battlegrounds Companion")
        .default_width(680)
        .default_height(560)
        .build();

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

    // Live tab (also has clickable/hoverable player board inspector with real cards!)
    let live_scroll = ScrolledWindow::new();
    live_scroll.set_vexpand(true);
    let live_box = GtkBox::new(Orientation::Vertical, 8);
    live_box.set_margin_top(6);
    live_scroll.set_child(Some(&live_box));
    let live_status_lbl = Label::new(Some("Waiting for Hearthstone..."));
    live_status_lbl.set_halign(Align::Start);
    live_status_lbl.set_wrap(true);
    let live_lobby_box = GtkBox::new(Orientation::Vertical, 4);
    let live_cards_box = GtkBox::new(Orientation::Vertical, 6);
    live_box.append(&live_status_lbl);
    live_box.append(&live_lobby_box);
    live_box.append(&live_cards_box);
    stack.add_titled(&live_scroll, Some("live"), "Live");

    // History tab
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
    hist_box.append(&hist_summary_lbl);
    hist_box.append(&hist_list_box);
    stack.add_titled(&hist_scroll, Some("history"), "History");

    // Settings tab
    let settings_scroll = ScrolledWindow::new();
    settings_scroll.set_vexpand(true);
    let settings_box = GtkBox::new(Orientation::Vertical, 9);
    settings_box.set_margin_top(8);
    settings_scroll.set_child(Some(&settings_box));

    let show_overlay_cb = CheckButton::with_label("Enable full-screen spatial HUD overlay");
    show_overlay_cb.set_active(true);
    let only_hs_cb =
        CheckButton::with_label("Only show overlay on Hearthstone's workspace (Hyprland)");
    only_hs_cb.set_active(state.borrow().config.only_show_over_hearthstone);
    let preview_cb = CheckButton::with_label("Preview all HUD zones on screen (real card art!)");
    preview_cb.set_active(false);
    let hover_cb =
        CheckButton::with_label("Hover in-game portraits for last-seen board popup");
    hover_cb.set_active(init_hover);
    let ct_cb =
        CheckButton::with_label("Click-through Hearthstone board (passes clicks everywhere else)");
    ct_cb.set_active(init_ct);
    let show_lobby_cb = CheckButton::with_label("Show 'T#' seen badges on in-game portraits");
    show_lobby_cb.set_active(state.borrow().config.show_lobby_in_overlay);
    let show_opp_cb = CheckButton::with_label("Show Opponent Board (right edge)");
    show_opp_cb.set_active(state.borrow().config.show_opponent_board_hud);
    let show_friendly_cb = CheckButton::with_label("Show Your Board summary (bottom-left)");
    show_friendly_cb.set_active(state.borrow().config.show_friendly_board_hud);
    let show_timer_cb = CheckButton::with_label("Show Turn Timer (top-right)");
    show_timer_cb.set_active(state.borrow().config.show_turn_timer);

    let opacity_row = GtkBox::new(Orientation::Horizontal, 8);
    opacity_row.append(&Label::new(Some("Opacity:")));
    let opacity_scale = Scale::with_range(Orientation::Horizontal, 0.35, 1.0, 0.05);
    opacity_scale.set_value(init_opacity);
    opacity_scale.set_hexpand(true);
    opacity_row.append(&opacity_scale);

    let sim_row = GtkBox::new(Orientation::Horizontal, 8);
    sim_row.append(&Label::new(Some("Combat sim iterations:")));
    let sim_spin = SpinButton::with_range(200.0, 20000.0, 200.0);
    sim_spin.set_value(state.borrow().config.sim_iterations as f64);
    sim_row.append(&sim_spin);

    let btn_row = GtkBox::new(Orientation::Horizontal, 8);
    let fix_cfg_btn = Button::with_label("Verify log.config");
    let rebuild_btn = Button::with_label("Reload Local XML");
    let fetch_btn = Button::with_label("Update Cards (HSJSON)");
    btn_row.append(&fix_cfg_btn);
    btn_row.append(&rebuild_btn);
    btn_row.append(&fetch_btn);

    let diag_lbl = Label::new(Some(&format!(
        "Cards: {init_cards_info}\nLog config: {init_log_cfg_status}\nLogs dir: {} ({:.1} MB)\nLayer-shell supported: {}\nCard art cache: ~/.local/share/hdt-rs/art/",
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

    settings_box.append(&show_overlay_cb);
    settings_box.append(&only_hs_cb);
    settings_box.append(&preview_cb);
    settings_box.append(&hover_cb);
    settings_box.append(&ct_cb);
    settings_box.append(&show_lobby_cb);
    settings_box.append(&show_opp_cb);
    settings_box.append(&show_friendly_cb);
    settings_box.append(&show_timer_cb);
    settings_box.append(&opacity_row);
    settings_box.append(&sim_row);
    settings_box.append(&btn_row);
    settings_box.append(&diag_lbl);
    settings_box.append(&action_status_lbl);
    stack.add_titled(&settings_scroll, Some("settings"), "Settings");

    panel_win.present();

    // --- Wire Settings signals ---
    {
        let st = Rc::clone(&state);
        show_overlay_cb.connect_toggled(move |cb| {
            st.borrow_mut().overlay_user_visible = cb.is_active();
        });
    }
    {
        let st = Rc::clone(&state);
        only_hs_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.config.only_show_over_hearthstone = cb.is_active();
            let _ = s.config.save();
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
        });
    }
    {
        let ov = overlay_win.clone();
        let lc = lobby_card.clone();
        let st = Rc::clone(&state);
        hover_cb.connect_toggled(move |cb| {
            let hv = cb.is_active();
            let ct = {
                let mut s = st.borrow_mut();
                s.config.interactive_lobby_hover = hv;
                if !hv {
                    s.hovered_player_key = None;
                    s.pinned_player_key = None;
                }
                let _ = s.config.save();
                s.config.click_through
            };
            update_input_region(&ov, &lc, ct, hv);
        });
    }
    {
        let ov = overlay_win.clone();
        let lc = lobby_card.clone();
        let st = Rc::clone(&state);
        ct_cb.connect_toggled(move |cb| {
            let ct = cb.is_active();
            let hv = {
                let mut s = st.borrow_mut();
                s.config.click_through = ct;
                let _ = s.config.save();
                s.config.interactive_lobby_hover
            };
            update_input_region(&ov, &lc, ct, hv);
        });
    }
    {
        let st = Rc::clone(&state);
        show_lobby_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.config.show_lobby_in_overlay = cb.is_active();
            let _ = s.config.save();
        });
    }
    {
        let st = Rc::clone(&state);
        show_opp_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.config.show_opponent_board_hud = cb.is_active();
            let _ = s.config.save();
        });
    }
    {
        let st = Rc::clone(&state);
        show_friendly_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.config.show_friendly_board_hud = cb.is_active();
            let _ = s.config.save();
        });
    }
    {
        let st = Rc::clone(&state);
        show_timer_cb.connect_toggled(move |cb| {
            let mut s = st.borrow_mut();
            s.config.show_turn_timer = cb.is_active();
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
        sim_spin.connect_value_changed(move |sp| {
            let iters = sp.value() as usize;
            let mut s = st.borrow_mut();
            s.config.sim_iterations = iters;
            s.tracker.sim_iterations = iters;
            let _ = s.config.save();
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

    render_history(&state.borrow().history, &hist_summary_lbl, &hist_list_box);

    // --- Main GTK Poll Loop (100ms) ---
    let poll_ms = state.borrow().config.poll_interval_ms.max(50);
    let mut tick_count: u64 = 0;
    let mut hs_ws_visible = true;
    // Also remove any extra unintended padding when minion rows are empty
    glib::timeout_add_local(Duration::from_millis(poll_ms), move || {
        tick_count += 1;
        while let Ok(res) = bg_rx.try_recv() {
            match res {
                BgResult::CardsRefreshed(Ok(new_db)) => {
                    action_status_lbl.set_text(&format!(
                        "Loaded {} cards from {} (build {})",
                        new_db.len(),
                        new_db.source_label,
                        new_db.build
                    ));
                    state.borrow_mut().db = new_db;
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
                s.last_lobby_sig.clear();
                s.last_opp_sig.clear();
                s.last_popup_sig.clear();
            }
        }

        // Hyprland workspace auto-hide check (~every 400ms)
        let (only_hs, user_vis, preview, ct, hv) = {
            let s = state.borrow();
            (
                s.config.only_show_over_hearthstone,
                s.overlay_user_visible,
                s.preview_mode,
                s.config.click_through,
                s.config.interactive_lobby_hover,
            )
        };
        if only_hs && !preview && (tick_count == 1 || tick_count % 4 == 0) {
            hs_ws_visible = is_hearthstone_on_active_workspace();
        }
        let should_show_overlay = user_vis && (preview || !only_hs || hs_ws_visible);
        if overlay_win.is_visible() != should_show_overlay {
            overlay_win.set_visible(should_show_overlay);
        }

        let (
            real_snap,
            show_lobby,
            show_opp,
            show_friendly,
            show_timer,
            is_preview,
            active_key,
        ) = {
            let mut s = state.borrow_mut();
            let SharedAppState {
                tailer,
                tracker,
                db,
                history,
                config,
                last_snapshot,
                preview_mode,
                hovered_player_key,
                pinned_player_key,
                ..
            } = &mut *s;
            let did_change = tailer.poll(tracker, db, history);
            if did_change || tick_count == 1 {
                *last_snapshot = tracker.snapshot(db);
            }
            let active_key = hovered_player_key
                .clone()
                .or_else(|| pinned_player_key.clone());
            (
                last_snapshot.clone(),
                config.show_lobby_in_overlay,
                config.show_opponent_board_hud,
                config.show_friendly_board_hud,
                config.show_turn_timer,
                *preview_mode,
                active_key,
            )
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
                && hud_snap.turn > 0);

        // --- ZONE 1: Top-Center Combat Odds Banner ---
        odds_banner.set_visible(in_match || is_preview);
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

        // --- ZONE 2: Top-Right Status Pill ---
        if hud_snap.is_battlegrounds && hud_snap.turn > 0 {
            let mode = if hud_snap.is_duos { "Duos" } else { "BG" };
            turn_mode_lbl.set_text(&format!("{mode} Turn {}", hud_snap.turn));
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

        // --- ZONE 3: Turn Timer Pill ---
        timer_pill.set_visible(show_timer && in_match);
        let secs = hud_snap.phase_elapsed_secs;
        timer_lbl.set_text(&format!("{}:{:02}", secs / 60, secs % 60));

        // --- ZONE 4: Invisible Hover Hitboxes Aligned Over Hearthstone's Own 8 Portraits ---
        let ow = overlay_win.width() as f64;
        let oh = overlay_win.height() as f64;
        let col_frac_x = 0.092;
        let col_frac_y = 0.175;
        let col_frac_w = 0.048;
        let col_frac_h = 0.675;
        if ow > 200.0 && oh > 200.0 {
            let col_x = (ow * col_frac_x).round() as i32;
            let col_y = (oh * col_frac_y).round() as i32;
            let col_w = (ow * col_frac_w).round().max(60.0) as i32;
            let col_h = (oh * col_frac_h).round().max(320.0) as i32;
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

        let show_portrait_layer = (hv || show_lobby) && (is_preview || !hud_snap.lobby.is_empty());
        portrait_col.set_visible(show_portrait_layer);

        let lobby_sig = format!(
            "{:?}|{}|{}|{}|{}|{}",
            active_key,
            is_preview,
            show_lobby,
            hv,
            overlay_win.height(),
            hud_snap
                .lobby
                .iter()
                .map(|p| format!(
                    "{}:{}:{}:{}",
                    p.card_id,
                    p.leaderboard_place,
                    p.total_hp(),
                    p.last_seen_turn.unwrap_or(0)
                ))
                .collect::<Vec<_>>()
                .join(",")
        );
        if show_portrait_layer && lobby_sig != state.borrow().last_lobby_sig {
            state.borrow_mut().last_lobby_sig = lobby_sig;
            clear_children(&lobby_box);
            let slot_h = (overlay_win.height() as f64 * col_frac_h / 8.0)
                .round()
                .max(40.0) as i32;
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
                bg.set_hexpand(true);
                bg.set_vexpand(true);
                slot.set_child(Some(&bg));

                if let Some(p) = maybe_p {
                    let pkey = player_key(p);
                    if active_key.as_deref() == Some(pkey.as_str()) {
                        slot.add_css_class("portrait-slot-active");
                    }

                    // Show ONLY a tiny micro-chip if we have captured their last-seen board!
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
                        if is_preview {
                            let nm = Label::new(Some(&format!("#{}", idx + 1)));
                            nm.add_css_class("portrait-hp-chip");
                            nm.set_halign(Align::End);
                            nm.set_valign(Align::End);
                            nm.set_margin_bottom(2);
                            nm.set_margin_end(2);
                            slot.add_overlay(&nm);
                        }
                    }

                    // Hover directly over Hearthstone's in-game portrait -> show last-seen board popup!
                    if hv {
                        let st = Rc::clone(&state);
                        let pk = pkey.clone();
                        let motion = EventControllerMotion::new();
                        motion.connect_enter(move |_, _, _| {
                            st.borrow_mut().hovered_player_key = Some(pk.clone());
                        });
                        slot.add_controller(motion);

                        let st = Rc::clone(&state);
                        let pk = pkey;
                        let click = GestureClick::new();
                        click.connect_released(move |_, _, _, _| {
                            let mut s = st.borrow_mut();
                            if s.pinned_player_key.as_deref() == Some(pk.as_str()) {
                                s.pinned_player_key = None;
                            } else {
                                s.pinned_player_key = Some(pk.clone());
                            }
                            s.last_lobby_sig.clear();
                        });
                        slot.add_controller(click);
                    }
                }
                lobby_box.append(&slot);
            }
        }

        // Always keep Wayland selective input region matched to the Lobby card bounds!
        if should_show_overlay {
            update_input_region(&overlay_win, &lobby_card, ct, hv);
        }

        // --- ZONE 4B: Hover Last-Board Visual Card Popup ---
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

        // --- ZONE 5: Right-Edge Opponent Board (with tile art) ---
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

        // --- ZONE 7: Bottom-Right Micro Status ---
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

        // --- Update Control Panel Live tab ---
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
            clear_children(&live_lobby_box);
            let panel_snap = if is_preview { &hud_snap } else { &real_snap };
            for p in &panel_snap.lobby {
                let seen = match p.last_seen_turn {
                    Some(t) => format!("seen T{t} ({} minions)", p.last_seen_board.len()),
                    None => "not seen yet".into(),
                };
                let btn = Button::with_label(&format!(
                    "#{} {} — Tier {} | {} (+{}) HP | {}",
                    p.leaderboard_place, p.name, p.tech_level, p.health, p.armor, seen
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
        }

        if real_snap.phase == BgPhase::GameOver {
            render_history(&state.borrow().history, &hist_summary_lbl, &hist_list_box);
        }

        glib::ControlFlow::Continue
    });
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
        // Rounded rectangle clip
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
                // Trim slight white padding margins present in HearthstoneJSON 256x JPEGs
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

        // Fallback dark background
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

    let meta_str = match p.last_seen_turn {
        Some(t) => format!(
            "Tier {}  ·  {}+{} HP  ·  Last seen Turn {t} ({} minions)",
            p.tech_level,
            p.health,
            p.armor,
            p.last_seen_board.len()
        ),
        None => format!(
            "Tier {}  ·  {}+{} HP  ·  Board not seen yet",
            p.tech_level, p.health, p.armor
        ),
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

    // Exact-sized DrawingArea artwork (never inflates to 256x256!)
    let art_ov = Overlay::new();
    art_ov.add_css_class("hs-card-art-wrap");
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

    // Name plate
    let name = Label::new(Some(&truncate(&m.name, 13)));
    name.add_css_class("hs-card-name");
    name.set_max_width_chars(12);
    card.append(&name);

    // Keyword badges row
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

    // Live ATK / HP orbs along the bottom
    let stats_row = GtkBox::new(Orientation::Horizontal, 0);
    let atk = Label::new(Some(&format!("{}", m.atk)));
    atk.add_css_class("hs-stat-atk");
    atk.set_halign(Align::Start);
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let hp = Label::new(Some(&format!("{}", m.health)));
    hp.add_css_class("hs-stat-hp");
    hp.set_halign(Align::End);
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

    // Exact 226x26 DrawingArea tile art — never expands to 256x59!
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

fn render_history(history: &MatchHistory, summary_lbl: &Label, list_box: &GtkBox) {
    let s = history.summary();
    summary_lbl.set_text(&format!(
        "Matches: {}   |   Avg Place: {:.2}   |   Top 4: {:.1}%   |   1st: {:.1}%",
        s.total, s.avg_placement, s.top4_pct, s.win_pct
    ));
    clear_children(list_box);
    for m in history.matches.iter().rev().take(25) {
        let mode = if m.is_duos { "Duos" } else { "Solo" };
        let place = if m.placement > 0 {
            format!("#{}", m.placement)
        } else {
            "—".into()
        };
        let lbl = Label::new(Some(&format!(
            "{place}  {} ({mode}, T{}) — {}",
            m.hero_name,
            m.turns,
            m.timestamp_utc.chars().take(10).collect::<String>()
        )));
        lbl.set_xalign(0.0);
        list_box.append(&lbl);
    }
    if history.matches.is_empty() {
        let lbl = Label::new(Some("No completed matches recorded yet."));
        lbl.add_css_class("hud-muted");
        lbl.set_xalign(0.0);
        list_box.append(&lbl);
    }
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
