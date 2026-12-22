use crate::config::data_dir;
use crate::simulator::CombatOdds;
use crate::state::{CombatPlayerBuffs, MinionSnapshot};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const MAX_CONSECUTIVE_FAILURES: u32 = 4;
const READ_TIMEOUT: Duration = Duration::from_secs(6);
const WARMUP_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_STDERR_LINES: usize = 16;

pub struct BobsBuddyClient {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout_rx: Option<Receiver<Result<String, String>>>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    consecutive_failures: u32,
    next_retry_at: Option<Instant>,
    permanently_disabled: bool,
    last_error: Option<String>,
    warmed_up: bool,
}

impl Default for BobsBuddyClient {
    fn default() -> Self {
        Self::new()
    }
}

impl BobsBuddyClient {
    pub fn new() -> Self {
        Self {
            child: None,
            stdin: None,
            stdout_rx: None,
            stderr_tail: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_STDERR_LINES))),
            consecutive_failures: 0,
            next_retry_at: None,
            permanently_disabled: false,
            last_error: None,
            warmed_up: false,
        }
    }

    pub fn bridge_exe_path() -> PathBuf {
        data_dir().join("bobsbuddy").join("BobsBuddyBridge.exe")
    }

    pub fn is_available() -> bool {
        Self::bridge_exe_path().exists()
    }

    pub fn status_label(&self) -> String {
        if self.permanently_disabled {
            match &self.last_error {
                Some(e) => format!("Disabled ({e})"),
                None => "Disabled".into(),
            }
        } else if self.warmed_up {
            "Ready (Native Linux dotnet)".into()
        } else if let Some(ref e) = self.last_error {
            format!("Degraded ({e})")
        } else if Self::is_available() {
            "Available (warming up)".into()
        } else {
            "Missing — Rust fallback".into()
        }
    }

    fn record_failure(&mut self, err: String) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.last_error = Some(err);
        self.warmed_up = false;
        if self.consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
            self.permanently_disabled = true;
            self.next_retry_at = None;
        } else {
            let backoff_secs = (1u64 << (self.consecutive_failures - 1)).min(8);
            self.next_retry_at = Some(Instant::now() + Duration::from_secs(backoff_secs));
        }
    }

    fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.next_retry_at = None;
        self.last_error = None;
    }

    fn recent_stderr(&self) -> String {
        self.stderr_tail
            .lock()
            .ok()
            .and_then(|q| q.back().cloned())
            .unwrap_or_default()
    }

    fn ensure_started(&mut self) -> Result<(), String> {
        if self.permanently_disabled {
            return Err(self
                .last_error
                .clone()
                .unwrap_or_else(|| "bridge disabled".into()));
        }
        if let Some(retry_at) = self.next_retry_at {
            if Instant::now() < retry_at {
                return Err("bridge cooling down after error".into());
            }
        }
        if let Some(child) = self.child.as_mut() {
            if let Ok(None) = child.try_wait() {
                return Ok(());
            }
            self.kill();
        }
        let exe = Self::bridge_exe_path();
        if !exe.exists() {
            let msg = format!("missing {}", exe.display());
            self.permanently_disabled = true;
            self.last_error = Some(msg.clone());
            return Err(msg);
        }

        let mut child = match Command::new("dotnet")
            .arg(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("spawn dotnet bridge: {e}");
                self.record_failure(msg.clone());
                return Err(msg);
            }
        };

        let stdin = match child.stdin.take() {
            Some(s) => s,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                let msg = "no bridge stdin".to_string();
                self.record_failure(msg.clone());
                return Err(msg);
            }
        };
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                let msg = "no bridge stdout".to_string();
                self.record_failure(msg.clone());
                return Err(msg);
            }
        };

        if let Some(stderr) = child.stderr.take() {
            let tail = Arc::clone(&self.stderr_tail);
            thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(mut q) = tail.lock() {
                        if q.len() >= MAX_STDERR_LINES {
                            q.pop_front();
                        }
                        q.push_back(line);
                    }
                }
            });
        }

        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        let _ = tx.send(Err("bridge exited unexpectedly".into()));
                        break;
                    }
                    Ok(_) => {
                        if tx.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(format!("bridge read failed: {e}")));
                        break;
                    }
                }
            }
        });

        self.stdin = Some(stdin);
        self.stdout_rx = Some(rx);
        self.child = Some(child);
        Ok(())
    }

    fn send_and_recv(&mut self, line: &str, timeout: Duration) -> Result<String, String> {
        let stdin = self.stdin.as_mut().ok_or("bridge stdin missing")?;
        if let Err(e) = stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()) {
            self.kill();
            let err = format!("bridge write failed: {e}");
            self.record_failure(err.clone());
            return Err(err);
        }

        let rx = self.stdout_rx.as_ref().ok_or("bridge stdout missing")?;
        match rx.recv_timeout(timeout) {
            Ok(Ok(resp)) => Ok(resp),
            Ok(Err(e)) => {
                let stderr_hint = self.recent_stderr();
                self.kill();
                let msg = if stderr_hint.is_empty() {
                    e
                } else {
                    format!("{e} ({stderr_hint})")
                };
                self.record_failure(msg.clone());
                Err(msg)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.kill();
                let msg = format!("bridge timed out after {}ms", timeout.as_millis());
                self.record_failure(msg.clone());
                Err(msg)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let stderr_hint = self.recent_stderr();
                self.kill();
                let msg = if stderr_hint.is_empty() {
                    "bridge stdout closed".into()
                } else {
                    format!("bridge stdout closed ({stderr_hint})")
                };
                self.record_failure(msg.clone());
                Err(msg)
            }
        }
    }

    /// Starts the .NET bridge process and verifies `PING`/`PONG` so the first real combat is instant.
    pub fn warm_up(&mut self) -> Result<(), String> {
        self.ensure_started()?;
        let resp = self.send_and_recv("PING\n", WARMUP_TIMEOUT)?;
        if resp.trim_start().starts_with("PONG") {
            self.warmed_up = true;
            self.record_success();
            Ok(())
        } else {
            let msg = format!("unexpected PING reply: {}", resp.trim());
            self.record_failure(msg.clone());
            Err(msg)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn simulate(
        &mut self,
        friendly: &[MinionSnapshot],
        opponent: &[MinionSnapshot],
        friendly_tier: u8,
        opponent_tier: u8,
        friendly_hp: i32,
        opponent_hp: i32,
        turn: u32,
        damage_cap: Option<i32>,
        is_duos: bool,
        available_races: &[String],
        friendly_buffs: &CombatPlayerBuffs,
        opponent_buffs: &CombatPlayerBuffs,
        iterations: usize,
        max_duration_ms: usize,
    ) -> Result<CombatOdds, String> {
        self.ensure_started()?;

        let races_clean = available_races
            .iter()
            .map(|r| sanitize_field(r))
            .filter(|r| !r.is_empty())
            .collect::<Vec<_>>()
            .join(",");

        let line = format!(
            "SIM\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            friendly_tier.max(1),
            opponent_tier.max(1),
            friendly_hp.max(1),
            opponent_hp.max(1),
            turn.max(1),
            damage_cap.unwrap_or(0),
            if is_duos { 1 } else { 0 },
            iterations.max(500),
            max_duration_ms.max(400),
            races_clean,
            encode_board(friendly),
            encode_board(opponent),
            encode_buffs(friendly_buffs),
            encode_buffs(opponent_buffs),
        );

        let resp = self.send_and_recv(&line, READ_TIMEOUT)?;
        let odds = parse_ok_response(&resp)?;
        self.warmed_up = true;
        self.record_success();
        Ok(odds)
    }

    pub fn kill(&mut self) {
        self.stdin = None;
        self.stdout_rx = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for BobsBuddyClient {
    fn drop(&mut self) {
        self.kill();
    }
}

fn parse_req<T: std::str::FromStr>(s: &str, label: &str) -> Result<T, String> {
    s.parse::<T>()
        .map_err(|_| format!("invalid {label} field: '{s}'"))
}

fn parse_ok_response(resp: &str) -> Result<CombatOdds, String> {
    let parts: Vec<&str> = resp.trim_end_matches(['\r', '\n']).split('\t').collect();
    if parts.is_empty() || parts[0] != "OK" || parts.len() < 10 {
        return Err(format!("bridge error: {}", resp.trim()));
    }

    let iters = parse_req::<usize>(parts[1], "iterations")?;
    if iters == 0 {
        return Err("bridge returned 0 iterations".into());
    }
    let win_rate = parse_req::<f64>(parts[2], "winRate")?;
    let tie_rate = parse_req::<f64>(parts[3], "tieRate")?;
    let loss_rate = parse_req::<f64>(parts[4], "lossRate")?;
    let avg_dmg = parse_req::<f64>(parts[5], "avDamage")?;
    let my_death = parse_req::<f64>(parts[6], "myDeathRate")?;
    let their_death = parse_req::<f64>(parts[7], "theirDeathRate")?;
    let max_for = parse_req::<i32>(parts[8], "maxFor")?;
    let max_against = parse_req::<i32>(parts[9], "maxAgainst")?;
    let exit_condition = parts.get(10).copied().unwrap_or("").to_string();

    if !win_rate.is_finite()
        || !tie_rate.is_finite()
        || !loss_rate.is_finite()
        || !avg_dmg.is_finite()
        || !my_death.is_finite()
        || !their_death.is_finite()
    {
        return Err("bridge returned non-finite float".into());
    }

    let f_iters = iters as f64;
    let mut wins = (win_rate.max(0.0) * f_iters).round() as usize;
    let mut ties = (tie_rate.max(0.0) * f_iters).round() as usize;
    let mut losses = (loss_rate.max(0.0) * f_iters).round() as usize;

    // Reconcile rounding drift so wins + ties + losses == iters
    let sum = wins + ties + losses;
    if sum != iters {
        if sum < iters {
            let diff = iters - sum;
            if wins >= ties && wins >= losses {
                wins += diff;
            } else if ties >= losses {
                ties += diff;
            } else {
                losses += diff;
            }
        } else {
            let diff = sum - iters;
            if wins >= ties && wins >= losses && wins >= diff {
                wins -= diff;
            } else if ties >= losses && ties >= diff {
                ties -= diff;
            } else if losses >= diff {
                losses -= diff;
            }
        }
    }

    Ok(CombatOdds {
        iterations: iters,
        wins,
        ties,
        losses,
        lethal_for: (their_death.clamp(0.0, 1.0) * f_iters).round() as usize,
        lethal_against: (my_death.clamp(0.0, 1.0) * f_iters).round() as usize,
        total_damage_delta: (avg_dmg * f_iters).round() as i64,
        max_damage_for: max_for,
        max_damage_against: max_against,
        approx: false,
        engine: "Bob's Buddy".to_string(),
        exit_condition,
    })
}

fn sanitize_field(s: &str) -> String {
    s.chars()
        .filter(|&c| c != ',' && c != '|' && c != '\t' && c != '\r' && c != '\n')
        .collect()
}

fn encode_buffs(b: &CombatPlayerBuffs) -> String {
    let cid = sanitize_field(&b.old_god_card_id);
    format!(
        "{},{},{},{},{},{},{},{},{},{}",
        b.undead_atk.max(0),
        b.spell_atk.max(0),
        b.spell_hp.max(0),
        b.spells_played,
        b.gem_atk.max(0),
        b.gem_hp.max(0),
        cid,
        b.old_god_atk.max(0),
        b.old_god_hp.max(0),
        b.old_god_req.max(0),
    )
}

fn encode_board(board: &[MinionSnapshot]) -> String {
    board
        .iter()
        .map(|m| {
            let cid = sanitize_field(&m.card_id);
            format!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                cid,
                m.atk.max(0),
                m.health.max(1),
                m.tech_level.max(1),
                b(m.is_golden),
                b(m.taunt),
                b(m.divine_shield),
                b(m.poisonous),
                b(m.venomous),
                b(m.reborn),
                b(m.windfury),
                b(m.mega_windfury),
                b(m.stealth),
                b(m.cleave),
                m.script_data_num_1,
                m.script_data_num_2,
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn b(v: bool) -> u8 {
    if v {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_response_and_reconciles_rounding() {
        let resp = "OK\t1000\t0.500400\t0.250400\t0.250400\t3.2500\t0.100000\t0.050000\t12\t8\tCompletedSimulations\n";
        let odds = parse_ok_response(resp).expect("should parse");
        assert_eq!(odds.wins + odds.ties + odds.losses, 1000);
        assert_eq!(odds.exit_condition, "CompletedSimulations");
        assert_eq!(odds.max_damage_for, 12);
        assert_eq!(odds.max_damage_against, 8);
    }

    #[test]
    fn rejects_malformed_response() {
        assert!(parse_ok_response("OK\tnotanumber\t0\t0\t0\t0\t0\t0\t0\t0\n").is_err());
        assert!(parse_ok_response("OK\t0\t0\t0\t0\t0\t0\t0\t0\t0\n").is_err());
        assert!(parse_ok_response("ERR\tboom\n").is_err());
    }

    #[test]
    fn sanitizes_control_chars_from_card_ids() {
        assert_eq!(sanitize_field("BG20_100\r\n\t,|"), "BG20_100");
    }
}
