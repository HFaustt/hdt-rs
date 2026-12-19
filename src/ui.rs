use crate::card_defs::CardDb;
use crate::config::{
    ensure_hearthstone_log_configs, logs_dir_size_bytes, AppConfig, OverlayPosition,
};
use crate::history::MatchHistory;
use crate::state::{BgPhase, GameTracker, LogTailer, MinionSnapshot, UiSnapshot};
use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, CssProvider,
    DropDown, Label, Orientation, Scale, ScrolledWindow, SpinButton, Stack, StackSwitcher,
    StringList,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const APP_ID: &str = "dev.faust.hdt-rs";

const CSS: &str = r#"
window.overlay-win {
    background-color: transparent;
}
.hud-card {
    background-color: rgba(16, 18, 26, 0.88);
    border: 1px solid rgba(120, 140, 180, 0.30);
    border-radius: 10px;
    padding: 10px 12px;
    color: #e6ebf5;
    font-family: "JetBrains Mono", "Inter", monospace;
}
.hud-title {
    font-weight: 700;
    font-size: 13px;
    color: #f3f6fc;
}
.hud-muted {
    font-size: 11px;
    color: #93a1b8;
}
.phase-pill {
    background-color: rgba(99, 102, 241, 0.28);
    border: 1px solid rgba(129, 140, 248, 0.45);
    border-radius: 6px;
    padding: 1px 6px;
    font-size: 11px;
    font-weight: 700;
    color: #c7d2fe;
}
.phase-combat {
    background-color: rgba(239, 68, 68, 0.28);
    border-color: rgba(248, 113, 113, 0.55);
    color: #fecaca;
}
.phase-recruit {
    background-color: rgba(16, 185, 129, 0.24);
    border-color: rgba(52, 211, 153, 0.50);
    color: #a7f3d0;
}
.odds-win { color: #34d399; font-weight: 700; font-size: 13px; }
.odds-tie { color: #fbbf24; font-weight: 700; font-size: 13px; }
.odds-loss { color: #f87171; font-weight: 700; font-size: 13px; }
.section-hdr {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: #7c8aa5;
    margin-top: 6px;
    margin-bottom: 2px;
}
.minion-row {
    background-color: rgba(30, 35, 50, 0.72);
    border-radius: 5px;
    padding: 3px 6px;
    margin-bottom: 2px;
    font-size: 11px;
}
.tier-badge {
    background-color: rgba(245, 158, 11, 0.25);
    color: #fde68a;
    border-radius: 4px;
    padding: 0px 4px;
    font-size: 10px;
    font-weight: 700;
}
.kw-badge {
    color: #93c5fd;
    font-size: 10px;
    font-weight: 600;
}
.lobby-row {
    padding: 2px 5px;
    border-radius: 4px;
    font-size: 11px;
}
.lobby-local {
    background-color: rgba(59, 130, 246, 0.22);
}
.lobby-next {
    background-color: rgba(239, 68, 68, 0.22);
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

fn apply_overlay_position(win: &ApplicationWindow, pos: OverlayPosition) {
    let (top, bottom, left, right) = match pos {
        OverlayPosition::TopRight => (true, false, false, true),
        OverlayPosition::TopLeft => (true, false, true, false),
        OverlayPosition::BottomRight => (false, true, false, true),
        OverlayPosition::BottomLeft => (false, true, true, false),
    };
    win.set_anchor(Edge::Top, top);
    win.set_anchor(Edge::Bottom, bottom);
    win.set_anchor(Edge::Left, left);
    win.set_anchor(Edge::Right, right);
    win.set_margin(Edge::Top, 16);
    win.set_margin(Edge::Bottom, 16);
    win.set_margin(Edge::Left, 16);
    win.set_margin(Edge::Right, 16);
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

fn build_windows(app: &Application, state: Rc<RefCell<SharedAppState>>) {
    let (init_pos, init_opacity, init_ct, init_log_cfg_status, init_cards_info) = {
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
            st.config.overlay_position,
            st.config.overlay_opacity,
            st.config.click_through,
            cfg_status,
            cards_info,
        )
    };

    // --- 1. Wayland Layer-Shell HUD Overlay ---
    let overlay_win = ApplicationWindow::builder()
        .application(app)
        .title("hdt-rs Overlay")
        .default_width(275)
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
        apply_overlay_position(&overlay_win, init_pos);
    }

    let hud_card = GtkBox::new(Orientation::Vertical, 4);
    hud_card.add_css_class("hud-card");
    overlay_win.set_child(Some(&hud_card));

    let hdr_row = GtkBox::new(Orientation::Horizontal, 6);
    let title_lbl = Label::new(Some("hdt-rs"));
    title_lbl.add_css_class("hud-title");
    title_lbl.set_halign(Align::Start);
    title_lbl.set_hexpand(true);
    let phase_lbl = Label::new(Some("Menu"));
    phase_lbl.add_css_class("phase-pill");
    hdr_row.append(&title_lbl);
    hdr_row.append(&phase_lbl);
    hud_card.append(&hdr_row);

    let sub_hdr_lbl = Label::new(Some("Waiting for Battlegrounds match..."));
    sub_hdr_lbl.add_css_class("hud-muted");
    sub_hdr_lbl.set_halign(Align::Start);
    hud_card.append(&sub_hdr_lbl);

    // Combat Odds row
    let odds_box = GtkBox::new(Orientation::Vertical, 2);
    let odds_hdr = Label::new(Some("COMBAT ODDS"));
    odds_hdr.add_css_class("section-hdr");
    odds_hdr.set_halign(Align::Start);
    let odds_vals_row = GtkBox::new(Orientation::Horizontal, 8);
    let win_lbl = Label::new(Some("W —"));
    win_lbl.add_css_class("odds-win");
    let tie_lbl = Label::new(Some("T —"));
    tie_lbl.add_css_class("odds-tie");
    let loss_lbl = Label::new(Some("L —"));
    loss_lbl.add_css_class("odds-loss");
    odds_vals_row.append(&win_lbl);
    odds_vals_row.append(&tie_lbl);
    odds_vals_row.append(&loss_lbl);
    let odds_meta_lbl = Label::new(Some(""));
    odds_meta_lbl.add_css_class("hud-muted");
    odds_meta_lbl.set_halign(Align::Start);
    odds_box.append(&odds_hdr);
    odds_box.append(&odds_vals_row);
    odds_box.append(&odds_meta_lbl);
    hud_card.append(&odds_box);

    // Opponent Board section
    let opp_hdr_lbl = Label::new(Some("OPPONENT BOARD"));
    opp_hdr_lbl.add_css_class("section-hdr");
    opp_hdr_lbl.set_halign(Align::Start);
    hud_card.append(&opp_hdr_lbl);
    let opp_board_box = GtkBox::new(Orientation::Vertical, 2);
    hud_card.append(&opp_board_box);

    // Lobby section
    let lobby_hdr_lbl = Label::new(Some("LOBBY"));
    lobby_hdr_lbl.add_css_class("section-hdr");
    lobby_hdr_lbl.set_halign(Align::Start);
    hud_card.append(&lobby_hdr_lbl);
    let lobby_box = GtkBox::new(Orientation::Vertical, 1);
    hud_card.append(&lobby_box);

    let footer_lbl = Label::new(Some("No log attached"));
    footer_lbl.add_css_class("hud-muted");
    footer_lbl.set_halign(Align::Start);
    footer_lbl.set_margin_top(4);
    hud_card.append(&footer_lbl);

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
        .default_width(560)
        .default_height(520)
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
    let settings_box = GtkBox::new(Orientation::Vertical, 10);
    settings_box.set_margin_top(8);
    settings_scroll.set_child(Some(&settings_box));

    let show_overlay_cb = CheckButton::with_label("Show Layer-Shell Overlay");
    show_overlay_cb.set_active(true);
    let ct_cb = CheckButton::with_label("Click-through Overlay (pass clicks to Hearthstone)");
    ct_cb.set_active(init_ct);
    let show_lobby_cb = CheckButton::with_label("Show Lobby list in Overlay");
    show_lobby_cb.set_active(state.borrow().config.show_lobby_in_overlay);

    let pos_row = GtkBox::new(Orientation::Horizontal, 8);
    pos_row.append(&Label::new(Some("Overlay corner:")));
    let pos_list = StringList::new(&["Top Right", "Top Left", "Bottom Right", "Bottom Left"]);
    let pos_dd = DropDown::new(Some(pos_list), None::<gtk4::Expression>);
    pos_dd.set_selected(match init_pos {
        OverlayPosition::TopRight => 0,
        OverlayPosition::TopLeft => 1,
        OverlayPosition::BottomRight => 2,
        OverlayPosition::BottomLeft => 3,
    });
    pos_row.append(&pos_dd);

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
    settings_box.append(&ct_cb);
    settings_box.append(&show_lobby_cb);
    settings_box.append(&pos_row);
    settings_box.append(&opacity_row);
    settings_box.append(&sim_row);
    settings_box.append(&btn_row);
    settings_box.append(&diag_lbl);
    settings_box.append(&action_status_lbl);
    stack.add_titled(&settings_scroll, Some("settings"), "Settings");

    panel_win.present();

    // --- Wire Settings signals ---
    {
        let ov = overlay_win.clone();
        show_overlay_cb.connect_toggled(move |cb| {
            ov.set_visible(cb.is_active());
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
        let ov = overlay_win.clone();
        let st = Rc::clone(&state);
        pos_dd.connect_selected_notify(move |dd| {
            let pos = match dd.selected() {
                1 => OverlayPosition::TopLeft,
                2 => OverlayPosition::BottomRight,
                3 => OverlayPosition::BottomLeft,
                _ => OverlayPosition::TopRight,
            };
            if gtk4_layer_shell::is_supported() {
                apply_overlay_position(&ov, pos);
            }
            let mut s = st.borrow_mut();
            s.config.overlay_position = pos;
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

        let (changed, snap, show_lobby) = {
            let mut s = state.borrow_mut();
            let SharedAppState {
                tailer,
                tracker,
                db,
                history,
                config,
                last_snapshot,
            } = &mut *s;
            let did_change = tailer.poll(tracker, db, history);
            if did_change || tick_count == 1 {
                *last_snapshot = tracker.snapshot(db);
            }
            (
                did_change || tick_count == 1,
                last_snapshot.clone(),
                config.show_lobby_in_overlay,
            )
        };

        if changed {
            // Update overlay HUD
            phase_lbl.set_text(snap.phase.label());
            phase_lbl.remove_css_class("phase-combat");
            phase_lbl.remove_css_class("phase-recruit");
            match snap.phase {
                BgPhase::Combat => phase_lbl.add_css_class("phase-combat"),
                BgPhase::Recruit => phase_lbl.add_css_class("phase-recruit"),
                _ => {}
            }

            if snap.is_battlegrounds && snap.turn > 0 {
                let mode = if snap.is_duos { "Duos" } else { "BG" };
                sub_hdr_lbl.set_text(&format!(
                    "{mode} T{} · Tier {} · {} (+{}) HP",
                    snap.turn, snap.local_tech_level, snap.local_hp, snap.local_armor
                ));
            } else {
                sub_hdr_lbl.set_text(&snap.status_message);
            }

            if let Some(ref odds) = snap.last_combat_odds {
                win_lbl.set_text(&format!("W {:.1}%", odds.win_pct()));
                tie_lbl.set_text(&format!("T {:.1}%", odds.tie_pct()));
                loss_lbl.set_text(&format!("L {:.1}%", odds.loss_pct()));
                let mut meta = format!("Avg {:+.1} dmg", odds.avg_damage());
                if odds.lethal_for > 0 {
                    meta.push_str(&format!(" · Lethal {:.0}%", odds.lethal_for_pct()));
                }
                if odds.lethal_against > 0 {
                    meta.push_str(&format!(" · Die {:.0}%", odds.lethal_against_pct()));
                }
                odds_meta_lbl.set_text(&meta);
            } else {
                win_lbl.set_text("W —");
                tie_lbl.set_text("T —");
                loss_lbl.set_text("L —");
                odds_meta_lbl.set_text("No combat simulated yet");
            }

            // Opponent board
            clear_children(&opp_board_box);
            let opp_title = if !snap.next_opponent_name.is_empty() {
                match snap.last_opponent_seen_turn {
                    Some(t) => format!("OPP: {} (T{t})", snap.next_opponent_name),
                    None => format!("OPP: {}", snap.next_opponent_name),
                }
            } else {
                "OPPONENT BOARD".to_string()
            };
            opp_hdr_lbl.set_text(&opp_title);
            if snap.current_opponent_board.is_empty() {
                let empty = Label::new(Some("—"));
                empty.add_css_class("hud-muted");
                empty.set_halign(Align::Start);
                opp_board_box.append(&empty);
            } else {
                for m in &snap.current_opponent_board {
                    opp_board_box.append(&make_minion_row(m));
                }
            }

            // Lobby
            lobby_hdr_lbl.set_visible(show_lobby);
            lobby_box.set_visible(show_lobby);
            clear_children(&lobby_box);
            if show_lobby {
                for p in &snap.lobby {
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
                    let name = Label::new(Some(&format!(
                        "{}. {}",
                        p.leaderboard_place,
                        truncate(&p.name, 16)
                    )));
                    name.set_hexpand(true);
                    name.set_halign(Align::Start);
                    let tier = Label::new(Some(&format!("T{}", p.tech_level)));
                    tier.add_css_class("tier-badge");
                    let hp = Label::new(Some(&format!("{}", p.total_hp())));
                    row.append(&name);
                    row.append(&tier);
                    row.append(&hp);
                    lobby_box.append(&row);
                }
            }

            footer_lbl.set_text(&format!(
                "{} · {} ev",
                if snap.active_log_session.is_empty() {
                    "no log"
                } else {
                    &snap.active_log_session
                },
                snap.lines_parsed
            ));

            // Update Live tab
            live_status_lbl.set_text(&format!(
                "Scene: {} | Phase: {} | Turn: {} | Hero: {} ({}+{} HP, T{}) | {}",
                snap.scene_mode,
                snap.phase.label(),
                snap.turn,
                snap.local_hero_name,
                snap.local_hp,
                snap.local_armor,
                snap.local_tech_level,
                snap.status_message
            ));
            let mut board_text = String::new();
            board_text.push_str("Your board:\n");
            for m in &snap.current_friendly_board {
                board_text.push_str(&format!(
                    "  [T{}] {} {}/{} {}\n",
                    m.tech_level,
                    m.name,
                    m.atk,
                    m.health,
                    m.badges()
                ));
            }
            if snap.current_friendly_board.is_empty() {
                board_text.push_str("  (empty)\n");
            }
            board_text.push_str("\nOpponent board:\n");
            for m in &snap.current_opponent_board {
                board_text.push_str(&format!(
                    "  [T{}] {} {}/{} {}\n",
                    m.tech_level,
                    m.name,
                    m.atk,
                    m.health,
                    m.badges()
                ));
            }
            if snap.current_opponent_board.is_empty() {
                board_text.push_str("  (empty)\n");
            }
            live_boards_lbl.set_text(&board_text);

            clear_children(&live_lobby_box);
            for p in &snap.lobby {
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

            if snap.phase == BgPhase::GameOver {
                render_history(&state.borrow().history, &hist_summary_lbl, &hist_list_box);
            }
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
