use crate::card_defs::CardDb;
use crate::config::{ensure_hearthstone_log_configs, logs_dir_size_bytes, AppConfig};
use crate::history::MatchHistory;
use crate::simulator::CombatOdds;
use crate::state::{BgPhase, GameTracker, LobbyPlayer, LogTailer, MinionSnapshot, UiSnapshot};
use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, CssProvider,
    DrawingArea, Label, Orientation, Overlay, Scale, ScrolledWindow, SpinButton, Stack,
    StackSwitcher,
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
    background-color: rgba(14, 17, 26, 0.84);
    border: 1px solid rgba(148, 163, 184, 0.28);
    border-radius: 10px;
    padding: 7px 11px;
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
    background-color: rgba(14, 17, 26, 0.82);
    border: 1px solid rgba(148, 163, 184, 0.26);
    border-radius: 9px;
    padding: 5px 10px;
    color: #e2e8f0;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.hud-micro {
    background-color: rgba(14, 17, 26, 0.62);
    border: 1px solid rgba(148, 163, 184, 0.18);
    border-radius: 6px;
    padding: 2px 7px;
    font-size: 10px;
    color: #94a3b8;
    font-family: "JetBrains Mono", "Inter", monospace;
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
    background-color: rgba(30, 36, 52, 0.78);
    border-radius: 5px;
    padding: 2px 6px;
    margin-bottom: 2px;
    font-size: 11px;
}
.minion-chip {
    background-color: rgba(30, 36, 52, 0.80);
    border: 1px solid rgba(148, 163, 184, 0.20);
    border-radius: 5px;
    padding: 2px 6px;
    font-size: 10.5px;
}
.tier-badge {
    background-color: rgba(245, 158, 11, 0.26);
    color: #fde68a;
    border-radius: 4px;
    padding: 0px 4px;
    font-size: 9.5px;
    font-weight: 700;
}
.seen-badge {
    background-color: rgba(56, 189, 248, 0.18);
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
.lobby-row {
    padding: 2px 5px;
    border-radius: 4px;
    font-size: 10.5px;
    margin-bottom: 1px;
}
.lobby-local {
    background-color: rgba(59, 130, 246, 0.28);
    border: 1px solid rgba(96, 165, 250, 0.40);
}
.lobby-next {
    background-color: rgba(239, 68, 68, 0.28);
    border: 1px solid rgba(248, 113, 113, 0.42);
}
.lobby-dead {
    color: #64748b;
}
.stat-card {
    background-color: alpha(currentColor, 0.06);
    border-radius: 8px;
    padding: 8px 12px;
}
"#;

struct SharedAppState {
    config: AppConfig,
    db: CardDb,
    tracker: GameTracker,
    tailer: LogTailer,
    history: MatchHistory,
    last_snapshot: UiSnapshot,
    preview_mode: bool,
    overlay_user_visible: bool,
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
        last_snapshot: UiSnapshot::default(),
        preview_mode: false,
        overlay_user_visible: true,
    }));

    app.connect_activate(move |app| {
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

fn apply_click_through(win: &ApplicationWindow, click_through: bool) {
    if let Some(surface) = win.surface() {
        if click_through {
            let empty = cairo::Region::create();
            surface.set_input_region(Some(&empty));
        } else {
            let rect = cairo::RectangleInt::new(0, 0, win.width().max(1), win.height().max(1));
            let full = cairo::Region::create_rectangle(&rect);
            surface.set_input_region(Some(&full));
        }
    }
}

/// Checks via `hyprctl` whether a `hearthstone.exe` window is on the currently active workspace.
/// Returns `true` if Hyprland isn't available (safe fallback on other compositors).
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
    let sample_minions = |names: &[(&str, u8, i32, i32, bool, bool, bool)]| {
        names
            .iter()
            .enumerate()
            .map(|(i, &(name, tier, atk, hp, ds, taunt, reborn))| MinionSnapshot {
                entity_id: i as i32,
                card_id: String::new(),
                name: name.to_string(),
                atk,
                health: hp,
                tech_level: tier,
                race: 0,
                zone_pos: i as i32 + 1,
                is_golden: i == 1,
                taunt,
                divine_shield: ds,
                poisonous: false,
                venomous: i == 3,
                reborn,
                windfury: i == 0,
                mega_windfury: false,
                stealth: false,
                cleave: false,
                deathrattle: i == 2,
            })
            .collect()
    };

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
        current_friendly_board: sample_minions(&[
            ("Bonker", 4, 100, 148, false, false, false),
            ("Prickly Piper", 3, 20, 17, false, true, false),
            ("Bristleback", 2, 17, 21, false, true, false),
            ("Earthsong", 6, 12, 18, true, false, false),
        ]),
        current_opponent_board: sample_minions(&[
            ("Converter", 5, 18, 12, false, false, true),
            ("Brain Rotter", 2, 25, 25, true, false, true),
            ("Necromancer", 3, 14, 9, false, true, true),
            ("Preacher", 4, 10, 16, false, false, true),
        ]),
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
                name: "Scabbs".into(),
                health: 30,
                armor: 10,
                tech_level: 6,
                leaderboard_place: 1,
                last_seen_turn: Some(6),
                ..Default::default()
            },
            LobbyPlayer {
                name: "Aranna".into(),
                health: 26,
                armor: 5,
                tech_level: 5,
                leaderboard_place: 2,
                is_local: true,
                ..Default::default()
            },
            LobbyPlayer {
                name: "Tavish".into(),
                health: 18,
                armor: 0,
                tech_level: 5,
                leaderboard_place: 3,
                is_next_opponent: true,
                last_seen_turn: Some(7),
                ..Default::default()
            },
            LobbyPlayer {
                name: "Nozdormu".into(),
                health: 15,
                armor: 0,
                tech_level: 4,
                leaderboard_place: 4,
                last_seen_turn: Some(5),
                ..Default::default()
            },
            LobbyPlayer {
                name: "Kerrigan".into(),
                health: 11,
                armor: 0,
                tech_level: 4,
                leaderboard_place: 5,
                last_seen_turn: Some(4),
                ..Default::default()
            },
            LobbyPlayer {
                name: "Flurgl".into(),
                health: 8,
                armor: 0,
                tech_level: 5,
                leaderboard_place: 6,
                last_seen_turn: Some(7),
                ..Default::default()
            },
            LobbyPlayer {
                name: "Eternus".into(),
                health: 0,
                armor: 0,
                tech_level: 4,
                leaderboard_place: 7,
                ..Default::default()
            },
            LobbyPlayer {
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
        status_message: "Preview layout active".into(),
    }
}

fn build_windows(app: &Application, state: Rc<RefCell<SharedAppState>>) {
    let (init_opacity, init_ct, init_log_cfg_status, init_cards_info) = {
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
            cfg_status,
            cards_info,
        )
    };

    // --- 1. Full-screen transparent Wayland Layer-Shell Spatial HUD ---
    let overlay_win = ApplicationWindow::builder()
        .application(app)
        .title("hdt-rs Overlay")
        .decorated(false)
        .resizable(false)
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

    // Transparent full-screen overlay root so each HUD module sits in its own relevant spot!
    let hud_overlay = Overlay::new();
    let transparent_bg = GtkBox::new(Orientation::Vertical, 0);
    transparent_bg.set_hexpand(true);
    transparent_bg.set_vexpand(true);
    hud_overlay.set_child(Some(&transparent_bg));
    overlay_win.set_child(Some(&hud_overlay));

    // ZONE 1: TOP-CENTER — Combat Odds Banner (above enemy hero portrait)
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

    // Segmented probability bar drawn via Cairo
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
            // Background track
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

    // ZONE 2: TOP-RIGHT — Match Status, Turn, Hero, Tier & HP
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

    // ZONE 3: RIGHT (under status) — Live Turn / Phase Timer (near HS rope)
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

    // ZONE 4: LEFT-CENTER — Lobby Leaderboard (beside HS's 8 hero portraits)
    let lobby_card = GtkBox::new(Orientation::Vertical, 2);
    lobby_card.add_css_class("hud-panel");
    lobby_card.set_halign(Align::Start);
    lobby_card.set_valign(Align::Center);
    lobby_card.set_margin_start(10);
    lobby_card.set_size_request(198, -1);

    let lobby_hdr_lbl = Label::new(Some("LOBBY"));
    lobby_hdr_lbl.add_css_class("section-hdr");
    lobby_hdr_lbl.set_halign(Align::Start);
    let lobby_box = GtkBox::new(Orientation::Vertical, 1);
    lobby_card.append(&lobby_hdr_lbl);
    lobby_card.append(&lobby_box);
    hud_overlay.add_overlay(&lobby_card);

    // ZONE 5: RIGHT-CENTER — Last-Seen Opponent Board (beside Bob's shop / combat field)
    let opp_card = GtkBox::new(Orientation::Vertical, 2);
    opp_card.add_css_class("hud-panel");
    opp_card.set_halign(Align::End);
    opp_card.set_valign(Align::Center);
    opp_card.set_margin_end(14);
    opp_card.set_size_request(255, -1);

    let opp_hdr_lbl = Label::new(Some("OPPONENT BOARD"));
    opp_hdr_lbl.add_css_class("section-hdr");
    opp_hdr_lbl.set_halign(Align::Start);
    let opp_board_box = GtkBox::new(Orientation::Vertical, 2);
    opp_card.append(&opp_hdr_lbl);
    opp_card.append(&opp_board_box);
    hud_overlay.add_overlay(&opp_card);

    // ZONE 6: BOTTOM-LEFT — Your Warband Summary & Power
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

    // ZONE 7: BOTTOM-RIGHT — Subtle Tracker Status pill
    let footer_pill = Label::new(Some("hdt-rs · waiting for log"));
    footer_pill.add_css_class("hud-micro");
    footer_pill.set_halign(Align::End);
    footer_pill.set_valign(Align::End);
    footer_pill.set_margin_bottom(12);
    footer_pill.set_margin_end(14);
    hud_overlay.add_overlay(&footer_pill);

    {
        let st_ct = Rc::clone(&state);
        overlay_win.connect_map(move |w| {
            apply_click_through(w, st_ct.borrow().config.click_through);
        });
    }
    overlay_win.present();
    if init_ct {
        apply_click_through(&overlay_win, true);
    }

    // --- 2. Interactive Control Panel / History Window ---
    let panel_win = ApplicationWindow::builder()
        .application(app)
        .title("hdt-rs — Battlegrounds Companion")
        .default_width(580)
        .default_height(540)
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

    // Live tab
    let live_scroll = ScrolledWindow::new();
    live_scroll.set_vexpand(true);
    let live_box = GtkBox::new(Orientation::Vertical, 8);
    live_box.set_margin_top(6);
    live_scroll.set_child(Some(&live_box));
    let live_status_lbl = Label::new(Some("Waiting for Hearthstone..."));
    live_status_lbl.set_halign(Align::Start);
    live_status_lbl.set_wrap(true);
    let live_boards_lbl = Label::new(Some(""));
    live_boards_lbl.set_halign(Align::Start);
    live_boards_lbl.set_selectable(true);
    live_boards_lbl.set_wrap(true);
    let live_lobby_box = GtkBox::new(Orientation::Vertical, 4);
    live_box.append(&live_status_lbl);
    live_box.append(&live_boards_lbl);
    live_box.append(&live_lobby_box);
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
    let only_hs_cb = CheckButton::with_label("Only show overlay on Hearthstone's workspace (Hyprland)");
    only_hs_cb.set_active(state.borrow().config.only_show_over_hearthstone);
    let preview_cb = CheckButton::with_label("Preview all HUD zones on screen (sample data)");
    preview_cb.set_active(false);
    let ct_cb = CheckButton::with_label("Click-through overlay (pass all mouse clicks to game)");
    ct_cb.set_active(init_ct);
    let show_lobby_cb = CheckButton::with_label("Show Lobby Leaderboard (left edge)");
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
        "Cards: {init_cards_info}\nLog config: {init_log_cfg_status}\nLogs dir: {} ({:.1} MB)\nLayer-shell supported: {}",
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
            st.borrow_mut().preview_mode = cb.is_active();
        });
    }
    {
        let ov = overlay_win.clone();
        let st = Rc::clone(&state);
        ct_cb.connect_toggled(move |cb| {
            let ct = cb.is_active();
            apply_click_through(&ov, ct);
            let mut s = st.borrow_mut();
            s.config.click_through = ct;
            let _ = s.config.save();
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

    // Initial history render
    render_history(&state.borrow().history, &hist_summary_lbl, &hist_list_box);

    // --- Periodic poll loop on GTK main loop ---
    let poll_ms = state.borrow().config.poll_interval_ms.max(50);
    let mut tick_count: u64 = 0;
    let mut hs_ws_visible = true;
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

        // Check Hyprland workspace visibility ~every 400ms
        let (only_hs, user_vis, preview) = {
            let s = state.borrow();
            (
                s.config.only_show_over_hearthstone,
                s.overlay_user_visible,
                s.preview_mode,
            )
        };
        if only_hs && !preview && (tick_count == 1 || tick_count % 4 == 0) {
            hs_ws_visible = is_hearthstone_on_active_workspace();
        }
        let should_show_overlay = user_vis && (preview || !only_hs || hs_ws_visible);
        if overlay_win.is_visible() != should_show_overlay {
            overlay_win.set_visible(should_show_overlay);
            if should_show_overlay {
                apply_click_through(&overlay_win, state.borrow().config.click_through);
            }
        }

        let (
            real_snap,
            show_lobby,
            show_opp,
            show_friendly,
            show_timer,
            is_preview,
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
                ..
            } = &mut *s;
            let did_change = tailer.poll(tracker, db, history);
            if did_change || tick_count == 1 {
                *last_snapshot = tracker.snapshot(db);
            }
            (
                last_snapshot.clone(),
                config.show_lobby_in_overlay,
                config.show_opponent_board_hud,
                config.show_friendly_board_hud,
                config.show_turn_timer,
                *preview_mode,
            )
        };

        let hud_snap = if is_preview {
            preview_snapshot()
        } else {
            let mut s = real_snap.clone();
            // Live elapsed timer tick from tracker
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

        // --- ZONE 4: Left-Edge Lobby Leaderboard ---
        lobby_card.set_visible(show_lobby && (is_preview || !hud_snap.lobby.is_empty()));
        clear_children(&lobby_box);
        if show_lobby {
            for p in &hud_snap.lobby {
                let row = GtkBox::new(Orientation::Horizontal, 4);
                row.add_css_class("lobby-row");
                if p.is_local {
                    row.add_css_class("lobby-local");
                } else if p.is_next_opponent {
                    row.add_css_class("lobby-next");
                }
                if !p.is_alive() {
                    row.add_css_class("lobby-dead");
                }
                let place_name = Label::new(Some(&format!(
                    "{}. {}",
                    p.leaderboard_place,
                    truncate(&p.name, 12)
                )));
                place_name.set_hexpand(true);
                place_name.set_halign(Align::Start);
                row.append(&place_name);

                if let Some(t) = p.last_seen_turn {
                    let seen = Label::new(Some(&format!("T{t}")));
                    seen.add_css_class("seen-badge");
                    row.append(&seen);
                }

                let tier = Label::new(Some(&format!("★{}", p.tech_level)));
                tier.add_css_class("tier-badge");
                let hp = Label::new(Some(&format!("{}", p.total_hp())));
                hp.set_width_chars(3);
                hp.set_xalign(1.0);
                row.append(&tier);
                row.append(&hp);
                lobby_box.append(&row);
            }
        }

        // --- ZONE 5: Right-Edge Opponent Board ---
        opp_card.set_visible(
            show_opp && (is_preview || !hud_snap.current_opponent_board.is_empty()),
        );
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
        for m in &hud_snap.current_opponent_board {
            opp_board_box.append(&make_minion_row(m));
        }

        // --- ZONE 6: Bottom-Left Your Board Summary ---
        friendly_card.set_visible(
            show_friendly && (is_preview || !hud_snap.current_friendly_board.is_empty()),
        );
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

        // --- Update Control Panel Live tab (always uses real data) ---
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
        let mut board_text = String::new();
        board_text.push_str("Your board:\n");
        for m in &real_snap.current_friendly_board {
            board_text.push_str(&format!(
                "  [T{}] {} {}/{} {}\n",
                m.tech_level,
                m.name,
                m.atk,
                m.health,
                m.badges()
            ));
        }
        if real_snap.current_friendly_board.is_empty() {
            board_text.push_str("  (empty)\n");
        }
        board_text.push_str("\nOpponent board:\n");
        for m in &real_snap.current_opponent_board {
            board_text.push_str(&format!(
                "  [T{}] {} {}/{} {}\n",
                m.tech_level,
                m.name,
                m.atk,
                m.health,
                m.badges()
            ));
        }
        if real_snap.current_opponent_board.is_empty() {
            board_text.push_str("  (empty)\n");
        }
        live_boards_lbl.set_text(&board_text);

        clear_children(&live_lobby_box);
        for p in &real_snap.lobby {
            let seen = match p.last_seen_turn {
                Some(t) => format!("seen T{t} ({} minions)", p.last_seen_board.len()),
                None => "not seen yet".into(),
            };
            let lbl = Label::new(Some(&format!(
                "#{} {} — Tier {} | {} (+{}) HP | {}",
                p.leaderboard_place, p.name, p.tech_level, p.health, p.armor, seen
            )));
            lbl.set_xalign(0.0);
            live_lobby_box.append(&lbl);
        }

        if real_snap.phase == BgPhase::GameOver {
            render_history(&state.borrow().history, &hist_summary_lbl, &hist_list_box);
        }

        glib::ControlFlow::Continue
    });
}

fn make_minion_row(m: &MinionSnapshot) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 4);
    row.add_css_class("minion-row");
    let tier = Label::new(Some(&format!("{}", m.tech_level)));
    tier.add_css_class("tier-badge");
    let name = Label::new(Some(&truncate(&m.name, 16)));
    name.set_hexpand(true);
    name.set_halign(Align::Start);
    let badges = m.badges();
    let stats = Label::new(Some(&format!("{}/{}", m.atk, m.health)));
    row.append(&tier);
    row.append(&name);
    if !badges.is_empty() {
        let kw = Label::new(Some(&badges));
        kw.add_css_class("kw-badge");
        row.append(&kw);
    }
    row.append(&stats);
    row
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
