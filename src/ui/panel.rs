use crate::card_defs::ALL_EFFECT_FILTERS;
use crate::config::{AppConfig, OverlayTheme};
use crate::hero_stats::{mmr_percentile_to_index, MMR_PERCENTILES};
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, DropDown, Entry,
    FlowBox, Label, Orientation, Scale, ScrolledWindow, SelectionMode, SpinButton, Stack,
    StackSwitcher, StringList,
};

pub const TRIBE_FILTER_NAMES: &[&str] = &[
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

pub struct ControlPanel {
    pub win: ApplicationWindow,
    pub stack: Stack,
    pub header_overlay_cb: CheckButton,
    pub header_preview_cb: CheckButton,
    pub quit_btn: Button,
    // Pool tab
    pub search_entry: Entry,
    pub tier_dd: DropDown,
    pub tribe_dd: DropDown,
    pub effect_dd: DropDown,
    pub pool_count_lbl: Label,
    pub pool_grid: FlowBox,
    // Heroes tab
    pub hero_search_entry: Entry,
    pub hero_sort_dd: DropDown,
    pub hero_mmr_dd: DropDown,
    pub hero_stats_summary_lbl: Label,
    pub hero_list_box: GtkBox,
    // Comps tab
    pub comp_search_entry: Entry,
    pub comp_lobby_only_cb: CheckButton,
    pub comp_sort_dd: DropDown,
    pub comp_mmr_dd: DropDown,
    pub comp_stats_summary_lbl: Label,
    pub comp_list_box: GtkBox,
    pub comp_detail_box: GtkBox,
    // Live tab
    pub live_status_lbl: Label,
    pub live_tribes_lbl: Label,
    pub live_lobby_box: GtkBox,
    pub live_cards_box: GtkBox,
    // History tab
    pub hist_summary_lbl: Label,
    pub hist_list_box: GtkBox,
    pub hist_board_preview: GtkBox,
    // Settings tab
    pub theme_dd: DropDown,
    pub opacity_scale: Scale,
    pub only_hs_cb: CheckButton,
    pub bob_combat_cb: CheckButton,
    pub bob_shop_cb: CheckButton,
    pub hover_cb: CheckButton,
    pub hero_select_cb: CheckButton,
    pub preview_hero_select_cb: CheckButton,
    pub hero_select_y_spin: SpinButton,
    pub hero_mmr_settings_dd: DropDown,
    pub tier_tribe_cb: CheckButton,
    pub show_lobby_cb: CheckButton,
    pub browser_btn_cb: CheckButton,
    pub tier7_cb: CheckButton,
    pub show_opp_cb: CheckButton,
    pub show_friendly_cb: CheckButton,
    pub show_buff_tracker_cb: CheckButton,
    pub recap_menu_cb: CheckButton,
    pub recap_game_cb: CheckButton,
    pub ct_cb: CheckButton,
    pub delay_spin: SpinButton,
    pub sim_spin: SpinButton,
    pub col_x_spin: SpinButton,
    pub col_y_spin: SpinButton,
    pub col_w_spin: SpinButton,
    pub col_h_spin: SpinButton,
    pub reset_cal_btn: Button,
    pub fix_cfg_btn: Button,
    pub rebuild_btn: Button,
    pub fetch_btn: Button,
    pub fetch_heroes_btn: Button,
    pub fetch_comps_btn: Button,
    pub diag_lbl: Label,
    pub action_status_lbl: Label,
}

impl ControlPanel {
    pub fn build(app: &Application, cfg: &AppConfig) -> Self {
        let win = ApplicationWindow::builder()
            .application(app)
            .title("hdt-rs — Battlegrounds Companion")
            .default_width(860)
            .default_height(660)
            .hide_on_close(true)
            .build();

        let root = GtkBox::new(Orientation::Vertical, 8);
        root.set_margin_top(10);
        root.set_margin_bottom(12);
        root.set_margin_start(14);
        root.set_margin_end(14);
        win.set_child(Some(&root));

        let stack = Stack::new();
        let switcher = StackSwitcher::new();
        switcher.set_stack(Some(&stack));
        switcher.set_hexpand(true);
        switcher.set_halign(Align::Start);

        // Top action bar: Stack switcher + quick toggles + explicit Quit
        let top_bar = GtkBox::new(Orientation::Horizontal, 10);
        top_bar.append(&switcher);
        let header_overlay_cb = CheckButton::with_label("HUD");
        header_overlay_cb.set_active(true);
        header_overlay_cb.set_tooltip_text(Some("Show or hide the in-game overlay"));
        let header_preview_cb = CheckButton::with_label("Calibrate");
        header_preview_cb.set_active(false);
        header_preview_cb.set_tooltip_text(Some("Show sample overlay & portrait hitbox outlines"));
        let quit_btn = Button::with_label("Quit");
        quit_btn.add_css_class("quit-btn");
        quit_btn.set_tooltip_text(Some("Exit hdt-rs completely (closing window only hides it)"));
        top_bar.append(&header_overlay_cb);
        top_bar.append(&header_preview_cb);
        top_bar.append(&quit_btn);
        root.append(&top_bar);
        root.append(&stack);

        // --- TAB 1: Minion Pool ---
        let pool_tab = GtkBox::new(Orientation::Vertical, 8);
        pool_tab.set_margin_top(6);

        let pool_filter_row = GtkBox::new(Orientation::Horizontal, 6);
        let search_entry = Entry::new();
        search_entry.set_placeholder_text(Some("Search name or card text..."));
        search_entry.set_hexpand(true);
        let tier_dd = DropDown::new(
            Some(StringList::new(&[
                "All Tiers", "Tier 1", "Tier 2", "Tier 3", "Tier 4", "Tier 5", "Tier 6", "Tier 7",
            ])),
            None::<gtk4::Expression>,
        );
        let tribe_dd = DropDown::new(
            Some(StringList::new(TRIBE_FILTER_NAMES)),
            None::<gtk4::Expression>,
        );
        let effect_dd = DropDown::new(
            Some(StringList::new(ALL_EFFECT_FILTERS)),
            None::<gtk4::Expression>,
        );
        pool_filter_row.append(&search_entry);
        pool_filter_row.append(&tier_dd);
        pool_filter_row.append(&tribe_dd);
        pool_filter_row.append(&effect_dd);
        pool_tab.append(&pool_filter_row);

        let pool_count_lbl = Label::new(Some(""));
        pool_count_lbl.add_css_class("hud-muted");
        pool_count_lbl.set_halign(Align::Start);
        pool_tab.append(&pool_count_lbl);

        let pool_scroll = ScrolledWindow::new();
        pool_scroll.set_vexpand(true);
        let pool_grid = FlowBox::new();
        pool_grid.set_valign(Align::Start);
        pool_grid.set_max_children_per_line(6);
        pool_grid.set_min_children_per_line(3);
        pool_grid.set_column_spacing(8);
        pool_grid.set_row_spacing(8);
        pool_grid.set_selection_mode(SelectionMode::None);
        pool_grid.set_homogeneous(true);
        pool_scroll.set_child(Some(&pool_grid));
        pool_tab.append(&pool_scroll);
        stack.add_titled(&pool_tab, Some("pool"), "Minion Pool");

        // --- TAB 2: Hero Tier List ---
        let heroes_tab = GtkBox::new(Orientation::Vertical, 8);
        heroes_tab.set_margin_top(6);
        let hero_filter_row = GtkBox::new(Orientation::Horizontal, 6);
        let hero_search_entry = Entry::new();
        hero_search_entry.set_placeholder_text(Some("Search hero name..."));
        hero_search_entry.set_hexpand(true);
        let hero_sort_dd = DropDown::new(
            Some(StringList::new(&[
                "Sort: Tier / Avg Place",
                "Sort: Pick Rate",
                "Sort: Top 4%",
                "Sort: 1st Place%",
            ])),
            None::<gtk4::Expression>,
        );
        let mmr_labels: Vec<&str> = MMR_PERCENTILES.iter().map(|&(_, lbl)| lbl).collect();
        let hero_mmr_dd = DropDown::new(
            Some(StringList::new(&mmr_labels)),
            None::<gtk4::Expression>,
        );
        hero_mmr_dd.set_selected(mmr_percentile_to_index(cfg.hero_stats_mmr_percentile));
        hero_filter_row.append(&hero_search_entry);
        hero_filter_row.append(&hero_sort_dd);
        hero_filter_row.append(&hero_mmr_dd);
        heroes_tab.append(&hero_filter_row);

        let hero_stats_summary_lbl = Label::new(Some("Loading Battlegrounds hero stats…"));
        hero_stats_summary_lbl.add_css_class("hud-muted");
        hero_stats_summary_lbl.set_halign(Align::Start);
        heroes_tab.append(&hero_stats_summary_lbl);

        let heroes_scroll = ScrolledWindow::new();
        heroes_scroll.set_vexpand(true);
        let hero_list_box = GtkBox::new(Orientation::Vertical, 4);
        heroes_scroll.set_child(Some(&hero_list_box));
        heroes_tab.append(&heroes_scroll);
        stack.add_titled(&heroes_tab, Some("heroes"), "Heroes");

        // --- TAB 3: Meta Comps Tier List ---
        let comps_tab = GtkBox::new(Orientation::Vertical, 8);
        comps_tab.set_margin_top(6);
        let comp_filter_row = GtkBox::new(Orientation::Horizontal, 6);
        let comp_search_entry = Entry::new();
        comp_search_entry.set_placeholder_text(Some("Search comp, tribe, or minion..."));
        comp_search_entry.set_hexpand(true);
        let comp_lobby_only_cb = CheckButton::with_label("Current pool only");
        comp_lobby_only_cb.set_active(true);
        comp_lobby_only_cb.set_tooltip_text(Some("Toggle between comps in the current lobby pool and all meta comps"));
        let comp_sort_dd = DropDown::new(
            Some(StringList::new(&[
                "Sort: Tier / Avg Place",
                "Sort: Top 4%",
                "Sort: 1st Place%",
                "Sort: Popularity",
            ])),
            None::<gtk4::Expression>,
        );
        let comp_mmr_dd = DropDown::new(
            Some(StringList::new(&mmr_labels)),
            None::<gtk4::Expression>,
        );
        comp_mmr_dd.set_selected(mmr_percentile_to_index(cfg.hero_stats_mmr_percentile));
        comp_filter_row.append(&comp_search_entry);
        comp_filter_row.append(&comp_lobby_only_cb);
        comp_filter_row.append(&comp_sort_dd);
        comp_filter_row.append(&comp_mmr_dd);
        comps_tab.append(&comp_filter_row);

        let comp_stats_summary_lbl = Label::new(Some("Loading Battlegrounds meta comps…"));
        comp_stats_summary_lbl.add_css_class("hud-muted");
        comp_stats_summary_lbl.set_halign(Align::Start);
        comps_tab.append(&comp_stats_summary_lbl);

        let comp_split = GtkBox::new(Orientation::Horizontal, 10);
        comp_split.set_vexpand(true);

        let comp_list_scroll = ScrolledWindow::new();
        comp_list_scroll.set_size_request(332, -1);
        comp_list_scroll.set_vexpand(true);
        let comp_list_box = GtkBox::new(Orientation::Vertical, 5);
        comp_list_scroll.set_child(Some(&comp_list_box));

        let comp_detail_scroll = ScrolledWindow::new();
        comp_detail_scroll.set_hexpand(true);
        comp_detail_scroll.set_vexpand(true);
        let comp_detail_box = GtkBox::new(Orientation::Vertical, 8);
        comp_detail_scroll.set_child(Some(&comp_detail_box));

        comp_split.append(&comp_list_scroll);
        comp_split.append(&comp_detail_scroll);
        comps_tab.append(&comp_split);
        stack.add_titled(&comps_tab, Some("comps"), "Comps");

        // --- TAB 4: Live Match ---
        let live_scroll = ScrolledWindow::new();
        live_scroll.set_vexpand(true);
        let live_box = GtkBox::new(Orientation::Vertical, 10);
        live_box.set_margin_top(6);
        live_scroll.set_child(Some(&live_box));
        let live_status_lbl = Label::new(Some("Waiting for Hearthstone..."));
        live_status_lbl.add_css_class("stat-card");
        live_status_lbl.set_xalign(0.0);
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

        // --- TAB 3: History ---
        let hist_scroll = ScrolledWindow::new();
        hist_scroll.set_vexpand(true);
        let hist_box = GtkBox::new(Orientation::Vertical, 10);
        hist_box.set_margin_top(6);
        hist_scroll.set_child(Some(&hist_box));
        let hist_summary_lbl = Label::new(Some(""));
        hist_summary_lbl.add_css_class("stat-card");
        hist_summary_lbl.set_halign(Align::Fill);
        hist_summary_lbl.set_xalign(0.0);
        let hist_list_box = GtkBox::new(Orientation::Vertical, 4);
        let hist_board_preview = GtkBox::new(Orientation::Vertical, 6);
        hist_box.append(&hist_summary_lbl);
        hist_box.append(&hist_list_box);
        hist_box.append(&hist_board_preview);
        stack.add_titled(&hist_scroll, Some("history"), "History");

        // --- TAB 4: Settings ---
        let settings_scroll = ScrolledWindow::new();
        settings_scroll.set_vexpand(true);
        let settings_box = GtkBox::new(Orientation::Vertical, 10);
        settings_box.set_margin_top(6);
        settings_scroll.set_child(Some(&settings_box));

        let grp_app = make_settings_group("APPEARANCE");
        let theme_row = GtkBox::new(Orientation::Horizontal, 8);
        theme_row.append(&Label::new(Some("Theme:")));
        let theme_dd = DropDown::new(
            Some(StringList::new(&["Dark", "Classic", "Frost", "Minimal"])),
            None::<gtk4::Expression>,
        );
        theme_dd.set_selected(cfg.overlay_theme.to_index());
        theme_row.append(&theme_dd);
        let opacity_row = GtkBox::new(Orientation::Horizontal, 8);
        opacity_row.append(&Label::new(Some("Panel background opacity:")));
        let opacity_scale = Scale::with_range(Orientation::Horizontal, 0.35, 1.0, 0.05);
        opacity_scale.set_value(cfg.overlay_opacity);
        opacity_scale.set_hexpand(true);
        opacity_row.append(&opacity_scale);
        let only_hs_cb = CheckButton::with_label("Only show on Hearthstone's workspace (Hyprland)");
        only_hs_cb.set_active(cfg.only_show_over_hearthstone);
        grp_app.append(&theme_row);
        grp_app.append(&opacity_row);
        grp_app.append(&only_hs_cb);
        settings_box.append(&grp_app);

        let grp_hud = make_settings_group("BATTLEGROUNDS HUD");
        let bob_combat_cb = CheckButton::with_label("Bob's Buddy bar during Combat");
        bob_combat_cb.set_active(cfg.show_bobs_buddy_during_combat);
        let bob_shop_cb = CheckButton::with_label("Compact 'Last:' pill during Recruit");
        bob_shop_cb.set_active(cfg.show_bobs_buddy_during_shopping);
        let hover_cb = CheckButton::with_label("Hover in-game portraits for last-seen board");
        hover_cb.set_active(cfg.interactive_lobby_hover);
        let hero_select_cb = CheckButton::with_label("Show Hero Tier & Pick Rate during Hero Select");
        hero_select_cb.set_active(cfg.show_hero_select_overlay);
        let preview_hero_select_cb = CheckButton::with_label("Preview Hero Select strip (for positioning)");
        preview_hero_select_cb.set_active(false);
        let tier_tribe_cb = CheckButton::with_label("Show Tier & main Tribe chips on portraits");
        tier_tribe_cb.set_active(cfg.show_leaderboard_tier_and_tribe);
        let show_lobby_cb = CheckButton::with_label("Show 'T#' seen turn badge on portraits");
        show_lobby_cb.set_active(cfg.show_lobby_in_overlay);
        let browser_btn_cb = CheckButton::with_label("Show POOL button in top-right bar");
        browser_btn_cb.set_active(cfg.show_minion_browser_button);
        let tier7_cb = CheckButton::with_label("Include Tavern Tier 7 minions");
        tier7_cb.set_active(cfg.show_tavern_tier_7);
        let show_opp_cb = CheckButton::with_label("Show Opponent Board drawer on right");
        show_opp_cb.set_active(cfg.show_opponent_board_hud);
        let show_friendly_cb = CheckButton::with_label("Show bottom-left Warband Power pill");
        show_friendly_cb.set_active(cfg.show_friendly_board_hud);
        let show_buff_tracker_cb = CheckButton::with_label("Show Spell Power, Extra Gold & Blood Gem tracker");
        show_buff_tracker_cb.set_active(cfg.show_buff_tracker);
        let recap_menu_cb = CheckButton::with_label("Show Session Recap between games");
        recap_menu_cb.set_active(cfg.show_session_recap_between_games);
        let recap_game_cb = CheckButton::with_label("Show Session Recap during matches");
        recap_game_cb.set_active(cfg.show_session_recap_in_game);
        let ct_cb = CheckButton::with_label("Click-through Hearthstone board");
        ct_cb.set_active(cfg.click_through);
        for w in [
            &bob_combat_cb,
            &bob_shop_cb,
            &hero_select_cb,
            &preview_hero_select_cb,
            &hover_cb,
            &tier_tribe_cb,
            &show_lobby_cb,
            &browser_btn_cb,
            &tier7_cb,
            &show_opp_cb,
            &show_friendly_cb,
            &show_buff_tracker_cb,
            &recap_menu_cb,
            &recap_game_cb,
            &ct_cb,
        ] {
            grp_hud.append(w);
        }
        settings_box.append(&grp_hud);

        let grp_sim = make_settings_group("TIMERS & SIMULATION");
        let delay_row = GtkBox::new(Orientation::Horizontal, 8);
        delay_row.append(&Label::new(Some("Portrait hover delay (ms):")));
        let delay_spin = SpinButton::with_range(0.0, 1000.0, 25.0);
        delay_spin.set_value(cfg.overlay_mouseover_trigger_delay_ms as f64);
        delay_row.append(&delay_spin);
        let sim_row = GtkBox::new(Orientation::Horizontal, 8);
        sim_row.append(&Label::new(Some("Combat sim iterations:")));
        let sim_spin = SpinButton::with_range(500.0, 20000.0, 500.0);
        sim_spin.set_value(cfg.sim_iterations as f64);
        sim_row.append(&sim_spin);
        let hero_mmr_row = GtkBox::new(Orientation::Horizontal, 8);
        hero_mmr_row.append(&Label::new(Some("Hero stats MMR bracket:")));
        let hero_mmr_settings_dd = DropDown::new(
            Some(StringList::new(&mmr_labels)),
            None::<gtk4::Expression>,
        );
        hero_mmr_settings_dd.set_selected(mmr_percentile_to_index(cfg.hero_stats_mmr_percentile));
        hero_mmr_row.append(&hero_mmr_settings_dd);
        grp_sim.append(&delay_row);
        grp_sim.append(&hero_mmr_row);
        grp_sim.append(&sim_row);
        settings_box.append(&grp_sim);

        let grp_cal = make_settings_group("CALIBRATION & DATA");
        let cal_row = GtkBox::new(Orientation::Horizontal, 6);
        let col_x_spin = SpinButton::with_range(0.0, 0.5, 0.002);
        col_x_spin.set_digits(3);
        col_x_spin.set_value(cfg.portrait_col_x);
        let col_y_spin = SpinButton::with_range(0.0, 0.5, 0.002);
        col_y_spin.set_digits(3);
        col_y_spin.set_value(cfg.portrait_col_y);
        let col_w_spin = SpinButton::with_range(0.02, 0.2, 0.002);
        col_w_spin.set_digits(3);
        col_w_spin.set_value(cfg.portrait_col_w);
        let col_h_spin = SpinButton::with_range(0.3, 0.9, 0.005);
        col_h_spin.set_digits(3);
        col_h_spin.set_value(cfg.portrait_col_h);
        let hero_select_y_spin = SpinButton::with_range(0.05, 0.85, 0.005);
        hero_select_y_spin.set_digits(3);
        hero_select_y_spin.set_value(cfg.hero_select_y);
        let reset_cal_btn = Button::with_label("Reset");
        reset_cal_btn.set_tooltip_text(Some("Restore default 16:10 calibration coordinates"));
        cal_row.append(&Label::new(Some("X:")));
        cal_row.append(&col_x_spin);
        cal_row.append(&Label::new(Some("Y:")));
        cal_row.append(&col_y_spin);
        cal_row.append(&Label::new(Some("W:")));
        cal_row.append(&col_w_spin);
        cal_row.append(&Label::new(Some("H:")));
        cal_row.append(&col_h_spin);
        cal_row.append(&Label::new(Some("HeroY:")));
        cal_row.append(&hero_select_y_spin);
        cal_row.append(&reset_cal_btn);

        let btn_row = GtkBox::new(Orientation::Horizontal, 8);
        let fix_cfg_btn = Button::with_label("Verify log.config");
        let rebuild_btn = Button::with_label("Reload Local XML");
        let fetch_btn = Button::with_label("Update Cards (HSJSON)");
        let fetch_heroes_btn = Button::with_label("Update Hero Stats");
        let fetch_comps_btn = Button::with_label("Update Comps");
        btn_row.append(&fix_cfg_btn);
        btn_row.append(&rebuild_btn);
        btn_row.append(&fetch_btn);
        btn_row.append(&fetch_heroes_btn);
        btn_row.append(&fetch_comps_btn);

        let diag_lbl = Label::new(Some(""));
        diag_lbl.add_css_class("hud-muted");
        diag_lbl.set_xalign(0.0);
        diag_lbl.set_wrap(true);
        diag_lbl.set_selectable(true);

        let action_status_lbl = Label::new(Some(""));
        action_status_lbl.add_css_class("hud-muted");
        action_status_lbl.set_xalign(0.0);
        action_status_lbl.set_wrap(true);

        grp_cal.append(&cal_row);
        grp_cal.append(&btn_row);
        grp_cal.append(&diag_lbl);
        grp_cal.append(&action_status_lbl);
        settings_box.append(&grp_cal);
        stack.add_titled(&settings_scroll, Some("settings"), "Settings");

        let _ = OverlayTheme::Dark;

        Self {
            win,
            stack,
            header_overlay_cb,
            header_preview_cb,
            quit_btn,
            search_entry,
            tier_dd,
            tribe_dd,
            effect_dd,
            pool_count_lbl,
            pool_grid,
            hero_search_entry,
            hero_sort_dd,
            hero_mmr_dd,
            hero_stats_summary_lbl,
            hero_list_box,
            comp_search_entry,
            comp_lobby_only_cb,
            comp_sort_dd,
            comp_mmr_dd,
            comp_stats_summary_lbl,
            comp_list_box,
            comp_detail_box,
            live_status_lbl,
            live_tribes_lbl,
            live_lobby_box,
            live_cards_box,
            hist_summary_lbl,
            hist_list_box,
            hist_board_preview,
            theme_dd,
            opacity_scale,
            only_hs_cb,
            bob_combat_cb,
            bob_shop_cb,
            hover_cb,
            hero_select_cb,
            preview_hero_select_cb,
            hero_select_y_spin,
            hero_mmr_settings_dd,
            tier_tribe_cb,
            show_lobby_cb,
            browser_btn_cb,
            tier7_cb,
            show_opp_cb,
            show_friendly_cb,
            show_buff_tracker_cb,
            recap_menu_cb,
            recap_game_cb,
            ct_cb,
            delay_spin,
            sim_spin,
            col_x_spin,
            col_y_spin,
            col_w_spin,
            col_h_spin,
            reset_cal_btn,
            fix_cfg_btn,
            rebuild_btn,
            fetch_btn,
            fetch_heroes_btn,
            fetch_comps_btn,
            diag_lbl,
            action_status_lbl,
        }
    }
}

fn make_settings_group(title: &str) -> GtkBox {
    let grp = GtkBox::new(Orientation::Vertical, 5);
    grp.add_css_class("settings-group");
    let hdr = Label::new(Some(title));
    hdr.add_css_class("section-hdr");
    hdr.set_halign(Align::Start);
    grp.append(&hdr);
    grp
}
