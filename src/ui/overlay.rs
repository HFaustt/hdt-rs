use crate::card_defs::ALL_EFFECT_FILTERS;
use gtk4::cairo;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, DrawingArea, FlowBox, Grid,
    Label, Orientation, Overlay, PolicyType, Revealer, RevealerTransitionType, ScrolledWindow,
    SelectionMode,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use std::rc::Rc;

pub struct OverlayHud {
    pub win: ApplicationWindow,
    pub odds_banner: GtkBox,
    pub odds_prefix_lbl: Label,
    pub win_lbl: Label,
    pub tie_lbl: Label,
    pub loss_lbl: Label,
    pub odds_meta_lbl: Label,
    pub odds_detail_row: GtkBox,
    pub odds_avg_pill: Label,
    pub odds_kill_pill: Label,
    pub odds_die_pill: Label,
    pub odds_range_pill: Label,
    pub odds_engine_pill: Label,
    pub odds_bar: DrawingArea,
    pub odds_ratios: Rc<RefCell<(f64, f64, f64)>>,
    pub top_right_bar: GtkBox,
    pub turn_lbl: Label,
    pub phase_lbl: Label,
    pub pool_chip_btn: Button,
    pub comps_chip_btn: Button,
    pub gear_chip: Button,
    pub portrait_col: GtkBox,
    pub hover_popup: GtkBox,
    pub browser_card: GtkBox,
    pub browser_hdr_lbl: Label,
    pub browser_hint_lbl: Label,
    pub browser_close_btn: Button,
    pub ov_pool_content: GtkBox,
    pub ov_tribes_box: GtkBox,
    pub ov_tier_buttons: Vec<(Option<u8>, Button)>,
    pub ov_effect_btn: Button,
    pub ov_effect_revealer: Revealer,
    pub ov_effect_buttons: Vec<(Option<String>, Button)>,
    pub ov_browser_grid: FlowBox,
    pub ov_comps_content: GtkBox,
    pub ov_comps_hdr_lbl: Label,
    pub ov_comps_back_btn: Button,
    pub ov_comps_pool_btn: Button,
    pub ov_comps_all_btn: Button,
    pub ov_comps_list_box: GtkBox,
    pub ov_comps_detail_box: GtkBox,
    pub opp_card: GtkBox,
    pub opp_hdr_lbl: Label,
    pub opp_board_box: GtkBox,
    pub session_card: GtkBox,
    pub session_stats_lbl: Label,
    pub session_tribes_in_box: GtkBox,
    pub session_tribes_out_box: GtkBox,
    pub session_games_box: GtkBox,
    pub friendly_pill: Label,
    pub hero_select_box: GtkBox,
    pub hero_select_hdr_lbl: Label,
    pub hero_select_cards_row: GtkBox,
    pub buff_bar: GtkBox,
    pub spell_pill: Label,
    pub gold_pill: Label,
    pub gem_pill: Label,
    pub undead_pill: Label,
    pub refresh_pill: Label,
    pub buff_popup: GtkBox,
    last_input_region: RefCell<Option<(usize, bool, Vec<(i32, i32, i32, i32)>)>>,
}

impl OverlayHud {
    pub fn build(app: &Application) -> Self {
        let win = ApplicationWindow::builder()
            .application(app)
            .title("hdt-rs Overlay")
            .decorated(false)
            .build();
        win.add_css_class("overlay-win");

        if gtk4_layer_shell::is_supported() {
            win.init_layer_shell();
            win.set_namespace(Some("hdt-rs-overlay"));
            win.set_layer(Layer::Overlay);
            win.set_keyboard_mode(KeyboardMode::None);
            win.set_exclusive_zone(-1);
            win.set_anchor(Edge::Top, true);
            win.set_anchor(Edge::Bottom, true);
            win.set_anchor(Edge::Left, true);
            win.set_anchor(Edge::Right, true);
        }

        let hud_overlay = Overlay::new();
        let transparent_bg = GtkBox::new(Orientation::Vertical, 0);
        transparent_bg.set_hexpand(true);
        transparent_bg.set_vexpand(true);
        hud_overlay.set_child(Some(&transparent_bg));
        win.set_child(Some(&hud_overlay));

        // --- ZONE 1: TOP-CENTER — Detailed Bob's Buddy Odds Banner ---
        let odds_banner = GtkBox::new(Orientation::Vertical, 4);
        odds_banner.add_css_class("hud-odds-banner");
        odds_banner.set_halign(Align::Center);
        odds_banner.set_valign(Align::Start);
        odds_banner.set_margin_top(10);
        odds_banner.set_size_request(420, -1);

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

        let odds_detail_row = GtkBox::new(Orientation::Horizontal, 6);
        odds_detail_row.set_halign(Align::Center);
        let odds_avg_pill = Label::new(Some("Avg —"));
        odds_avg_pill.add_css_class("odds-stat-pill");
        let odds_kill_pill = Label::new(Some("Kill 0.0%"));
        odds_kill_pill.add_css_class("odds-stat-pill");
        odds_kill_pill.set_tooltip_text(Some("Chance you deal lethal damage to your opponent"));
        let odds_die_pill = Label::new(Some("Die 0.0%"));
        odds_die_pill.add_css_class("odds-stat-pill");
        odds_die_pill.set_tooltip_text(Some("Chance your opponent deals lethal damage to you"));
        let odds_range_pill = Label::new(Some("Dmg —"));
        odds_range_pill.add_css_class("odds-stat-pill");
        odds_range_pill.set_tooltip_text(Some("Max damage range (taken .. dealt)"));
        let odds_engine_pill = Label::new(Some("BB"));
        odds_engine_pill.add_css_class("odds-stat-pill");
        odds_engine_pill.add_css_class("odds-engine-pill");
        odds_detail_row.append(&odds_avg_pill);
        odds_detail_row.append(&odds_kill_pill);
        odds_detail_row.append(&odds_die_pill);
        odds_detail_row.append(&odds_range_pill);
        odds_detail_row.append(&odds_engine_pill);

        let odds_ratios: Rc<RefCell<(f64, f64, f64)>> = Rc::new(RefCell::new((0.0, 0.0, 0.0)));
        let odds_bar = DrawingArea::new();
        odds_bar.set_content_height(7);
        odds_bar.set_hexpand(true);
        {
            let ratios = Rc::clone(&odds_ratios);
            odds_bar.set_draw_func(move |_area, cr, w, h| {
                let wf = w as f64;
                let hf = h as f64;
                let r = hf / 2.0;
                let deg = std::f64::consts::PI / 180.0;
                cr.new_sub_path();
                cr.arc(wf - r, r, r, -90.0 * deg, 0.0);
                cr.arc(wf - r, hf - r, r, 0.0, 90.0 * deg);
                cr.arc(r, hf - r, r, 90.0 * deg, 180.0 * deg);
                cr.arc(r, r, r, 180.0 * deg, 270.0 * deg);
                cr.close_path();
                cr.clip();

                let (win_r, tie_r, loss_r) = *ratios.borrow();
                let sum = win_r + tie_r + loss_r;
                cr.set_source_rgba(0.20, 0.25, 0.35, 0.60);
                cr.rectangle(0.0, 0.0, wf, hf);
                let _ = cr.fill();
                if sum > 0.0 {
                    let w_win = wf * (win_r / sum);
                    let w_tie = wf * (tie_r / sum);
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
        odds_banner.append(&odds_detail_row);
        hud_overlay.add_overlay(&odds_banner);

        // --- ZONE 2: TOP-RIGHT — Unified Compact Status Pill ---
        let top_right_bar = GtkBox::new(Orientation::Horizontal, 7);
        top_right_bar.add_css_class("hud-bar");
        top_right_bar.set_halign(Align::End);
        top_right_bar.set_valign(Align::Start);
        top_right_bar.set_margin_top(10);
        top_right_bar.set_margin_end(12);

        let turn_lbl = Label::new(Some("hdt-rs"));
        turn_lbl.add_css_class("hud-title");
        turn_lbl.add_css_class("tabular-nums");
        let phase_lbl = Label::new(Some("Menu"));
        phase_lbl.add_css_class("phase-pill");

        let pool_chip_btn = Button::with_label("POOL ▾");
        pool_chip_btn.add_css_class("hud-chip-btn");
        pool_chip_btn.set_focus_on_click(false);
        pool_chip_btn.set_can_focus(false);
        pool_chip_btn.set_tooltip_text(Some("Toggle Battlegrounds Minion Pool drawer"));

        let comps_chip_btn = Button::with_label("COMPS ▾");
        comps_chip_btn.add_css_class("hud-chip-btn");
        comps_chip_btn.set_focus_on_click(false);
        comps_chip_btn.set_can_focus(false);
        comps_chip_btn.set_tooltip_text(Some("Toggle live Meta Comps tier list for this lobby"));

        let gear_chip = Button::with_label("⚙");
        gear_chip.add_css_class("hud-chip-btn");
        gear_chip.set_focus_on_click(false);
        gear_chip.set_can_focus(false);
        gear_chip.set_tooltip_text(Some("Open hdt-rs Control Panel & Settings"));

        top_right_bar.append(&turn_lbl);
        top_right_bar.append(&phase_lbl);
        top_right_bar.append(&pool_chip_btn);
        top_right_bar.append(&comps_chip_btn);
        top_right_bar.append(&gear_chip);
        hud_overlay.add_overlay(&top_right_bar);

        // --- ZONE 3: LEFT EDGE — Hover Strip to the Left of Hearthstone's 8 Portraits ---
        let portrait_col = GtkBox::new(Orientation::Vertical, 0);
        portrait_col.add_css_class("portrait-col");
        portrait_col.set_homogeneous(true);
        portrait_col.set_halign(Align::Start);
        portrait_col.set_valign(Align::Start);
        portrait_col.set_margin_start(9);
        portrait_col.set_margin_top(140);
        portrait_col.set_size_request(100, 669);
        hud_overlay.add_overlay(&portrait_col);

        // --- ZONE 3B: HOVER POPUP — Y-aligned Last-Seen Board Cards (right of portraits) ---
        let hover_popup = GtkBox::new(Orientation::Vertical, 6);
        hover_popup.add_css_class("hover-popup");
        hover_popup.set_halign(Align::Start);
        hover_popup.set_valign(Align::Start);
        hover_popup.set_margin_start(243);
        hover_popup.set_margin_top(168);
        hover_popup.set_visible(false);
        hud_overlay.add_overlay(&hover_popup);

        // --- ZONE 4: RIGHT EDGE — Visual Card Pool Drawer ---
        let browser_card = GtkBox::new(Orientation::Vertical, 6);
        browser_card.add_css_class("hud-panel");
        browser_card.set_halign(Align::End);
        browser_card.set_valign(Align::Center);
        browser_card.set_margin_end(12);
        browser_card.set_margin_top(26);
        browser_card.set_size_request(304, 576);
        browser_card.set_visible(false);

        let ov_browser_hdr_row = GtkBox::new(Orientation::Horizontal, 6);
        let browser_hdr_lbl = Label::new(Some("MINION POOL"));
        browser_hdr_lbl.add_css_class("section-hdr");
        browser_hdr_lbl.set_hexpand(true);
        browser_hdr_lbl.set_halign(Align::Start);
        let browser_hint_lbl = Label::new(Some("click to pin"));
        browser_hint_lbl.add_css_class("hud-muted");
        let browser_close_btn = Button::with_label("×");
        browser_close_btn.add_css_class("hud-close-btn");
        browser_close_btn.set_focus_on_click(false);
        browser_close_btn.set_can_focus(false);
        browser_close_btn.set_tooltip_text(Some("Close drawer"));
        ov_browser_hdr_row.append(&browser_hdr_lbl);
        ov_browser_hdr_row.append(&browser_hint_lbl);
        ov_browser_hdr_row.append(&browser_close_btn);
        browser_card.append(&ov_browser_hdr_row);

        let ov_pool_content = GtkBox::new(Orientation::Vertical, 6);
        ov_pool_content.set_vexpand(true);

        // Interactive tribe chips (populated dynamically from active lobby tribes)
        let ov_tribes_scroll = ScrolledWindow::new();
        ov_tribes_scroll.set_policy(PolicyType::Automatic, PolicyType::Never);
        ov_tribes_scroll.set_vexpand(false);
        let ov_tribes_box = GtkBox::new(Orientation::Horizontal, 3);
        ov_tribes_scroll.set_child(Some(&ov_tribes_box));
        ov_pool_content.append(&ov_tribes_scroll);

        // Tier filter pills (All, T1..T7 — T7 shown when enabled)
        let ov_tier_row = GtkBox::new(Orientation::Horizontal, 3);
        let mut ov_tier_buttons = Vec::new();
        for t in [
            None,
            Some(1u8),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
            Some(7),
        ] {
            let lbl = match t {
                None => "All".to_string(),
                Some(n) => format!("T{n}"),
            };
            let b = Button::with_label(&lbl);
            b.add_css_class("tier-pill-btn");
            b.set_focus_on_click(false);
            b.set_can_focus(false);
            if t.is_none() {
                b.add_css_class("tier-pill-active");
            }
            ov_tier_row.append(&b);
            ov_tier_buttons.push((t, b));
        }
        ov_pool_content.append(&ov_tier_row);

        // In-surface effect select dropdown (smooth vertical Revealer menu — zero Wayland xdg_popup quirks!)
        let ov_effect_btn = Button::with_label("Effect: All Effects ▾");
        ov_effect_btn.add_css_class("effect-select-btn");
        ov_effect_btn.set_focus_on_click(false);
        ov_effect_btn.set_can_focus(false);
        ov_effect_btn.set_hexpand(true);
        ov_effect_btn.set_tooltip_text(Some("Filter minions by keyword or effect"));
        ov_pool_content.append(&ov_effect_btn);

        let ov_effect_revealer = Revealer::new();
        ov_effect_revealer.set_transition_type(RevealerTransitionType::SlideDown);
        ov_effect_revealer.set_transition_duration(140);
        ov_effect_revealer.set_reveal_child(false);

        let ov_effect_menu = Grid::new();
        ov_effect_menu.add_css_class("effect-select-menu");
        ov_effect_menu.set_column_spacing(3);
        ov_effect_menu.set_row_spacing(2);
        ov_effect_menu.set_column_homogeneous(true);

        let mut ov_effect_buttons = Vec::new();
        for (idx, &eff) in ALL_EFFECT_FILTERS.iter().enumerate() {
            let b = Button::with_label(eff);
            b.add_css_class("effect-option-btn");
            b.set_focus_on_click(false);
            b.set_can_focus(false);
            if idx == 0 {
                b.add_css_class("effect-option-active");
            }
            if idx == 0 {
                ov_effect_menu.attach(&b, 0, 0, 2, 1);
            } else {
                let zero = (idx - 1) as i32;
                ov_effect_menu.attach(&b, zero % 2, 1 + (zero / 2), 1, 1);
            }
            let key = if idx == 0 {
                None
            } else {
                Some(eff.to_string())
            };
            ov_effect_buttons.push((key, b));
        }
        ov_effect_revealer.set_child(Some(&ov_effect_menu));
        ov_pool_content.append(&ov_effect_revealer);

        {
            let rev = ov_effect_revealer.clone();
            let btn = ov_effect_btn.clone();
            ov_effect_btn.connect_clicked(move |_| {
                let next = !rev.reveals_child();
                rev.set_reveal_child(next);
                if let Some(cur) = btn.label() {
                    let base = cur.trim_end_matches(['▾', '▴', ' ']);
                    btn.set_label(&format!("{base} {}", if next { "▴" } else { "▾" }));
                }
            });
        }

        let ov_browser_scroll = ScrolledWindow::new();
        ov_browser_scroll.set_vexpand(true);
        let ov_browser_grid = FlowBox::new();
        ov_browser_grid.set_valign(Align::Start);
        ov_browser_grid.set_max_children_per_line(2);
        ov_browser_grid.set_min_children_per_line(2);
        ov_browser_grid.set_column_spacing(6);
        ov_browser_grid.set_row_spacing(6);
        ov_browser_grid.set_selection_mode(SelectionMode::None);
        ov_browser_grid.set_homogeneous(true);
        ov_browser_scroll.set_child(Some(&ov_browser_grid));
        ov_pool_content.append(&ov_browser_scroll);
        browser_card.append(&ov_pool_content);

        // Comps drawer view (shares browser_card so zero extra clutter!)
        let ov_comps_content = GtkBox::new(Orientation::Vertical, 6);
        ov_comps_content.set_vexpand(true);
        ov_comps_content.set_visible(false);

        let ov_comps_sub_row = GtkBox::new(Orientation::Horizontal, 4);
        let ov_comps_back_btn = Button::with_label("← Comps");
        ov_comps_back_btn.add_css_class("filter-chip");
        ov_comps_back_btn.set_focus_on_click(false);
        ov_comps_back_btn.set_can_focus(false);
        ov_comps_back_btn.set_visible(false);
        let ov_comps_hdr_lbl = Label::new(Some("Loading meta comps…"));
        ov_comps_hdr_lbl.add_css_class("hud-muted");
        ov_comps_hdr_lbl.set_halign(Align::Start);
        ov_comps_hdr_lbl.set_hexpand(true);
        let ov_comps_pool_btn = Button::with_label("Pool");
        ov_comps_pool_btn.add_css_class("filter-chip");
        ov_comps_pool_btn.add_css_class("filter-chip-active");
        ov_comps_pool_btn.set_focus_on_click(false);
        ov_comps_pool_btn.set_can_focus(false);
        ov_comps_pool_btn.set_tooltip_text(Some("Show only comps playable in the current lobby pool"));
        let ov_comps_all_btn = Button::with_label("All");
        ov_comps_all_btn.add_css_class("filter-chip");
        ov_comps_all_btn.set_focus_on_click(false);
        ov_comps_all_btn.set_can_focus(false);
        ov_comps_all_btn.set_tooltip_text(Some("Show all meta comps"));
        ov_comps_sub_row.append(&ov_comps_back_btn);
        ov_comps_sub_row.append(&ov_comps_hdr_lbl);
        ov_comps_sub_row.append(&ov_comps_pool_btn);
        ov_comps_sub_row.append(&ov_comps_all_btn);
        ov_comps_content.append(&ov_comps_sub_row);

        let ov_comps_scroll = ScrolledWindow::new();
        ov_comps_scroll.set_vexpand(true);
        let ov_comps_inner = GtkBox::new(Orientation::Vertical, 5);
        let ov_comps_list_box = GtkBox::new(Orientation::Vertical, 5);
        let ov_comps_detail_box = GtkBox::new(Orientation::Vertical, 6);
        ov_comps_detail_box.set_visible(false);
        ov_comps_inner.append(&ov_comps_list_box);
        ov_comps_inner.append(&ov_comps_detail_box);
        ov_comps_scroll.set_child(Some(&ov_comps_inner));
        ov_comps_content.append(&ov_comps_scroll);
        browser_card.append(&ov_comps_content);

        hud_overlay.add_overlay(&browser_card);

        // --- Compact Opponent Last-Seen Board (when Pool drawer is closed) ---
        let opp_card = GtkBox::new(Orientation::Vertical, 3);
        opp_card.add_css_class("hud-panel");
        opp_card.set_halign(Align::End);
        opp_card.set_valign(Align::Center);
        opp_card.set_margin_end(12);
        opp_card.set_size_request(242, -1);
        let opp_hdr_lbl = Label::new(Some("OPPONENT BOARD"));
        opp_hdr_lbl.add_css_class("section-hdr");
        opp_hdr_lbl.set_halign(Align::Start);
        let opp_board_box = GtkBox::new(Orientation::Vertical, 2);
        opp_card.append(&opp_hdr_lbl);
        opp_card.append(&opp_board_box);
        hud_overlay.add_overlay(&opp_card);

        // --- Session Recap Card (between games by default) ---
        let session_card = GtkBox::new(Orientation::Vertical, 5);
        session_card.add_css_class("hud-panel");
        session_card.set_halign(Align::Start);
        session_card.set_valign(Align::Start);
        session_card.set_margin_top(14);
        session_card.set_margin_start(14);
        session_card.set_size_request(260, -1);
        let session_hdr_lbl = Label::new(Some("SESSION RECAP"));
        session_hdr_lbl.add_css_class("section-hdr");
        session_hdr_lbl.set_halign(Align::Start);
        let session_stats_lbl = Label::new(Some(""));
        session_stats_lbl.add_css_class("hud-muted");
        session_stats_lbl.add_css_class("tabular-nums");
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

        // --- Bottom-Left Warband Power Pill ---
        let friendly_pill = Label::new(Some(""));
        friendly_pill.add_css_class("hud-bar");
        friendly_pill.add_css_class("tabular-nums");
        friendly_pill.set_halign(Align::Start);
        friendly_pill.set_valign(Align::End);
        friendly_pill.set_margin_bottom(10);
        friendly_pill.set_margin_start(12);
        hud_overlay.add_overlay(&friendly_pill);

        // --- ZONE 5: HERO SELECT (Mulligan) Tier & Pick-Rate Strip ---
        // Header pill lives cleanly at top-center (above "Choose a Hero" & lobby tribes line!)
        let hero_select_hdr_lbl = Label::new(Some("HERO SELECT"));
        hero_select_hdr_lbl.add_css_class("hud-bar");
        hero_select_hdr_lbl.add_css_class("tabular-nums");
        hero_select_hdr_lbl.set_halign(Align::Center);
        hero_select_hdr_lbl.set_valign(Align::Start);
        hero_select_hdr_lbl.set_margin_top(12);
        hero_select_hdr_lbl.set_visible(false);
        hud_overlay.add_overlay(&hero_select_hdr_lbl);

        // Stat cards row sits cleanly BELOW Hearthstone's tribe list, centered over each portrait
        let hero_select_box = GtkBox::new(Orientation::Vertical, 0);
        hero_select_box.set_halign(Align::Center);
        hero_select_box.set_valign(Align::Start);
        hero_select_box.set_margin_top(197);
        hero_select_box.set_visible(false);

        let hero_select_cards_row = GtkBox::new(Orientation::Horizontal, 88);
        hero_select_cards_row.set_halign(Align::Center);

        hero_select_box.append(&hero_select_cards_row);
        hud_overlay.add_overlay(&hero_select_box);

        // --- ZONE 6: Next to Hero Power (slightly above it, like original HDT) ---
        let buff_bar = GtkBox::new(Orientation::Horizontal, 5);
        buff_bar.add_css_class("buff-bar");
        buff_bar.set_halign(Align::Start);
        buff_bar.set_valign(Align::Start);
        buff_bar.set_margin_top(653);
        buff_bar.set_margin_start(1038);
        buff_bar.set_visible(false);

        let spell_pill = Label::new(Some("✦ +0/+0"));
        spell_pill.add_css_class("buff-pill");
        spell_pill.set_tooltip_text(Some("Tavern Spell buff (hover/click to see minions)"));

        let gold_pill = Label::new(Some("● +0g"));
        gold_pill.add_css_class("buff-pill");
        gold_pill.set_tooltip_text(Some("Extra Gold next turn (hover/click to see minions)"));

        let gem_pill = Label::new(Some("◆ +1/+1"));
        gem_pill.add_css_class("buff-pill");
        gem_pill.set_tooltip_text(Some("Blood Gem value (hover/click to see minions)"));
        gem_pill.set_visible(false);

        let undead_pill = Label::new(Some("☠ +0"));
        undead_pill.add_css_class("buff-pill");
        undead_pill.set_tooltip_text(Some("Undead Attack buff this game (hover/click to see minions)"));
        undead_pill.set_visible(false);

        let refresh_pill = Label::new(Some("↻ 0"));
        refresh_pill.add_css_class("buff-pill");
        refresh_pill.set_tooltip_text(Some("Free Refreshes available"));
        refresh_pill.set_visible(false);

        buff_bar.append(&spell_pill);
        buff_bar.append(&gold_pill);
        buff_bar.append(&gem_pill);
        buff_bar.append(&undead_pill);
        buff_bar.append(&refresh_pill);
        hud_overlay.add_overlay(&buff_bar);

        let buff_popup = GtkBox::new(Orientation::Vertical, 6);
        buff_popup.add_css_class("buff-popup");
        buff_popup.set_halign(Align::End);
        buff_popup.set_valign(Align::End);
        buff_popup.set_margin_end(18);
        buff_popup.set_margin_bottom(320);
        buff_popup.set_visible(false);
        hud_overlay.add_overlay(&buff_popup);

        Self {
            win,
            odds_banner,
            odds_prefix_lbl,
            win_lbl,
            tie_lbl,
            loss_lbl,
            odds_meta_lbl,
            odds_detail_row,
            odds_avg_pill,
            odds_kill_pill,
            odds_die_pill,
            odds_range_pill,
            odds_engine_pill,
            odds_bar,
            odds_ratios,
            top_right_bar,
            turn_lbl,
            phase_lbl,
            pool_chip_btn,
            comps_chip_btn,
            gear_chip,
            portrait_col,
            hover_popup,
            browser_card,
            browser_hdr_lbl,
            browser_hint_lbl,
            browser_close_btn,
            ov_pool_content,
            ov_tribes_box,
            ov_tier_buttons,
            ov_effect_btn,
            ov_effect_revealer,
            ov_effect_buttons,
            ov_browser_grid,
            ov_comps_content,
            ov_comps_hdr_lbl,
            ov_comps_back_btn,
            ov_comps_pool_btn,
            ov_comps_all_btn,
            ov_comps_list_box,
            ov_comps_detail_box,
            opp_card,
            opp_hdr_lbl,
            opp_board_box,
            session_card,
            session_stats_lbl,
            session_tribes_in_box,
            session_tribes_out_box,
            session_games_box,
            friendly_pill,
            hero_select_box,
            hero_select_hdr_lbl,
            hero_select_cards_row,
            buff_bar,
            spell_pill,
            gold_pill,
            gem_pill,
            undead_pill,
            refresh_pill,
            buff_popup,
            last_input_region: RefCell::new(None),
        }
    }

    pub fn sync_tier_buttons(&self, selected: Option<u8>, include_t7: bool) {
        for (tier, btn) in &self.ov_tier_buttons {
            if *tier == Some(7) {
                btn.set_visible(include_t7);
            }
            if *tier == selected {
                btn.add_css_class("tier-pill-active");
            } else {
                btn.remove_css_class("tier-pill-active");
            }
        }
    }

    pub fn sync_effect_buttons(&self, selected: Option<&str>) {
        let open = self.ov_effect_revealer.reveals_child();
        let arrow = if open { "▴" } else { "▾" };
        match selected {
            Some(name) => {
                self.ov_effect_btn
                    .set_label(&format!("Effect: {name} {arrow}"));
                self.ov_effect_btn.add_css_class("effect-select-active");
            }
            None => {
                self.ov_effect_btn
                    .set_label(&format!("Effect: All Effects {arrow}"));
                self.ov_effect_btn.remove_css_class("effect-select-active");
            }
        }
        for (eff, btn) in &self.ov_effect_buttons {
            if eff.as_deref() == selected {
                btn.add_css_class("effect-option-active");
            } else {
                btn.remove_css_class("effect-option-active");
            }
        }
    }

    /// Updates Wayland input region only when `(surface, click_through, visible rects)` changed.
    pub fn update_input_region(&self, click_through: bool, targets: &[(&GtkBox, bool)]) {
        let Some(surface) = self.win.surface() else {
            return;
        };
        let surface_id = surface.as_ptr() as usize;
        let rects: Vec<(i32, i32, i32, i32)> = if !click_through {
            vec![(0, 0, self.win.width().max(1), self.win.height().max(1))]
        } else {
            let mut v = Vec::with_capacity(targets.len());
            for (widget, enabled) in targets {
                if *enabled && widget.is_visible() {
                    if let Some(bounds) = widget.compute_bounds(&self.win) {
                        let bw = bounds.width().ceil();
                        let bh = bounds.height().ceil();
                        if bw >= 4.0 && bh >= 4.0 {
                            v.push((
                                (bounds.x().floor() as i32 - 2).max(0),
                                (bounds.y().floor() as i32 - 2).max(0),
                                bw as i32 + 4,
                                bh as i32 + 4,
                            ));
                        }
                    }
                }
            }
            v
        };

        // Never permanently cache an empty region while waiting for initial widget layout
        let any_expected = !click_through || targets.iter().any(|(w, en)| *en && w.is_visible());
        if any_expected && rects.is_empty() {
            return;
        }

        let key = (surface_id, click_through, rects);
        if self.last_input_region.borrow().as_ref() == Some(&key) {
            return;
        }

        let region = cairo::Region::create();
        for &(x, y, w, h) in &key.2 {
            let rect = cairo::RectangleInt::new(x, y, w, h);
            let _ = region.union_rectangle(&rect);
        }
        surface.set_input_region(Some(&region));
        surface.queue_render();
        *self.last_input_region.borrow_mut() = Some(key);
    }

    pub fn invalidate_input_region(&self) {
        *self.last_input_region.borrow_mut() = None;
    }
}
