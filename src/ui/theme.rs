use crate::config::OverlayTheme;
use gtk4::gdk;
use gtk4::CssProvider;

#[derive(Clone, Copy)]
struct ThemeTokens {
    bg_rgb: &'static str,
    border: &'static str,
    accent: &'static str,
    accent_soft: &'static str,
    accent_hover: &'static str,
    accent_text: &'static str,
    text: &'static str,
    muted: &'static str,
    card_bg: &'static str,
    row_bg: &'static str,
}

fn tokens(theme: OverlayTheme) -> ThemeTokens {
    match theme {
        OverlayTheme::Dark => ThemeTokens {
            bg_rgb: "13, 16, 25",
            border: "rgba(148, 163, 184, 0.24)",
            accent: "#f59e0b",
            accent_soft: "rgba(245, 158, 11, 0.22)",
            accent_hover: "rgba(245, 158, 11, 0.16)",
            accent_text: "#fde68a",
            text: "#f1f5f9",
            muted: "#94a3b8",
            card_bg: "linear-gradient(180deg, #1d2334 0%, #10141f 100%)",
            row_bg: "rgba(22, 27, 40, 0.88)",
        },
        OverlayTheme::Classic => ThemeTokens {
            bg_rgb: "30, 21, 14",
            border: "rgba(217, 169, 89, 0.44)",
            accent: "#fbbf24",
            accent_soft: "rgba(251, 191, 36, 0.22)",
            accent_hover: "rgba(251, 191, 36, 0.16)",
            accent_text: "#fef3c7",
            text: "#fef3c7",
            muted: "#d6c19e",
            card_bg: "linear-gradient(180deg, #332418 0%, #1c130c 100%)",
            row_bg: "rgba(38, 27, 18, 0.90)",
        },
        OverlayTheme::Frost => ThemeTokens {
            bg_rgb: "12, 24, 40",
            border: "rgba(125, 211, 252, 0.34)",
            accent: "#38bdf8",
            accent_soft: "rgba(56, 189, 248, 0.22)",
            accent_hover: "rgba(56, 189, 248, 0.15)",
            accent_text: "#e0f2fe",
            text: "#e0f2fe",
            muted: "#93c5fd",
            card_bg: "linear-gradient(180deg, #1a314d 0%, #0f1d30 100%)",
            row_bg: "rgba(16, 33, 54, 0.88)",
        },
        OverlayTheme::Minimal => ThemeTokens {
            bg_rgb: "12, 12, 15",
            border: "rgba(255, 255, 255, 0.15)",
            accent: "#e2e8f0",
            accent_soft: "rgba(226, 232, 240, 0.18)",
            accent_hover: "rgba(226, 232, 240, 0.12)",
            accent_text: "#ffffff",
            text: "#f8fafc",
            muted: "#a1a1aa",
            card_bg: "linear-gradient(180deg, #1d1d22 0%, #121216 100%)",
            row_bg: "rgba(20, 20, 24, 0.85)",
        },
    }
}

pub fn register_provider(provider: &CssProvider) {
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

pub fn load_theme_css(provider: &CssProvider, theme: OverlayTheme, opacity: f64) {
    let t = tokens(theme);
    let alpha = opacity.clamp(0.35, 1.0);
    let panel_bg = format!("rgba({}, {:.3})", t.bg_rgb, alpha);
    let popup_bg = format!("rgba({}, {:.3})", t.bg_rgb, (alpha + 0.06).min(0.98));

    let css = format!(
        r#"
window.overlay-win {{
    background-color: transparent;
}}
.tabular-nums {{
    font-variant-numeric: tabular-nums;
    font-feature-settings: "tnum";
}}
.hud-bar {{
    background-color: {panel_bg};
    border: 1px solid {border};
    border-radius: 999px;
    padding: 4px 10px;
    color: {text};
    font-family: "Inter", "JetBrains Mono", sans-serif;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.36);
}}
.hud-panel {{
    background-color: {panel_bg};
    border: 1px solid {border};
    border-radius: 13px;
    padding: 10px 12px;
    color: {text};
    font-family: "Inter", "JetBrains Mono", sans-serif;
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.44);
}}
.hud-odds-banner {{
    background-color: {panel_bg};
    border: 1px solid {border};
    border-radius: 14px;
    padding: 6px 16px;
    color: {text};
    font-family: "Inter", "JetBrains Mono", sans-serif;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.42);
}}
.hud-odds-compact {{
    padding: 4px 14px;
    border-radius: 999px;
}}
.hud-chip-btn {{
    background-color: rgba(255, 255, 255, 0.08);
    border: 1px solid {border};
    border-radius: 999px;
    padding: 2px 10px;
    min-height: 22px;
    min-width: 0px;
    font-size: 10.5px;
    font-weight: 700;
    color: {text};
    transition: border-color 140ms ease, background-color 140ms ease;
}}
.hud-chip-btn:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.hud-chip-active {{
    background-color: {accent_soft};
    border-color: {accent};
    color: {accent_text};
}}
.hud-close-btn {{
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid {border};
    border-radius: 999px;
    color: {muted};
    font-size: 11px;
    font-weight: 800;
    min-width: 22px;
    min-height: 22px;
    padding: 0px 5px;
    transition: border-color 140ms ease, background-color 140ms ease, color 140ms ease;
}}
.hud-close-btn:hover {{
    border-color: #f87171;
    background-color: rgba(239, 68, 68, 0.24);
    color: #fecaca;
}}
.hover-popup {{
    background-color: {popup_bg};
    border: 1px solid {accent};
    border-radius: 14px;
    padding: 10px 12px;
    color: {text};
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.62);
    font-family: "Inter", "JetBrains Mono", sans-serif;
}}
.pin-badge {{
    background-color: {accent_soft};
    border: 1px solid {accent};
    border-radius: 4px;
    color: {accent_text};
    font-size: 8.5px;
    font-weight: 800;
    padding: 1px 5px;
}}
.h2h-badge {{
    background-color: rgba(255, 255, 255, 0.08);
    border: 1px solid {border};
    border-radius: 4px;
    color: {text};
    font-size: 9px;
    font-weight: 700;
    padding: 1px 5px;
    font-variant-numeric: tabular-nums;
}}

/* --- Visual Hearthstone Cards --- */
.hs-card {{
    background: {card_bg};
    border: 2px solid {border};
    border-radius: 11px;
    padding: 4px;
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.38);
    transition: border-color 140ms ease, box-shadow 140ms ease;
}}
.hs-card:hover {{
    border-color: {accent};
}}
.hs-card-taunt {{
    border-color: #cbd5e1;
}}
.hs-card-golden {{
    border: 2px solid #fbbf24;
    background: linear-gradient(180deg, #3f2f08 0%, #1c1506 100%);
    box-shadow: 0 0 12px rgba(251, 191, 36, 0.45);
}}
.hs-card-ds {{
    box-shadow: 0 0 10px rgba(56, 189, 248, 0.58);
}}
.hs-card-golden.hs-card-ds {{
    box-shadow: 0 0 12px rgba(251, 191, 36, 0.50), 0 0 8px rgba(56, 189, 248, 0.65);
}}
.hs-card-name {{
    background-color: rgba(9, 12, 20, 0.90);
    border-radius: 5px;
    padding: 2px 4px;
    font-size: 9.5px;
    font-weight: 700;
    color: #f8fafc;
}}
.hs-card-text {{
    font-size: 8.5px;
    color: {muted};
    padding: 0px 2px;
}}
.hs-stat-atk {{
    background: linear-gradient(180deg, #f59e0b 0%, #b45309 100%);
    border: 1.5px solid #fef3c7;
    border-radius: 999px;
    color: #ffffff;
    font-weight: 800;
    font-size: 10.5px;
    padding: 0px 6px;
    font-variant-numeric: tabular-nums;
}}
.hs-stat-hp {{
    background: linear-gradient(180deg, #ef4444 0%, #991b1b 100%);
    border: 1.5px solid #fecaca;
    border-radius: 999px;
    color: #ffffff;
    font-weight: 800;
    font-size: 10.5px;
    padding: 0px 6px;
    font-variant-numeric: tabular-nums;
}}
.hs-tier-pip {{
    background: linear-gradient(180deg, #fde68a 0%, #d97706 100%);
    border: 1px solid #fffbeb;
    border-radius: 999px;
    color: #1c1917;
    font-weight: 800;
    font-size: 9px;
    padding: 0px 5px;
    font-variant-numeric: tabular-nums;
}}
.hs-pin-pip {{
    background-color: {accent};
    border-radius: 999px;
    color: #0f172a;
    font-weight: 900;
    font-size: 8.5px;
    padding: 0px 5px;
}}
.hs-kw-pill {{
    background-color: rgba(56, 189, 248, 0.22);
    border: 1px solid rgba(125, 211, 252, 0.42);
    border-radius: 4px;
    color: #bae6fd;
    font-size: 8px;
    font-weight: 700;
    padding: 0px 3px;
}}
.hs-tribe-mini {{
    font-size: 8px;
    color: {accent_text};
    font-weight: 700;
}}

/* --- Typography & Badges --- */
.hud-title {{ font-weight: 700; font-size: 12px; color: {text}; }}
.hud-muted {{ font-size: 10px; color: {muted}; }}
.hud-timer {{
    font-size: 11.5px;
    font-weight: 700;
    color: {accent};
    font-variant-numeric: tabular-nums;
}}
.hud-timer-alert {{
    font-size: 11.5px;
    font-weight: 800;
    color: #f87171;
    font-variant-numeric: tabular-nums;
}}
.phase-pill {{
    background-color: {accent_soft};
    border: 1px solid {border};
    border-radius: 999px;
    padding: 1px 7px;
    font-size: 10px;
    font-weight: 700;
    color: {accent_text};
}}
.phase-combat {{
    background-color: rgba(239, 68, 68, 0.30);
    border-color: rgba(248, 113, 113, 0.58);
    color: #fecaca;
}}
.phase-recruit {{
    background-color: rgba(16, 185, 129, 0.24);
    border-color: rgba(52, 211, 153, 0.50);
    color: #a7f3d0;
}}
.odds-win {{
    color: #34d399;
    font-weight: 800;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
}}
.odds-tie {{
    color: #fbbf24;
    font-weight: 800;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
}}
.odds-loss {{
    color: #f87171;
    font-weight: 800;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
}}
.odds-meta {{
    color: {muted};
    font-size: 10px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
}}
.odds-stat-pill {{
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid {border};
    border-radius: 999px;
    padding: 1px 7px;
    font-size: 9.5px;
    font-weight: 700;
    color: {muted};
    font-variant-numeric: tabular-nums;
}}
.odds-lethal-for {{
    background-color: rgba(16, 185, 129, 0.22);
    border-color: rgba(52, 211, 153, 0.58);
    color: #a7f3d0;
}}
.odds-lethal-against {{
    background-color: rgba(239, 68, 68, 0.24);
    border-color: rgba(248, 113, 113, 0.65);
    color: #fecaca;
}}
.odds-engine-pill {{
    background-color: {accent_soft};
    border-color: {border};
    color: {accent_text};
}}
.section-hdr {{
    font-size: 10px;
    font-weight: 800;
    letter-spacing: 0.08em;
    color: {accent};
    margin-bottom: 2px;
}}

/* --- Opponent Tile Rows --- */
.minion-row {{
    background-color: {row_bg};
    border: 1px solid {border};
    border-radius: 7px;
    padding: 0px;
    margin-bottom: 2px;
    font-size: 10.5px;
}}
.minion-row-golden {{
    border-color: rgba(251, 191, 36, 0.78);
}}
.minion-scrim {{
    background: linear-gradient(90deg, rgba(9, 12, 20, 0.92) 0%, rgba(9, 12, 20, 0.60) 58%, rgba(9, 12, 20, 0.92) 100%);
    border-radius: 6px;
    padding: 2px 6px;
}}
.tier-badge {{
    background-color: {accent_soft};
    color: {accent_text};
    border-radius: 4px;
    padding: 0px 4px;
    font-size: 9px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
}}
.tribe-pill-in {{
    background-color: rgba(16, 185, 129, 0.20);
    border: 1px solid rgba(52, 211, 153, 0.44);
    color: #a7f3d0;
    border-radius: 999px;
    padding: 1px 6px;
    font-size: 9.5px;
    font-weight: 700;
    transition: border-color 140ms ease, background-color 140ms ease;
}}
.tribe-pill-out {{
    background-color: rgba(239, 68, 68, 0.14);
    border: 1px solid rgba(248, 113, 113, 0.30);
    color: #fca5a5;
    border-radius: 999px;
    padding: 1px 6px;
    font-size: 9.5px;
}}
.kw-badge {{ color: #93c5fd; font-size: 9px; font-weight: 600; }}

/* --- Portrait Hitboxes --- */
.portrait-col {{ background-color: rgba(0, 0, 0, 0.006); }}
.portrait-col-preview {{
    background-color: {accent_hover};
    border: 1px dashed {accent};
    border-radius: 10px;
}}
.portrait-slot {{
    background-color: transparent;
    border-radius: 8px;
    border: 1.5px solid transparent;
    transition: border-color 120ms ease, background-color 120ms ease;
}}
.portrait-slot-preview {{ border: 1px dashed rgba(148, 163, 184, 0.44); }}
.portrait-slot-active {{
    border-color: transparent;
    background-color: transparent;
}}
.portrait-slot-next {{
    border-color: transparent;
}}
.portrait-side-pill {{
    background-color: rgba(11, 15, 25, 0.72);
    border: 1px solid {border};
    border-radius: 8px;
    padding: 3px 5px;
    box-shadow: 0 3px 10px rgba(0, 0, 0, 0.34);
    transition: border-color 120ms ease, background-color 120ms ease, box-shadow 120ms ease;
}}
.portrait-side-pill-next {{
    border-color: rgba(248, 113, 113, 0.78);
    background-color: rgba(45, 16, 20, 0.80);
}}
.portrait-side-pill-active {{
    border-color: {accent};
    background-color: rgba(18, 22, 34, 0.92);
    box-shadow: 0 0 12px {accent_soft};
}}
.portrait-seen-chip {{
    background-color: rgba(11, 15, 25, 0.90);
    border: 1px solid rgba(56, 189, 248, 0.72);
    border-radius: 4px;
    color: #7dd3fc;
    font-size: 8.5px;
    font-weight: 800;
    padding: 0px 3px;
    font-variant-numeric: tabular-nums;
}}
.portrait-tribe-chip {{
    background-color: rgba(11, 15, 25, 0.88);
    border: 1px solid {border};
    border-radius: 4px;
    color: {accent_text};
    font-size: 8px;
    font-weight: 700;
    padding: 0px 3px;
}}

/* --- Filter Chips & Panel --- */
.filter-chip {{
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid {border};
    border-radius: 999px;
    padding: 1px 7px;
    min-height: 21px;
    font-size: 9.5px;
    font-weight: 700;
    color: {text};
    transition: border-color 120ms ease, background-color 120ms ease;
}}
.filter-chip:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.filter-chip-active {{
    background-color: {accent_soft};
    border-color: {accent};
    color: {accent_text};
}}
.effect-select-btn {{
    background-color: rgba(255, 255, 255, 0.07);
    border: 1px solid {border};
    border-radius: 8px;
    padding: 4px 10px;
    min-height: 26px;
    font-size: 10.5px;
    font-weight: 700;
    color: {text};
    transition: border-color 140ms ease, background-color 140ms ease;
}}
.effect-select-btn:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.effect-select-active {{
    background-color: {accent_soft};
    border-color: {accent};
    color: {accent_text};
}}
.effect-select-menu {{
    background-color: {popup_bg};
    border: 1px solid {border};
    border-radius: 9px;
    padding: 4px;
}}
.effect-option-btn {{
    background-color: transparent;
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 3px 7px;
    min-height: 22px;
    font-size: 10px;
    font-weight: 600;
    color: {text};
    transition: background-color 120ms ease, border-color 120ms ease;
}}
.effect-option-btn:hover {{
    background-color: {accent_hover};
    border-color: {border};
}}
.effect-option-active {{
    background-color: {accent_soft};
    border-color: {accent};
    color: {accent_text};
    font-weight: 800;
}}
.tier-pill-btn {{
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid {border};
    border-radius: 999px;
    padding: 2px 6px;
    font-size: 9.5px;
    font-weight: 700;
    min-height: 22px;
    color: {text};
    transition: border-color 120ms ease, background-color 120ms ease;
}}
.tier-pill-btn:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.tier-pill-active {{
    background-color: {accent_soft};
    border-color: {accent};
    color: {accent_text};
}}
.settings-group {{
    background-color: alpha(currentColor, 0.045);
    border: 1px solid alpha(currentColor, 0.10);
    border-radius: 10px;
    padding: 10px 12px;
}}
.stat-card {{
    background-color: alpha(currentColor, 0.06);
    border: 1px solid alpha(currentColor, 0.09);
    border-radius: 10px;
    padding: 10px 14px;
    font-variant-numeric: tabular-nums;
}}
.recap-game-row {{
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px solid transparent;
    font-size: 10.5px;
    background-color: rgba(255, 255, 255, 0.05);
    margin-bottom: 2px;
    font-variant-numeric: tabular-nums;
    transition: border-color 120ms ease, background-color 120ms ease;
}}
.recap-game-row:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.quit-btn {{
    border-color: rgba(248, 113, 113, 0.45);
    color: #fca5a5;
}}
.quit-btn:hover {{
    background-color: rgba(239, 68, 68, 0.22);
    border-color: #f87171;
}}

/* --- Hero Select (Mulligan) Tier & Pick-Rate Overlay --- */
.hero-select-card {{
    background-color: {popup_bg};
    border: 1.5px solid {border};
    border-radius: 12px;
    padding: 8px 11px;
    color: {text};
    font-family: "Inter", "JetBrains Mono", sans-serif;
    box-shadow: 0 10px 26px rgba(0, 0, 0, 0.52);
    font-variant-numeric: tabular-nums;
}}
.hero-select-best {{
    border-color: #fbbf24;
    box-shadow: 0 0 16px rgba(251, 191, 36, 0.36), 0 10px 26px rgba(0, 0, 0, 0.55);
}}
.hero-tier-badge {{
    border-radius: 6px;
    padding: 1px 7px;
    font-size: 12px;
    font-weight: 900;
    min-width: 24px;
}}
.hero-tier-s {{
    background: linear-gradient(180deg, #fbbf24 0%, #d97706 100%);
    color: #1c1917;
}}
.hero-tier-a {{
    background: linear-gradient(180deg, #34d399 0%, #059669 100%);
    color: #052e16;
}}
.hero-tier-b {{
    background: linear-gradient(180deg, #38bdf8 0%, #0284c7 100%);
    color: #082f49;
}}
.hero-tier-c {{
    background-color: rgba(148, 163, 184, 0.32);
    border: 1px solid rgba(148, 163, 184, 0.45);
    color: #e2e8f0;
}}
.hero-tier-d {{
    background-color: rgba(248, 113, 113, 0.28);
    border: 1px solid rgba(248, 113, 113, 0.55);
    color: #fecaca;
}}
.hero-best-pip {{
    background-color: rgba(251, 191, 36, 0.22);
    border: 1px solid rgba(251, 191, 36, 0.72);
    border-radius: 4px;
    color: #fde68a;
    font-size: 8.5px;
    font-weight: 800;
    padding: 1px 5px;
}}
.hero-armor-pip {{
    background-color: rgba(148, 163, 184, 0.22);
    border: 1px solid rgba(203, 213, 225, 0.40);
    border-radius: 999px;
    color: #e2e8f0;
    font-size: 9.5px;
    font-weight: 700;
    padding: 0px 6px;
    font-variant-numeric: tabular-nums;
}}
.hero-stat-primary {{
    font-size: 13px;
    font-weight: 800;
    color: {text};
    font-variant-numeric: tabular-nums;
}}
.hero-stat-lbl {{
    font-size: 8.5px;
    font-weight: 700;
    letter-spacing: 0.05em;
    color: {muted};
}}
.hero-list-row {{
    background-color: alpha(currentColor, 0.045);
    border: 1px solid alpha(currentColor, 0.08);
    border-radius: 9px;
    padding: 5px 10px;
    font-variant-numeric: tabular-nums;
}}

/* --- Buff & Extra Gold Tracker Pills --- */
.buff-bar {{
    background-color: {panel_bg};
    border: 1px solid {border};
    border-radius: 999px;
    padding: 3px 6px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.36);
}}
.buff-pill {{
    background-color: rgba(255, 255, 255, 0.06);
    border: 1px solid {border};
    border-radius: 999px;
    padding: 2px 9px;
    font-size: 10.5px;
    font-weight: 800;
    color: {text};
    font-variant-numeric: tabular-nums;
    transition: border-color 140ms ease, background-color 140ms ease;
}}
.buff-pill:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.buff-pill-active {{
    border-color: {accent};
    background-color: {accent_soft};
    color: {accent_text};
}}
.buff-pill-gold {{
    border-color: rgba(251, 191, 36, 0.72);
    background-color: rgba(251, 191, 36, 0.20);
    color: #fde68a;
}}
.buff-pill-spell {{
    border-color: rgba(167, 139, 250, 0.65);
    background-color: rgba(139, 92, 246, 0.20);
    color: #ddd6fe;
}}
.buff-pill-gem {{
    border-color: rgba(251, 146, 60, 0.65);
    background-color: rgba(234, 88, 12, 0.20);
    color: #fed7aa;
}}
.buff-pill-undead {{
    border-color: rgba(45, 212, 191, 0.65);
    background-color: rgba(13, 148, 136, 0.22);
    color: #99f6e4;
}}
.buff-popup {{
    background-color: {popup_bg};
    border: 1px solid {accent};
    border-radius: 13px;
    padding: 10px 12px;
    color: {text};
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.62);
    font-family: "Inter", "JetBrains Mono", sans-serif;
}}

/* --- Meta Comps Tier List --- */
.comp-list-row {{
    background-color: alpha(currentColor, 0.045);
    border: 1px solid alpha(currentColor, 0.09);
    border-radius: 10px;
    padding: 7px 10px;
    font-variant-numeric: tabular-nums;
    transition: border-color 120ms ease, background-color 120ms ease;
}}
.comp-list-row:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.comp-list-row-selected {{
    border-color: {accent};
    background-color: {accent_soft};
}}
.comp-ov-row {{
    background-color: rgba(255, 255, 255, 0.045);
    border: 1px solid {border};
    border-radius: 9px;
    padding: 6px 8px;
    font-variant-numeric: tabular-nums;
    transition: border-color 120ms ease, background-color 120ms ease;
}}
.comp-ov-row:hover {{
    border-color: {accent};
    background-color: {accent_hover};
}}
.comp-ov-row-selected {{
    border-color: {accent};
    background-color: {accent_soft};
}}
.comp-detail-card {{
    background-color: alpha(currentColor, 0.04);
    border: 1px solid alpha(currentColor, 0.10);
    border-radius: 12px;
    padding: 12px 14px;
    font-variant-numeric: tabular-nums;
}}
.comp-tribe-chip {{
    background-color: rgba(255, 255, 255, 0.08);
    border: 1px solid {border};
    border-radius: 999px;
    color: {accent_text};
    font-size: 8.5px;
    font-weight: 700;
    padding: 0px 6px;
}}
.comp-out-chip {{
    background-color: rgba(239, 68, 68, 0.16);
    border: 1px solid rgba(248, 113, 113, 0.38);
    border-radius: 999px;
    color: #fca5a5;
    font-size: 8px;
    font-weight: 800;
    padding: 0px 5px;
}}
.comp-row-dim {{
    opacity: 0.62;
}}
.comp-diff-easy {{
    background-color: rgba(16, 185, 129, 0.20);
    border: 1px solid rgba(52, 211, 153, 0.45);
    border-radius: 999px;
    color: #a7f3d0;
    font-size: 8.5px;
    font-weight: 700;
    padding: 0px 6px;
}}
.comp-diff-medium {{
    background-color: rgba(245, 158, 11, 0.20);
    border: 1px solid rgba(251, 191, 36, 0.45);
    border-radius: 999px;
    color: #fde68a;
    font-size: 8.5px;
    font-weight: 700;
    padding: 0px 6px;
}}
.comp-diff-hard {{
    background-color: rgba(239, 68, 68, 0.20);
    border: 1px solid rgba(248, 113, 113, 0.45);
    border-radius: 999px;
    color: #fecaca;
    font-size: 8.5px;
    font-weight: 700;
    padding: 0px 6px;
}}
.comp-status-core {{
    background-color: rgba(251, 191, 36, 0.22);
    border: 1px solid rgba(251, 191, 36, 0.55);
    border-radius: 4px;
    color: #fde68a;
    font-size: 8.5px;
    font-weight: 800;
    padding: 1px 6px;
}}
.comp-status-timewarp {{
    background-color: rgba(168, 85, 247, 0.24);
    border: 1px solid rgba(192, 132, 252, 0.58);
    border-radius: 4px;
    color: #e9d5ff;
    font-size: 8.5px;
    font-weight: 800;
    padding: 1px 6px;
}}
.comp-status-addon {{
    background-color: rgba(56, 189, 248, 0.18);
    border: 1px solid rgba(125, 211, 252, 0.42);
    border-radius: 4px;
    color: #bae6fd;
    font-size: 8.5px;
    font-weight: 800;
    padding: 1px 6px;
}}
.comp-status-cycle {{
    background-color: rgba(148, 163, 184, 0.20);
    border: 1px solid rgba(148, 163, 184, 0.40);
    border-radius: 4px;
    color: #cbd5e1;
    font-size: 8.5px;
    font-weight: 800;
    padding: 1px 6px;
}}
.comp-tip-box {{
    background-color: rgba(255, 255, 255, 0.045);
    border: 1px solid {border};
    border-left: 3px solid {accent};
    border-radius: 8px;
    padding: 7px 10px;
    font-size: 10.5px;
    color: {text};
}}
.comp-commit-lbl {{
    font-size: 10px;
    font-weight: 700;
    color: {accent_text};
}}
"#,
        panel_bg = panel_bg,
        popup_bg = popup_bg,
        border = t.border,
        accent = t.accent,
        accent_soft = t.accent_soft,
        accent_hover = t.accent_hover,
        accent_text = t.accent_text,
        text = t.text,
        muted = t.muted,
        card_bg = t.card_bg,
        row_bg = t.row_bg,
    );

    provider.load_from_string(&css);
}
