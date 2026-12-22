mod art_cache;
mod bobs_buddy;
mod card_defs;
mod comp_stats;
mod config;
mod hero_stats;
mod history;
mod log_parser;
mod simulator;
mod state;
mod tailer;
mod ui;

use card_defs::CardDb;
use config::{ensure_hearthstone_log_configs, logs_dir_size_bytes, AppConfig};
use history::MatchHistory;
use std::path::PathBuf;
use tailer::replay_power_log;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let Some(flag) = args.first().map(|s| s.as_str()) {
        match flag {
            "--help" | "-h" => {
                println!("hdt-rs — Native Linux / Hyprland Hearthstone Battlegrounds companion");
                println!("Usage:");
                println!("  hdt-rs                    Launch GTK4 layer-shell overlay & control panel");
                println!("  hdt-rs --check-config     Verify paths, log.config, client.config, CardDefs");
                println!("  hdt-rs --refresh-cards    Fetch latest cards.json from HearthstoneJSON");
                println!("  hdt-rs --refresh-heroes   Fetch latest BG hero tier/pick-rate stats");
                println!("  hdt-rs --refresh-comps    Fetch latest BG meta comps tier list");
                println!("  hdt-rs --replay <file>    Offline replay of a Hearthstone Power.log");
                return;
            }
            "--check-config" => {
                let cfg = AppConfig::load_readonly();
                println!("Config path: {}", config::config_path().display());
                println!(
                    "Hearthstone dir: {} ({})",
                    cfg.hearthstone_dir.display(),
                    if cfg.hearthstone_dir.exists() { "ok" } else { "missing" }
                );
                println!(
                    "Logs dir: {} ({:.1} MB, {})",
                    cfg.hearthstone_logs_dir.display(),
                    logs_dir_size_bytes(&cfg.hearthstone_logs_dir) as f64 / (1024.0 * 1024.0),
                    if cfg.hearthstone_logs_dir.exists() { "ok" } else { "missing" }
                );
                println!("Local CardDefs: {:?}", cfg.local_card_defs_path);
                match ensure_hearthstone_log_configs(&cfg) {
                    Ok(actions) => {
                        for a in actions {
                            println!("  [ok] {a}");
                        }
                    }
                    Err(e) => eprintln!("  [err] {e}"),
                }
                match CardDb::load(cfg.local_card_defs_path.as_deref(), cfg.auto_fetch_cards) {
                    Ok(db) => println!(
                        "CardDb loaded: {} cards from {} (build {})",
                        db.len(),
                        db.source_label,
                        db.build
                    ),
                    Err(e) => eprintln!("CardDb error: {e}"),
                }
                match hero_stats::HeroStatsDb::load_or_fetch_sync(cfg.hero_stats_mmr_percentile) {
                    Ok(hdb) => println!(
                        "HeroStats loaded: {} heroes ({}, updated {})",
                        hdb.len(),
                        hdb.mmr_label(),
                        hdb.last_updated
                    ),
                    Err(e) => eprintln!("HeroStats warning: {e}"),
                }
                match comp_stats::CompStatsDb::load_or_fetch_sync() {
                    Ok(cdb) => println!(
                        "CompStats loaded: {} comps ({} games, updated {})",
                        cdb.len(),
                        cdb.total_data_points,
                        cdb.last_updated
                    ),
                    Err(e) => eprintln!("CompStats warning: {e}"),
                }
                return;
            }
            "--refresh-comps" => {
                match comp_stats::CompStatsDb::fetch_live() {
                    Ok(cdb) => println!(
                        "Refreshed {} comps ({} games, updated {})",
                        cdb.len(),
                        cdb.total_data_points,
                        cdb.last_updated
                    ),
                    Err(e) => {
                        eprintln!("Failed to refresh comp stats: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--refresh-heroes" => {
                let cfg = AppConfig::load_readonly();
                match hero_stats::HeroStatsDb::fetch_live(cfg.hero_stats_mmr_percentile) {
                    Ok(hdb) => println!(
                        "Refreshed {} heroes ({}, updated {})",
                        hdb.len(),
                        hdb.mmr_label(),
                        hdb.last_updated
                    ),
                    Err(e) => {
                        eprintln!("Failed to refresh hero stats: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--refresh-cards" => {
                match CardDb::refresh_from_network() {
                    Ok(db) => println!("Refreshed {} cards from {}", db.len(), db.source_label),
                    Err(e) => {
                        eprintln!("Failed to refresh cards: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--replay" => {
                let Some(path) = args.get(1) else {
                    eprintln!("Usage: hdt-rs --replay <path/to/Power.log>");
                    std::process::exit(2);
                };
                let cfg = AppConfig::load_readonly();
                let db = match CardDb::load(cfg.local_card_defs_path.as_deref(), cfg.auto_fetch_cards) {
                    Ok(db) => db,
                    Err(e) => {
                        eprintln!("Warning: CardDb failed to load ({e}); using raw CardIDs");
                        CardDb::default()
                    }
                };
                println!("Loaded {} cards ({})", db.len(), db.source_label);
                match replay_power_log(&PathBuf::from(path), &db, cfg.sim_iterations) {
                    Ok((tracker, hist)) => {
                        let snap = tracker.snapshot(&db);
                        println!("Session: {}", snap.active_log_session);
                        println!("Events parsed: {}", snap.lines_parsed);
                        println!(
                            "Battlegrounds: {} (Duos: {}) | Damage Cap: {:?}",
                            snap.is_battlegrounds, snap.is_duos, snap.damage_cap
                        );
                        println!("Available tribes: {:?}", snap.available_tribes);
                        println!("Banned tribes: {:?}", snap.banned_tribes);
                        println!("Phase: {:?} | Turn: {}", snap.phase, snap.turn);
                        println!(
                            "Local hero: {} ({}+{} HP, Tier {})",
                            snap.local_hero_name, snap.local_hp, snap.local_armor, snap.local_tech_level
                        );
                        println!("Lobby ({} players):", snap.lobby.len());
                        for p in &snap.lobby {
                            let h2h = if p.head_to_head != (0, 0, 0) {
                                format!(" | vs {}W-{}T-{}L", p.head_to_head.0, p.head_to_head.1, p.head_to_head.2)
                            } else {
                                String::new()
                            };
                            println!(
                                "  #{} {} — Tier {} | {} (+{}) HP | local={} | last_seen={:?} ({} minions){h2h}",
                                p.leaderboard_place,
                                p.name,
                                p.tech_level,
                                p.health,
                                p.armor,
                                p.is_local,
                                p.last_seen_turn,
                                p.last_seen_board.len()
                            );
                        }
                        println!("Last friendly board ({}):", snap.current_friendly_board.len());
                        for m in &snap.current_friendly_board {
                            println!("  [T{}] {} {}/{} {}", m.tech_level, m.name, m.atk, m.health, m.badges());
                        }
                        println!("Last opponent board ({}):", snap.current_opponent_board.len());
                        for m in &snap.current_opponent_board {
                            println!("  [T{}] {} {}/{} {}", m.tech_level, m.name, m.atk, m.health, m.badges());
                        }
                        if let Some(odds) = snap.last_combat_odds {
                            println!(
                                "Last combat odds ({} iters, {}): W {:.1}% / T {:.1}% / L {:.1}% | Avg {:+.1} dmg",
                                odds.iterations,
                                odds.engine,
                                odds.win_pct(),
                                odds.tie_pct(),
                                odds.loss_pct(),
                                odds.avg_damage()
                            );
                        }
                        println!("Matches recorded in replay: {}", hist.matches.len());
                        for m in &hist.matches {
                            println!(
                                "  Match: {} #{} T{} (Duos={})",
                                m.hero_name, m.placement, m.turns, m.is_duos
                            );
                        }
                    }
                    Err(e) => {
                        eprintln!("Replay error: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            other => {
                eprintln!("Unknown argument: {other}\nRun `hdt-rs --help` for usage.");
                std::process::exit(2);
            }
        }
    }

    let cfg = AppConfig::load_or_create();
    let db = CardDb::load(cfg.local_card_defs_path.as_deref(), cfg.auto_fetch_cards).unwrap_or_else(|e| {
        eprintln!("Warning: CardDb failed to load ({e}); starting with empty DB");
        CardDb::default()
    });
    let history = MatchHistory::load();
    ui::run_gui(cfg, db, history);
}
