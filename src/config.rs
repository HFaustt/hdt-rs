use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayPosition {
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl Default for OverlayPosition {
    fn default() -> Self {
        Self::TopRight
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayTheme {
    Dark,
    Classic,
    Frost,
    Minimal,
}

impl Default for OverlayTheme {
    fn default() -> Self {
        Self::Dark
    }
}

impl OverlayTheme {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Classic => "Classic",
            Self::Frost => "Frost",
            Self::Minimal => "Minimal",
        }
    }
}

fn default_true() -> bool {
    true
}
fn default_delay_ms() -> u64 {
    100
}
fn default_alert_secs() -> u64 {
    30
}
fn default_col_x() -> f64 {
    0.092
}
fn default_col_y() -> f64 {
    0.175
}
fn default_col_w() -> f64 {
    0.048
}
fn default_col_h() -> f64 {
    0.675
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub hearthstone_dir: PathBuf,
    pub hearthstone_logs_dir: PathBuf,
    pub hearthstone_appdata_dir: PathBuf,
    pub local_card_defs_path: Option<PathBuf>,
    pub overlay_position: OverlayPosition,
    pub overlay_opacity: f64,
    pub click_through: bool,
    pub sim_iterations: usize,
    pub auto_manage_log_config: bool,
    pub auto_fetch_cards: bool,
    pub show_lobby_in_overlay: bool,
    #[serde(default = "default_true")]
    pub show_opponent_board_hud: bool,
    #[serde(default = "default_true")]
    pub show_friendly_board_hud: bool,
    #[serde(default = "default_true")]
    pub show_turn_timer: bool,
    #[serde(default = "default_true")]
    pub only_show_over_hearthstone: bool,
    #[serde(default = "default_true")]
    pub interactive_lobby_hover: bool,

    // --- Original HDT Battlegrounds Parity Options ---
    #[serde(default)]
    pub overlay_theme: OverlayTheme,
    #[serde(default = "default_true")]
    pub show_bobs_buddy_during_combat: bool,
    #[serde(default = "default_true")]
    pub show_bobs_buddy_during_shopping: bool,
    #[serde(default = "default_true")]
    pub show_leaderboard_tier_and_tribe: bool,
    #[serde(default)]
    pub always_show_tier_and_tribe: bool,
    #[serde(default = "default_delay_ms")]
    pub overlay_mouseover_trigger_delay_ms: u64,
    #[serde(default = "default_true")]
    pub show_minion_browser_button: bool,
    #[serde(default)]
    pub show_tavern_tier_7: bool,
    #[serde(default)]
    pub pinned_minions: Vec<String>,
    #[serde(default = "default_true")]
    pub show_session_recap_between_games: bool,
    #[serde(default)]
    pub show_session_recap_in_game: bool,
    #[serde(default = "default_true")]
    pub show_session_recap_latest_games: bool,
    #[serde(default = "default_true")]
    pub show_session_recap_tribes_available: bool,
    #[serde(default = "default_true")]
    pub show_session_recap_tribes_banned: bool,
    #[serde(default)]
    pub hide_timers: bool,
    #[serde(default = "default_true")]
    pub timer_alert: bool,
    #[serde(default = "default_alert_secs")]
    pub timer_alert_seconds: u64,

    // Saved portrait hover column bounds (fraction of screen width/height)
    #[serde(default = "default_col_x")]
    pub portrait_col_x: f64,
    #[serde(default = "default_col_y")]
    pub portrait_col_y: f64,
    #[serde(default = "default_col_w")]
    pub portrait_col_w: f64,
    #[serde(default = "default_col_h")]
    pub portrait_col_h: f64,

    pub poll_interval_ms: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));

        let prefix = detect_battlenet_prefix(&home);
        let hearthstone_dir = prefix.join("drive_c/Program Files (x86)/Hearthstone");
        let hearthstone_logs_dir = hearthstone_dir.join("Logs");
        let hearthstone_appdata_dir =
            detect_wine_user_dir(&prefix).join("AppData/Local/Blizzard/Hearthstone");
        let local_card_defs_path = detect_hdt_card_defs(&prefix);

        Self {
            hearthstone_dir,
            hearthstone_logs_dir,
            hearthstone_appdata_dir,
            local_card_defs_path,
            overlay_position: OverlayPosition::TopRight,
            overlay_opacity: 0.92,
            click_through: true,
            sim_iterations: 2000,
            auto_manage_log_config: true,
            auto_fetch_cards: true,
            show_lobby_in_overlay: true,
            show_opponent_board_hud: true,
            show_friendly_board_hud: true,
            show_turn_timer: true,
            only_show_over_hearthstone: true,
            interactive_lobby_hover: true,
            overlay_theme: OverlayTheme::Dark,
            show_bobs_buddy_during_combat: true,
            show_bobs_buddy_during_shopping: true,
            show_leaderboard_tier_and_tribe: true,
            always_show_tier_and_tribe: false,
            overlay_mouseover_trigger_delay_ms: 250,
            show_minion_browser_button: true,
            show_tavern_tier_7: false,
            pinned_minions: Vec::new(),
            show_session_recap_between_games: true,
            show_session_recap_in_game: false,
            show_session_recap_latest_games: true,
            show_session_recap_tribes_available: true,
            show_session_recap_tribes_banned: true,
            hide_timers: false,
            timer_alert: true,
            timer_alert_seconds: 30,
            portrait_col_x: default_col_x(),
            portrait_col_y: default_col_y(),
            portrait_col_w: default_col_w(),
            portrait_col_h: default_col_h(),
            poll_interval_ms: 100,
        }
    }
}

fn detect_battlenet_prefix(home: &Path) -> PathBuf {
    let candidates = [
        home.join("Games/battlenet"),
        home.join("Games/battle-net"),
        home.join(".wine"),
    ];
    for c in candidates {
        if c.join("drive_c/Program Files (x86)/Hearthstone").exists() {
            return c;
        }
    }
    home.join("Games/battlenet")
}

fn detect_wine_user_dir(prefix: &Path) -> PathBuf {
    let users = prefix.join("drive_c/users");
    if let Ok(user) = std::env::var("USER") {
        let candidate = users.join(&user);
        if candidate.exists() {
            return candidate;
        }
    }
    let steamuser = users.join("steamuser");
    if steamuser.exists() {
        return steamuser;
    }
    if let Ok(entries) = fs::read_dir(&users) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_s = name.to_string_lossy();
            if name_s != "Public" && name_s != "Default" && entry.path().is_dir() {
                return entry.path();
            }
        }
    }
    users.join("steamuser")
}

fn detect_hdt_card_defs(prefix: &Path) -> Option<PathBuf> {
    let user_dir = detect_wine_user_dir(prefix);
    let candidate =
        user_dir.join("AppData/Roaming/HearthstoneDeckTracker/CardDefs/CardDefs.base.xml");
    if candidate.exists() {
        Some(candidate)
    } else {
        None
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("hdt-rs");
        }
    }
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    home.join(".config/hdt-rs")
}

pub fn data_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("hdt-rs");
        }
    }
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    home.join(".local/share/hdt-rs")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

impl AppConfig {
    pub fn load_or_create() -> Self {
        let path = config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(cfg) = toml::from_str::<AppConfig>(&text) {
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("create config dir: {e}"))?;
        let text = toml::to_string_pretty(self).map_err(|e| format!("serialize config: {e}"))?;
        fs::write(config_path(), text).map_err(|e| format!("write config: {e}"))?;
        Ok(())
    }

    pub fn log_config_path(&self) -> PathBuf {
        self.hearthstone_appdata_dir.join("log.config")
    }

    pub fn client_config_path(&self) -> PathBuf {
        self.hearthstone_dir.join("client.config")
    }

    pub fn toggle_pin_minion(&mut self, card_id: &str) {
        if let Some(pos) = self.pinned_minions.iter().position(|id| id == card_id) {
            self.pinned_minions.remove(pos);
        } else {
            self.pinned_minions.push(card_id.to_string());
        }
        let _ = self.save();
    }
}

const REQUIRED_LOG_SECTIONS: &[(&str, bool)] = &[
    ("Achievements", false),
    ("Arena", false),
    ("FullScreenFX", false),
    ("LoadingScreen", false),
    ("Power", true),
];

pub fn ensure_hearthstone_log_configs(cfg: &AppConfig) -> Result<Vec<String>, String> {
    let mut actions = Vec::new();

    if !cfg.hearthstone_appdata_dir.exists() {
        actions.push(format!(
            "Skipped log.config: {} does not exist",
            cfg.hearthstone_appdata_dir.display()
        ));
    } else {
        let log_cfg_path = cfg.log_config_path();
        let existing = fs::read_to_string(&log_cfg_path).unwrap_or_default();
        let mut needs_write = existing.trim().is_empty();

        for (section, verbose) in REQUIRED_LOG_SECTIONS {
            let header = format!("[{section}]");
            if !existing.contains(&header) {
                needs_write = true;
                break;
            }
            if *verbose && !section_has_kv(&existing, section, "Verbose", "True") {
                needs_write = true;
                break;
            }
            if !section_has_kv(&existing, section, "FilePrinting", "True") {
                needs_write = true;
                break;
            }
        }

        if needs_write {
            let content = build_log_config(&existing);
            fs::write(&log_cfg_path, content)
                .map_err(|e| format!("write {}: {e}", log_cfg_path.display()))?;
            actions.push(format!("Updated {}", log_cfg_path.display()));
        } else {
            actions.push("log.config is up to date".to_string());
        }
    }

    if !cfg.hearthstone_dir.exists() {
        actions.push(format!(
            "Skipped client.config: {} does not exist",
            cfg.hearthstone_dir.display()
        ));
    } else {
        let client_cfg_path = cfg.client_config_path();
        let existing = fs::read_to_string(&client_cfg_path).unwrap_or_default();
        if !section_has_kv(&existing, "Log", "FileSizeLimit.Int", "-1") {
            let mut content = existing.trim_end().to_string();
            if content.contains("[Log]") {
                let mut out = String::new();
                let mut in_log = false;
                let mut replaced = false;
                for line in existing.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with('[') && trimmed.ends_with(']') {
                        if in_log && !replaced {
                            out.push_str("FileSizeLimit.Int=-1\n");
                            replaced = true;
                        }
                        in_log = trimmed == "[Log]";
                    }
                    if in_log && trimmed.starts_with("FileSizeLimit.Int") {
                        out.push_str("FileSizeLimit.Int=-1\n");
                        replaced = true;
                        continue;
                    }
                    out.push_str(line.trim_end_matches('\r'));
                    out.push('\n');
                }
                if in_log && !replaced {
                    out.push_str("FileSizeLimit.Int=-1\n");
                }
                content = out;
            } else {
                if !content.is_empty() {
                    content.push('\n');
                }
                content.push_str("[Log]\nFileSizeLimit.Int=-1\n");
            }
            fs::write(&client_cfg_path, content)
                .map_err(|e| format!("write {}: {e}", client_cfg_path.display()))?;
            actions.push(format!("Updated {}", client_cfg_path.display()));
        } else {
            actions.push("client.config is up to date".to_string());
        }
    }

    Ok(actions)
}

fn section_has_kv(text: &str, section: &str, key: &str, val: &str) -> bool {
    let target = format!("[{section}]");
    let mut in_section = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_section = trimmed == target;
            continue;
        }
        if in_section {
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) && v.trim().eq_ignore_ascii_case(val) {
                    return true;
                }
            }
        }
    }
    false
}

fn build_log_config(existing: &str) -> String {
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let mut cur_idx: Option<usize> = None;

    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let name = trimmed[1..trimmed.len() - 1].to_string();
            if let Some(pos) = sections.iter().position(|(n, _)| n == &name) {
                cur_idx = Some(pos);
            } else {
                sections.push((name, Vec::new()));
                cur_idx = Some(sections.len() - 1);
            }
        } else if let Some((k, v)) = trimmed.split_once('=') {
            if let Some(idx) = cur_idx {
                let key = k.trim().to_string();
                let val = v.trim().to_string();
                let kvs = &mut sections[idx].1;
                if let Some(entry) = kvs.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(&key)) {
                    entry.1 = val;
                } else {
                    kvs.push((key, val));
                }
            }
        }
    }

    for (name, verbose) in REQUIRED_LOG_SECTIONS {
        let pos = match sections.iter().position(|(n, _)| n == name) {
            Some(p) => p,
            None => {
                sections.push(((*name).to_string(), Vec::new()));
                sections.len() - 1
            }
        };
        let defaults = [
            ("LogLevel", "1"),
            ("FilePrinting", "True"),
            ("ConsolePrinting", "False"),
            ("ScreenPrinting", "False"),
            ("Verbose", if *verbose { "True" } else { "False" }),
        ];
        let kvs = &mut sections[pos].1;
        for (dk, dv) in defaults {
            if let Some(entry) = kvs.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(dk)) {
                if dk == "FilePrinting" || dk == "LogLevel" || (dk == "Verbose" && *verbose) {
                    entry.1 = dv.to_string();
                }
            } else {
                kvs.push((dk.to_string(), dv.to_string()));
            }
        }
    }

    let mut out = String::new();
    for (name, kvs) in sections {
        out.push('[');
        out.push_str(&name);
        out.push_str("]\r\n");
        for (k, v) in kvs {
            out.push_str(&k);
            out.push('=');
            out.push_str(&v);
            out.push_str("\r\n");
        }
    }
    out
}

pub fn logs_dir_size_bytes(logs_dir: &Path) -> u64 {
    fn walk(p: &Path) -> u64 {
        let mut total = 0;
        if let Ok(entries) = fs::read_dir(p) {
            for e in entries.flatten() {
                let path = e.path();
                if path.is_dir() {
                    total += walk(&path);
                } else if let Ok(meta) = e.metadata() {
                    total += meta.len();
                }
            }
        }
        total
    }
    walk(logs_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_log_config_preserves_custom_and_sets_power_verbose() {
        let input = "[Custom]\nFoo=Bar\n[Power]\nLogLevel=1\nFilePrinting=True\nVerbose=False\n";
        let out = build_log_config(input);
        assert!(out.contains("[Custom]"));
        assert!(out.contains("Foo=Bar"));
        assert!(section_has_kv(&out, "Power", "Verbose", "True"));
        assert!(section_has_kv(&out, "LoadingScreen", "FilePrinting", "True"));
    }
}
