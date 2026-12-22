use crate::art_cache::{ArtCache, ArtKind, ArtPriority};
use crate::card_defs::{race_short, BuffKind, CardDb, CardInfo};
use crate::comp_stats::{CompCard, CompCardStatus, CompView};
use crate::hero_stats::HeroStat;
use crate::history::CompletedMatch;
use crate::state::{BgBuffStats, HeroChoice, LobbyPlayer, MinionSnapshot};
use gtk4::gdk_pixbuf::{InterpType, Pixbuf};
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, FlowBox, GestureClick, Label, Orientation, Overlay,
    PolicyType, ScrolledWindow, SelectionMode,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

const MAX_PIXBUF_CACHE_ENTRIES: usize = 600;

thread_local! {
    /// On-main-thread decoded & cover-cropped `Pixbuf` cache so scrolling/hovering never re-decodes disk files.
    static PIXBUF_CACHE: RefCell<HashMap<(ArtKind, String, i32, i32), Pixbuf>> =
        RefCell::new(HashMap::new());
}

fn load_cropped_pixbuf(
    kind: ArtKind,
    card_id: &str,
    path: &Path,
    target_w: i32,
    target_h: i32,
) -> Option<Pixbuf> {
    let key = (kind, card_id.to_string(), target_w, target_h);
    if let Some(cached) = PIXBUF_CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return Some(cached);
    }
    let src = Pixbuf::from_file(path).ok()?;
    let pw = src.width() as f64;
    let ph = src.height() as f64;
    if pw <= 0.0 || ph <= 0.0 || target_w <= 0 || target_h <= 0 {
        return None;
    }

    // Cover-crop with slight zoom to trim white sidebars on 256x card JPGs
    let zoom = if matches!(kind, ArtKind::Portrait) {
        1.14
    } else {
        1.02
    };
    let scale = ((target_w as f64) / pw).max((target_h as f64) / ph) * zoom;
    let sw = (pw * scale).ceil().max(target_w as f64) as i32;
    let sh = (ph * scale).ceil().max(target_h as f64) as i32;
    let scaled = src.scale_simple(sw, sh, InterpType::Bilinear)?;

    let crop_x = ((sw - target_w) / 2).clamp(0, (sw - target_w).max(0));
    let y_bias = if matches!(kind, ArtKind::Portrait) {
        0.34 // keep hero/minion heads framed near upper center
    } else {
        0.50
    };
    let crop_y = (((sh - target_h) as f64) * y_bias)
        .round()
        .clamp(0.0, (sh - target_h).max(0) as f64) as i32;
    let cropped = Pixbuf::new(
        scaled.colorspace(),
        scaled.has_alpha(),
        scaled.bits_per_sample(),
        target_w,
        target_h,
    )?;
    scaled.copy_area(crop_x, crop_y, target_w, target_h, &cropped, 0, 0);

    PIXBUF_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= MAX_PIXBUF_CACHE_ENTRIES {
            map.clear();
        }
        map.insert(key, cropped.clone());
    });
    Some(cropped)
}

pub fn make_cropped_art(
    kind: ArtKind,
    card_id: &str,
    path: Option<&Path>,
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

    let pixbuf = path.and_then(|p| load_cropped_pixbuf(kind, card_id, p, width, height));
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
            cr.set_source_pixbuf(pb, 0.0, 0.0);
            let _ = cr.paint();
            return;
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

/// Visual Hearthstone card widget for the Minion Pool grids.
/// Clicking calls `on_toggle_pin` which updates the card's pin badge & CSS class in place!
pub fn make_pool_card(
    c: &CardInfo,
    art_path: Option<&Path>,
    pinned: bool,
    width: i32,
    height: i32,
    on_toggle_pin: impl Fn(&str) -> bool + 'static,
) -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 2);
    card.add_css_class("hs-card");
    if pinned {
        card.add_css_class("hs-card-golden");
    }
    if c.divine_shield {
        card.add_css_class("hs-card-ds");
    }
    if c.taunt {
        card.add_css_class("hs-card-taunt");
    }
    card.set_size_request(width, height);
    card.set_hexpand(false);
    card.set_vexpand(false);
    card.set_tooltip_text(Some(&format!(
        "{} (Tier {} · {}/{})\n{}",
        c.name, c.tech_level, c.atk, c.health, c.clean_text
    )));

    let art_w = width - 10;
    let art_h = (height as f64 * 0.42).round() as i32;
    let art_ov = Overlay::new();
    art_ov.set_child(Some(&make_cropped_art(
        ArtKind::Portrait,
        &c.id,
        art_path,
        art_w,
        art_h,
        6.0,
        "?",
    )));

    let tier_pip = Label::new(Some(&format!("★{}", c.tech_level)));
    tier_pip.add_css_class("hs-tier-pip");
    tier_pip.set_halign(Align::Start);
    tier_pip.set_valign(Align::Start);
    tier_pip.set_margin_top(2);
    tier_pip.set_margin_start(2);
    art_ov.add_overlay(&tier_pip);

    let pin_pip = Label::new(Some("PIN"));
    pin_pip.add_css_class("hs-pin-pip");
    pin_pip.set_halign(Align::End);
    pin_pip.set_valign(Align::Start);
    pin_pip.set_margin_top(2);
    pin_pip.set_margin_end(2);
    pin_pip.set_visible(pinned);
    art_ov.add_overlay(&pin_pip);
    card.append(&art_ov);

    let name = Label::new(Some(&truncate(&c.name, 16)));
    name.add_css_class("hs-card-name");
    name.set_max_width_chars(15);
    card.append(&name);

    let tags = c.keyword_tags();
    if !tags.is_empty() {
        let kw_row = GtkBox::new(Orientation::Horizontal, 2);
        kw_row.set_halign(Align::Center);
        for t in tags.into_iter().take(4) {
            let p = Label::new(Some(t));
            p.add_css_class("hs-kw-pill");
            kw_row.append(&p);
        }
        card.append(&kw_row);
    }

    let snippet = Label::new(Some(&truncate(&c.clean_text, 48)));
    snippet.add_css_class("hs-card-text");
    snippet.set_wrap(true);
    snippet.set_max_width_chars(16);
    snippet.set_lines(2);
    snippet.set_vexpand(true);
    snippet.set_valign(Align::Center);
    card.append(&snippet);

    let stats_row = GtkBox::new(Orientation::Horizontal, 2);
    let atk = Label::new(Some(&format!("{}", c.atk)));
    atk.add_css_class("hs-stat-atk");
    let tribe_txt = c.subsets.first().map(|s| race_short(s)).unwrap_or("");
    let tribe = Label::new(Some(tribe_txt));
    tribe.add_css_class("hs-tribe-mini");
    tribe.set_hexpand(true);
    let hp = Label::new(Some(&format!("{}", c.health)));
    hp.add_css_class("hs-stat-hp");
    stats_row.append(&atk);
    stats_row.append(&tribe);
    stats_row.append(&hp);
    card.append(&stats_row);

    let cid = c.id.clone();
    let card_ref = card.clone();
    let pin_ref = pin_pip.clone();
    let click = GestureClick::new();
    click.connect_released(move |_, _, _, _| {
        let now_pinned = on_toggle_pin(&cid);
        if now_pinned {
            card_ref.add_css_class("hs-card-golden");
        } else {
            card_ref.remove_css_class("hs-card-golden");
        }
        pin_ref.set_visible(now_pinned);
    });
    card.add_controller(click);
    card
}

pub fn make_visual_card(m: &MinionSnapshot, art_path: Option<&Path>) -> GtkBox {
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
    art_ov.set_child(Some(&make_cropped_art(
        ArtKind::Portrait,
        &m.card_id,
        art_path,
        84,
        60,
        5.0,
        "?",
    )));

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

pub fn make_tile_minion_row(m: &MinionSnapshot, tile_path: Option<&Path>) -> Overlay {
    let ov = Overlay::new();
    ov.add_css_class("minion-row");
    if m.is_golden {
        ov.add_css_class("minion-row-golden");
    }
    ov.set_vexpand(false);
    ov.set_child(Some(&make_cropped_art(
        ArtKind::Tile,
        &m.card_id,
        tile_path,
        226,
        27,
        5.0,
        "",
    )));

    let fg = GtkBox::new(Orientation::Horizontal, 5);
    fg.add_css_class("minion-scrim");
    let tier = Label::new(Some(&format!("{}", m.tech_level)));
    tier.add_css_class("tier-badge");
    let name = Label::new(Some(&truncate(&m.name, 16)));
    name.set_hexpand(true);
    name.set_halign(Align::Start);
    let badges = m.badges();
    let stats = Label::new(Some(&format!("{}/{}", m.atk, m.health)));
    stats.add_css_class("tabular-nums");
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

pub fn render_hover_board_popup(
    container: &GtkBox,
    p: &LobbyPlayer,
    is_pinned: bool,
    on_close: Option<Box<dyn Fn()>>,
    art: &mut ArtCache,
) {
    let hdr = GtkBox::new(Orientation::Horizontal, 8);
    let hero_path = art.get_or_fetch_with_priority(ArtKind::Portrait, &p.card_id, ArtPriority::High);
    hdr.append(&make_cropped_art(
        ArtKind::Portrait,
        &p.card_id,
        hero_path.as_deref(),
        38,
        38,
        6.0,
        "?",
    ));

    let title_col = GtkBox::new(Orientation::Vertical, 2);
    title_col.set_hexpand(true);

    let name_row = GtkBox::new(Orientation::Horizontal, 6);
    let name_lbl = Label::new(Some(&format!("#{}  {}", p.leaderboard_place, p.name)));
    name_lbl.add_css_class("hud-title");
    name_lbl.set_halign(Align::Start);
    name_row.append(&name_lbl);

    if is_pinned {
        let pin = Label::new(Some("PINNED"));
        pin.add_css_class("pin-badge");
        name_row.append(&pin);
    }

    let (w, t, l) = p.head_to_head;
    if w + t + l > 0 {
        let h2h = Label::new(Some(&format!("vs {w}-{t}-{l}")));
        h2h.add_css_class("h2h-badge");
        name_row.append(&h2h);
    }

    let tribe_s = p
        .main_tribe
        .as_ref()
        .map(|(n, c)| format!("  ·  {n} ×{c}"))
        .unwrap_or_default();
    let meta_str = match p.last_seen_turn {
        Some(turn) => format!(
            "Tier {}  ·  {}+{} HP{tribe_s}  ·  Seen T{turn}",
            p.tech_level, p.health, p.armor
        ),
        None => format!(
            "Tier {}  ·  {}+{} HP  ·  Not seen yet",
            p.tech_level, p.health, p.armor
        ),
    };
    let meta_lbl = Label::new(Some(&meta_str));
    meta_lbl.add_css_class("hud-muted");
    meta_lbl.set_halign(Align::Start);

    title_col.append(&name_row);
    title_col.append(&meta_lbl);
    hdr.append(&title_col);

    if let Some(close_cb) = on_close {
        let close_btn = Button::with_label("×");
        close_btn.add_css_class("hud-close-btn");
        close_btn.set_focus_on_click(false);
        close_btn.set_can_focus(false);
        close_btn.set_valign(Align::Start);
        close_btn.set_tooltip_text(Some("Dismiss pinned board"));
        close_btn.connect_clicked(move |_| close_cb());
        hdr.append(&close_btn);
    }

    container.append(&hdr);

    if p.last_seen_board.is_empty() {
        let empty = Label::new(Some("Fight this player to capture their warband."));
        empty.add_css_class("hud-muted");
        empty.set_halign(Align::Start);
        empty.set_margin_top(4);
        container.append(&empty);
        return;
    }

    let cards_row = GtkBox::new(Orientation::Horizontal, 5);
    for m in &p.last_seen_board {
        let art_path =
            art.get_or_fetch_with_priority(ArtKind::Portrait, &m.card_id, ArtPriority::High);
        cards_row.append(&make_visual_card(m, art_path.as_deref()));
    }
    container.append(&cards_row);
}

pub fn render_match_final_board(container: &GtkBox, m: &CompletedMatch, art: &mut ArtCache) {
    let place = if m.placement > 0 {
        format!("#{}", m.placement)
    } else {
        "—".into()
    };
    let hdr = Label::new(Some(&format!(
        "Final Board — {place} {} (Turn {})",
        m.hero_name, m.turns
    )));
    hdr.add_css_class("hud-title");
    hdr.set_halign(Align::Start);
    container.append(&hdr);
    let row = GtkBox::new(Orientation::Horizontal, 5);
    for minion in &m.final_board {
        let art_path =
            art.get_or_fetch_with_priority(ArtKind::Portrait, &minion.card_id, ArtPriority::High);
        row.append(&make_visual_card(minion, art_path.as_deref()));
    }
    container.append(&row);
}

pub fn clear_children(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// Compact overlay stat card displayed over each offered hero during Mulligan (Hero Select).
pub fn make_hero_select_card(
    choice: &HeroChoice,
    stat: Option<&HeroStat>,
    is_best: bool,
    art_path: Option<&Path>,
) -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 5);
    card.add_css_class("hero-select-card");
    if is_best {
        card.add_css_class("hero-select-best");
    }
    card.set_size_request(212, -1);
    card.set_hexpand(false);

    // Top bar: Tier badge + BEST badge + Armor pill
    let top_row = GtkBox::new(Orientation::Horizontal, 6);
    if let Some(s) = stat {
        let tier_lbl = Label::new(Some(s.tier.label()));
        tier_lbl.add_css_class("hero-tier-badge");
        tier_lbl.add_css_class(s.tier.css_class());
        top_row.append(&tier_lbl);
    } else {
        let tier_lbl = Label::new(Some("?"));
        tier_lbl.add_css_class("hero-tier-badge");
        tier_lbl.add_css_class("hero-tier-c");
        top_row.append(&tier_lbl);
    }
    if is_best {
        let best = Label::new(Some("BEST"));
        best.add_css_class("hero-best-pip");
        top_row.append(&best);
    }
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    top_row.append(&spacer);
    if choice.armor > 0 {
        let armor = Label::new(Some(&format!("🛡 {}", choice.armor)));
        armor.add_css_class("hero-armor-pip");
        top_row.append(&armor);
    }
    card.append(&top_row);

    // Hero portrait + name
    let name_row = GtkBox::new(Orientation::Horizontal, 7);
    name_row.append(&make_cropped_art(
        ArtKind::Portrait,
        &choice.card_id,
        art_path,
        30,
        30,
        6.0,
        "?",
    ));
    let name_lbl = Label::new(Some(&truncate(&choice.name, 18)));
    name_lbl.add_css_class("hud-title");
    name_lbl.set_halign(Align::Start);
    name_lbl.set_hexpand(true);
    name_row.append(&name_lbl);
    card.append(&name_row);

    if let Some(s) = stat {
        card.set_tooltip_text(Some(&format!(
            "{} — Tier {} | Avg {:.2} | Pick {:.1}% | Top4 {:.1}% | 1st {:.1}% ({} games)",
            choice.name,
            s.tier.label(),
            s.avg_placement,
            s.pick_rate_pct,
            s.top4_pct,
            s.win_pct,
            s.data_points
        )));
        let metrics_row = GtkBox::new(Orientation::Horizontal, 10);
        let pick_col = GtkBox::new(Orientation::Vertical, 0);
        pick_col.set_hexpand(true);
        let pick_hdr = Label::new(Some("PICK RATE"));
        pick_hdr.add_css_class("hero-stat-lbl");
        pick_hdr.set_halign(Align::Start);
        let pick_val = Label::new(Some(&format!("{:.1}%", s.pick_rate_pct)));
        pick_val.add_css_class("hero-stat-primary");
        pick_val.set_halign(Align::Start);
        pick_col.append(&pick_hdr);
        pick_col.append(&pick_val);

        let avg_col = GtkBox::new(Orientation::Vertical, 0);
        let avg_hdr = Label::new(Some("AVG PLACE"));
        avg_hdr.add_css_class("hero-stat-lbl");
        avg_hdr.set_halign(Align::End);
        let avg_val = Label::new(Some(&format!("{:.2}", s.avg_placement)));
        avg_val.add_css_class("hero-stat-primary");
        avg_val.set_halign(Align::End);
        avg_col.append(&avg_hdr);
        avg_col.append(&avg_val);

        metrics_row.append(&pick_col);
        metrics_row.append(&avg_col);
        card.append(&metrics_row);

        let sub = Label::new(Some(&format!(
            "Top4 {:.0}%  ·  1st {:.0}%  ·  n={}",
            s.top4_pct,
            s.win_pct,
            format_compact_count(s.data_points)
        )));
        sub.add_css_class("hud-muted");
        sub.set_halign(Align::Start);
        card.append(&sub);
    } else {
        let missing = Label::new(Some("No meta stats yet"));
        missing.add_css_class("hud-muted");
        missing.set_halign(Align::Start);
        card.append(&missing);
    }
    card
}

/// Row widget for the Control Panel's Heroes tier list tab.
pub fn make_hero_list_row(
    card_id: &str,
    name: &str,
    stat: &HeroStat,
    art_path: Option<&Path>,
) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.add_css_class("hero-list-row");

    let tier = Label::new(Some(stat.tier.label()));
    tier.add_css_class("hero-tier-badge");
    tier.add_css_class(stat.tier.css_class());
    tier.set_halign(Align::Center);
    row.append(&tier);

    row.append(&make_cropped_art(
        ArtKind::Portrait,
        card_id,
        art_path,
        32,
        32,
        6.0,
        "?",
    ));

    let name_lbl = Label::new(Some(name));
    name_lbl.add_css_class("hud-title");
    name_lbl.set_hexpand(true);
    name_lbl.set_halign(Align::Start);
    row.append(&name_lbl);

    let add_metric = |label: &str, value: String, width: i32| {
        let col = GtkBox::new(Orientation::Vertical, 0);
        col.set_size_request(width, -1);
        let l = Label::new(Some(label));
        l.add_css_class("hero-stat-lbl");
        l.set_halign(Align::End);
        let v = Label::new(Some(&value));
        v.add_css_class("tabular-nums");
        v.set_halign(Align::End);
        col.append(&l);
        col.append(&v);
        row.append(&col);
    };
    add_metric("PICK", format!("{:.1}%", stat.pick_rate_pct), 58);
    add_metric("AVG", format!("{:.2}", stat.avg_placement), 52);
    add_metric("TOP4", format!("{:.1}%", stat.top4_pct), 58);
    add_metric("1ST", format!("{:.1}%", stat.win_pct), 52);
    add_metric("GAMES", format_compact_count(stat.data_points), 56);
    row
}

fn format_compact_count(n: u64) -> String {
    if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

/// Visual card popup listing the BG minions in this lobby that grant Spell Power / Extra Gold / Blood Gems.
pub fn render_buff_sources_popup(
    container: &GtkBox,
    kind: BuffKind,
    buffs: &BgBuffStats,
    minions: &[CardInfo],
    is_pinned: bool,
    on_close: Option<Box<dyn Fn()>>,
    art: &mut ArtCache,
) {
    let hdr = GtkBox::new(Orientation::Horizontal, 8);
    let title_col = GtkBox::new(Orientation::Vertical, 2);
    title_col.set_hexpand(true);

    let value_str = match kind {
        BuffKind::SpellPower => format!("+{}/+{}", buffs.spell_buff_atk, buffs.spell_buff_hp),
        BuffKind::ExtraGold => match (buffs.max_gold_bonus, buffs.extra_gold_next_turn) {
            (m, n) if m > 0 && n > 0 => format!("+{m} max, +{n} next"),
            (m, _) if m > 0 => format!("+{m} max ({} total)", buffs.current_max_gold),
            (_, n) if n > 0 => format!("+{n} next turn"),
            _ => "+0".into(),
        },
        BuffKind::BloodGem => format!("+{}/+{}", 1 + buffs.blood_gem_atk, 1 + buffs.blood_gem_hp),
        BuffKind::UndeadAttack => format!("+{} Attack", buffs.undead_atk_buff),
    };

    let title_row = GtkBox::new(Orientation::Horizontal, 6);
    let title = Label::new(Some(&format!("{}  ({value_str})", kind.title())));
    title.add_css_class("hud-title");
    title_row.append(&title);
    if is_pinned {
        let pin = Label::new(Some("PINNED"));
        pin.add_css_class("pin-badge");
        title_row.append(&pin);
    }

    let meta_str = match kind {
        BuffKind::SpellPower => format!(
            "{} minion{} in lobby  ·  {} spells cast this game",
            minions.len(),
            if minions.len() == 1 { "" } else { "s" },
            buffs.spells_played
        ),
        BuffKind::ExtraGold => format!(
            "{} minion{} in lobby granting gold / max gold",
            minions.len(),
            if minions.len() == 1 { "" } else { "s" }
        ),
        BuffKind::BloodGem => format!(
            "{} Blood Gem scaling minion{} in lobby",
            minions.len(),
            if minions.len() == 1 { "" } else { "s" }
        ),
        BuffKind::UndeadAttack => format!(
            "{} Undead attack scaling minion{} in lobby",
            minions.len(),
            if minions.len() == 1 { "" } else { "s" }
        ),
    };
    let meta = Label::new(Some(&meta_str));
    meta.add_css_class("hud-muted");
    meta.set_halign(Align::Start);

    title_col.append(&title_row);
    title_col.append(&meta);
    hdr.append(&title_col);

    if let Some(close_cb) = on_close {
        let close_btn = Button::with_label("×");
        close_btn.add_css_class("hud-close-btn");
        close_btn.set_focus_on_click(false);
        close_btn.set_can_focus(false);
        close_btn.set_valign(Align::Start);
        close_btn.connect_clicked(move |_| close_cb());
        hdr.append(&close_btn);
    }
    container.append(&hdr);

    if minions.is_empty() {
        let empty = Label::new(Some("No matching minions found for active lobby tribes."));
        empty.add_css_class("hud-muted");
        empty.set_halign(Align::Start);
        empty.set_margin_top(4);
        container.append(&empty);
        return;
    }

    let scroll = ScrolledWindow::new();
    scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
    scroll.set_propagate_natural_height(true);
    scroll.set_propagate_natural_width(true);
    scroll.set_max_content_height(356);

    let grid = FlowBox::new();
    grid.set_max_children_per_line(4);
    grid.set_min_children_per_line(minions.len().min(4) as u32);
    grid.set_column_spacing(6);
    grid.set_row_spacing(6);
    grid.set_selection_mode(SelectionMode::None);
    grid.set_homogeneous(true);
    for c in minions.iter().take(24) {
        let art_p = art.get_or_fetch_with_priority(ArtKind::Portrait, &c.id, ArtPriority::High);
        let card = make_pool_card(c, art_p.as_deref(), false, 118, 158, |_| false);
        grid.insert(&card, -1);
    }
    scroll.set_child(Some(&grid));
    container.append(&scroll);
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn diff_css_class(diff: &str) -> &'static str {
    match diff.trim().to_ascii_lowercase().as_str() {
        "easy" => "comp-diff-easy",
        "hard" => "comp-diff-hard",
        _ => "comp-diff-medium",
    }
}

fn make_fallback_comp_card(card: &CompCard, art_path: Option<&Path>, width: i32, height: i32) -> GtkBox {
    let box_w = GtkBox::new(Orientation::Vertical, 3);
    box_w.add_css_class("hs-card");
    box_w.set_size_request(width, height);
    box_w.set_hexpand(false);
    box_w.set_vexpand(false);
    box_w.set_tooltip_text(Some(&card.name));

    let art_w = width - 10;
    let art_h = (height as f64 * 0.56).round() as i32;
    box_w.append(&make_cropped_art(
        ArtKind::Portrait,
        &card.card_id,
        art_path,
        art_w,
        art_h,
        6.0,
        "?",
    ));
    let name = Label::new(Some(&truncate(&card.name, 16)));
    name.add_css_class("hs-card-name");
    name.set_wrap(true);
    name.set_max_width_chars(14);
    name.set_lines(2);
    name.set_valign(Align::Center);
    name.set_vexpand(true);
    box_w.append(&name);
    box_w
}

/// Master-list row for the Control Panel's Meta Comps tab.
pub fn make_comp_list_row(
    view: &CompView<'_>,
    selected: bool,
    in_pool: bool,
    on_select: impl Fn() + 'static,
    art: &mut ArtCache,
) -> GtkBox {
    let row = GtkBox::new(Orientation::Vertical, 4);
    row.add_css_class("comp-list-row");
    if selected {
        row.add_css_class("comp-list-row-selected");
    }
    if !in_pool {
        row.add_css_class("comp-row-dim");
    }

    let top = GtkBox::new(Orientation::Horizontal, 7);
    let tier = Label::new(Some(view.tier.label()));
    tier.add_css_class("hero-tier-badge");
    tier.add_css_class(view.tier.css_class());
    tier.set_halign(Align::Center);
    top.append(&tier);

    let name_col = GtkBox::new(Orientation::Vertical, 2);
    name_col.set_hexpand(true);
    let name_lbl = Label::new(Some(&view.entry.display_name));
    name_lbl.add_css_class("hud-title");
    name_lbl.set_halign(Align::Start);
    name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name_col.append(&name_lbl);

    let badge_row = GtkBox::new(Orientation::Horizontal, 4);
    if view.entry.required_tribes.is_empty() {
        let chip = Label::new(Some("Neutral"));
        chip.add_css_class("comp-tribe-chip");
        badge_row.append(&chip);
    } else {
        for tr in &view.entry.required_tribes {
            let chip = Label::new(Some(tr));
            chip.add_css_class("comp-tribe-chip");
            badge_row.append(&chip);
        }
    }
    if let Some(diff) = view.entry.difficulty() {
        let d = Label::new(Some(diff));
        d.add_css_class(diff_css_class(diff));
        badge_row.append(&d);
    }
    if !in_pool {
        let out = Label::new(Some("NOT IN POOL"));
        out.add_css_class("comp-out-chip");
        badge_row.append(&out);
    }
    name_col.append(&badge_row);
    top.append(&name_col);

    let avg_col = GtkBox::new(Orientation::Vertical, 0);
    let avg_lbl = Label::new(Some("AVG"));
    avg_lbl.add_css_class("hero-stat-lbl");
    avg_lbl.set_halign(Align::End);
    let avg_val = Label::new(Some(&format!("{:.2}", view.stat.avg_placement)));
    avg_val.add_css_class("hero-stat-primary");
    avg_val.set_halign(Align::End);
    avg_col.append(&avg_lbl);
    avg_col.append(&avg_val);
    top.append(&avg_col);
    row.append(&top);

    let bot = GtkBox::new(Orientation::Horizontal, 8);
    let core_strip = GtkBox::new(Orientation::Horizontal, 3);
    core_strip.set_hexpand(true);
    for c in view.entry.core_cards().into_iter().take(4) {
        let p = art.get_or_fetch_with_priority(ArtKind::Portrait, &c.card_id, ArtPriority::Bulk);
        let img = make_cropped_art(ArtKind::Portrait, &c.card_id, p.as_deref(), 22, 22, 4.0, "?");
        img.set_tooltip_text(Some(&c.name));
        core_strip.append(&img);
    }
    bot.append(&core_strip);

    let meta = Label::new(Some(&format!(
        "Top4 {:.0}% · 1st {:.0}% · n={}",
        view.stat.top4_pct,
        view.stat.win_pct,
        format_compact_count(view.stat.data_points)
    )));
    meta.add_css_class("hud-muted");
    meta.add_css_class("tabular-nums");
    meta.set_halign(Align::End);
    bot.append(&meta);
    row.append(&bot);

    let click = GestureClick::new();
    click.connect_released(move |_, _, _, _| on_select());
    row.add_controller(click);
    row
}

/// Renders the full detail pane for a selected Meta Comp (stats, tips, Core / Timewarped / Addon / Cycle cards).
pub fn render_comp_detail_pane(
    container: &GtkBox,
    view: &CompView<'_>,
    db: &CardDb,
    art: &mut ArtCache,
    card_w: i32,
    card_h: i32,
    max_per_line: u32,
) {
    let e = view.entry;
    let card_shell = GtkBox::new(Orientation::Vertical, 10);
    card_shell.add_css_class("comp-detail-card");

    // Header
    let hdr = GtkBox::new(Orientation::Horizontal, 8);
    let tier = Label::new(Some(view.tier.label()));
    tier.add_css_class("hero-tier-badge");
    tier.add_css_class(view.tier.css_class());
    hdr.append(&tier);

    let title_col = GtkBox::new(Orientation::Vertical, 2);
    title_col.set_hexpand(true);
    let title = Label::new(Some(&e.display_name));
    title.add_css_class("hud-title");
    title.set_halign(Align::Start);
    title.set_wrap(true);
    title_col.append(&title);

    let tags_row = GtkBox::new(Orientation::Horizontal, 5);
    if e.required_tribes.is_empty() {
        let ch = Label::new(Some("Neutral (any lobby)"));
        ch.add_css_class("comp-tribe-chip");
        tags_row.append(&ch);
    } else {
        for tr in &e.required_tribes {
            let ch = Label::new(Some(tr));
            ch.add_css_class("comp-tribe-chip");
            tags_row.append(&ch);
        }
    }
    if let Some(diff) = e.difficulty() {
        let d = Label::new(Some(&format!("Diff: {diff}")));
        d.add_css_class(diff_css_class(diff));
        tags_row.append(&d);
    }
    if let Some(pwr) = e.power_level() {
        let p = Label::new(Some(&format!("Power: {pwr}")));
        p.add_css_class("comp-tribe-chip");
        tags_row.append(&p);
    }
    title_col.append(&tags_row);
    hdr.append(&title_col);
    card_shell.append(&hdr);

    // Metrics strip
    let metrics = GtkBox::new(Orientation::Horizontal, 14);
    let add_m = |lbl: &str, val: String| {
        let col = GtkBox::new(Orientation::Vertical, 0);
        let l = Label::new(Some(lbl));
        l.add_css_class("hero-stat-lbl");
        l.set_halign(Align::Start);
        let v = Label::new(Some(&val));
        v.add_css_class("hero-stat-primary");
        v.set_halign(Align::Start);
        col.append(&l);
        col.append(&v);
        metrics.append(&col);
    };
    add_m("AVG PLACE", format!("{:.2}", view.stat.avg_placement));
    add_m("TOP 4", format!("{:.1}%", view.stat.top4_pct));
    add_m("1ST PLACE", format!("{:.1}%", view.stat.win_pct));
    add_m("GAMES", format_compact_count(view.stat.data_points));
    card_shell.append(&metrics);

    let Some(ref strat) = e.strategy else {
        let note = Label::new(Some(
            "Stats tracked from live matches. No curated card guide published for this archetype yet.",
        ));
        note.add_css_class("hud-muted");
        note.set_wrap(true);
        note.set_halign(Align::Start);
        card_shell.append(&note);
        container.append(&card_shell);
        return;
    };

    // Strategy tips & When to commit
    for tip in strat.tips.iter().take(2) {
        let tbox = GtkBox::new(Orientation::Vertical, 3);
        tbox.add_css_class("comp-tip-box");
        if !tip.when_to_commit.is_empty() {
            let commit = Label::new(Some(&format!("When to commit: {}", tip.when_to_commit)));
            commit.add_css_class("comp-commit-lbl");
            commit.set_wrap(true);
            commit.set_xalign(0.0);
            tbox.append(&commit);
        }
        let body = Label::new(Some(&tip.tip));
        body.set_wrap(true);
        body.set_xalign(0.0);
        tbox.append(&body);
        if !tip.author.is_empty() {
            let meta = Label::new(Some(&format!(
                "— {} ({})",
                tip.author,
                if tip.date.is_empty() { "guide" } else { &tip.date }
            )));
            meta.add_css_class("hud-muted");
            meta.set_xalign(1.0);
            tbox.append(&meta);
        }
        card_shell.append(&tbox);
    }

    // Visual minion card sections grouped by status
    for (section_label, statuses) in [
        ("CORE MINIONS", &[CompCardStatus::Core, CompCardStatus::Recommended][..]),
        ("TIMEWARPED", &[CompCardStatus::Timewarp][..]),
        ("ADDON / FLEX", &[CompCardStatus::Addon][..]),
        ("CYCLE / ECONOMY", &[CompCardStatus::Cycle][..]),
    ] {
        let group: Vec<&CompCard> = strat
            .cards
            .iter()
            .filter(|c| statuses.contains(&c.status))
            .collect();
        if group.is_empty() {
            continue;
        }
        let sec_hdr = GtkBox::new(Orientation::Horizontal, 6);
        let badge = Label::new(Some(section_label));
        badge.add_css_class(statuses[0].css_class());
        let cnt = Label::new(Some(&format!("({})", group.len())));
        cnt.add_css_class("hud-muted");
        sec_hdr.append(&badge);
        sec_hdr.append(&cnt);
        card_shell.append(&sec_hdr);

        let flow = FlowBox::new();
        flow.set_max_children_per_line(max_per_line);
        flow.set_min_children_per_line(group.len().min(max_per_line as usize).max(1) as u32);
        flow.set_column_spacing(6);
        flow.set_row_spacing(6);
        flow.set_selection_mode(SelectionMode::None);
        flow.set_homogeneous(true);

        for cc in group {
            let art_p =
                art.get_or_fetch_with_priority(ArtKind::Portrait, &cc.card_id, ArtPriority::High);
            let widget = if let Some(info) = db.get(&cc.card_id) {
                make_pool_card(info, art_p.as_deref(), false, card_w, card_h, |_| false)
            } else {
                make_fallback_comp_card(cc, art_p.as_deref(), card_w, card_h)
            };
            flow.insert(&widget, -1);
        }
        card_shell.append(&flow);
    }

    container.append(&card_shell);
}

/// Compact clickable row for the in-game overlay `COMPS` drawer view.
pub fn make_overlay_comp_row(
    view: &CompView<'_>,
    selected: bool,
    in_pool: bool,
    on_toggle: impl Fn() + 'static,
    art: &mut ArtCache,
) -> GtkBox {
    let row = GtkBox::new(Orientation::Vertical, 4);
    row.add_css_class("comp-ov-row");
    if selected {
        row.add_css_class("comp-ov-row-selected");
    }
    if !in_pool {
        row.add_css_class("comp-row-dim");
    }

    let top = GtkBox::new(Orientation::Horizontal, 6);
    let tier = Label::new(Some(view.tier.label()));
    tier.add_css_class("hero-tier-badge");
    tier.add_css_class(view.tier.css_class());
    top.append(&tier);

    let title_col = GtkBox::new(Orientation::Vertical, 1);
    title_col.set_hexpand(true);
    let name = Label::new(Some(&truncate(&view.entry.display_name, 22)));
    name.add_css_class("hud-title");
    name.set_halign(Align::Start);
    let sub_txt = format!(
        "Avg {:.2} · T4 {:.0}% · 1st {:.0}%",
        view.stat.avg_placement, view.stat.top4_pct, view.stat.win_pct
    );
    let sub = Label::new(Some(&sub_txt));
    sub.add_css_class("hud-muted");
    sub.add_css_class("tabular-nums");
    sub.set_halign(Align::Start);
    title_col.append(&name);
    title_col.append(&sub);
    top.append(&title_col);

    if !in_pool {
        let out = Label::new(Some("OUT"));
        out.add_css_class("comp-out-chip");
        out.set_valign(Align::Start);
        top.append(&out);
    } else if let Some(tr) = view.entry.required_tribes.first() {
        let ch = Label::new(Some(race_short(tr)));
        ch.add_css_class("comp-tribe-chip");
        ch.set_valign(Align::Start);
        top.append(&ch);
    }
    row.append(&top);

    let core = view.entry.core_cards();
    if !core.is_empty() {
        let strip = GtkBox::new(Orientation::Horizontal, 4);
        for c in core.into_iter().take(5) {
            let p = art.get_or_fetch_with_priority(ArtKind::Portrait, &c.card_id, ArtPriority::High);
            let img = make_cropped_art(ArtKind::Portrait, &c.card_id, p.as_deref(), 28, 28, 5.0, "?");
            img.set_tooltip_text(Some(&c.name));
            strip.append(&img);
        }
        row.append(&strip);
    }

    let click = GestureClick::new();
    click.connect_released(move |_, _, _, _| on_toggle());
    row.add_controller(click);
    row
}
