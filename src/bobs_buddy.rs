use crate::config::data_dir;
use crate::simulator::CombatOdds;
use crate::state::MinionSnapshot;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct BobsBuddyClient {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    disabled: bool,
}

impl BobsBuddyClient {
    pub fn new() -> Self {
        Self {
            child: None,
            stdin: None,
            stdout: None,
            disabled: false,
        }
    }

    pub fn bridge_exe_path() -> PathBuf {
        data_dir().join("bobsbuddy").join("BobsBuddyBridge.exe")
    }

    pub fn is_available() -> bool {
        Self::bridge_exe_path().exists()
    }

    fn ensure_started(&mut self) -> Result<(), String> {
        if self.disabled {
            return Err("bridge disabled".into());
        }
        if let Some(child) = self.child.as_mut() {
            if let Ok(None) = child.try_wait() {
                return Ok(());
            }
            self.kill();
        }
        let exe = Self::bridge_exe_path();
        if !exe.exists() {
            self.disabled = true;
            return Err(format!("missing {}", exe.display()));
        }

        let mut child = Command::new("dotnet")
            .arg(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                self.disabled = true;
                format!("spawn dotnet bridge: {e}")
            })?;

        let stdin = child.stdin.take().ok_or("no bridge stdin")?;
        let stdout = child.stdout.take().ok_or("no bridge stdout")?;
        self.stdin = Some(stdin);
        self.stdout = Some(BufReader::new(stdout));
        self.child = Some(child);
        Ok(())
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
        iterations: usize,
        max_duration_ms: usize,
    ) -> Result<CombatOdds, String> {
        self.ensure_started()?;

        let line = format!(
            "SIM\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            friendly_tier.max(1),
            opponent_tier.max(1),
            friendly_hp.max(1),
            opponent_hp.max(1),
            turn.max(1),
            damage_cap.unwrap_or(0),
            if is_duos { 1 } else { 0 },
            iterations.max(500),
            max_duration_ms.max(400),
            available_races.join(","),
            encode_board(friendly),
            encode_board(opponent),
        );

        let stdin = self.stdin.as_mut().ok_or("bridge stdin missing")?;
        if let Err(e) = stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()) {
            self.kill();
            return Err(format!("bridge write failed: {e}"));
        }

        let stdout = self.stdout.as_mut().ok_or("bridge stdout missing")?;
        let mut resp = String::new();
        match stdout.read_line(&mut resp) {
            Ok(0) => {
                self.kill();
                return Err("bridge exited unexpectedly".into());
            }
            Ok(_) => {}
            Err(e) => {
                self.kill();
                return Err(format!("bridge read failed: {e}"));
            }
        }

        let parts: Vec<&str> = resp.trim_end_matches(&['\r', '\n'][..]).split('\t').collect();
        if parts.is_empty() || parts[0] != "OK" || parts.len() < 10 {
            return Err(format!("bridge error: {}", resp.trim()));
        }

        let iters = parts[1].parse::<usize>().unwrap_or(0);
        let win_rate = parts[2].parse::<f64>().unwrap_or(0.0);
        let tie_rate = parts[3].parse::<f64>().unwrap_or(0.0);
        let loss_rate = parts[4].parse::<f64>().unwrap_or(0.0);
        let avg_dmg = parts[5].parse::<f64>().unwrap_or(0.0);
        let my_death = parts[6].parse::<f64>().unwrap_or(0.0);
        let their_death = parts[7].parse::<f64>().unwrap_or(0.0);
        let max_for = parts[8].parse::<i32>().unwrap_or(0);
        let max_against = parts[9].parse::<i32>().unwrap_or(0);

        let f_iters = iters.max(1) as f64;
        Ok(CombatOdds {
            iterations: iters,
            wins: (win_rate * f_iters).round() as usize,
            ties: (tie_rate * f_iters).round() as usize,
            losses: (loss_rate * f_iters).round() as usize,
            lethal_for: (their_death * f_iters).round() as usize,
            lethal_against: (my_death * f_iters).round() as usize,
            total_damage_delta: (avg_dmg * f_iters).round() as i64,
            max_damage_for: max_for,
            max_damage_against: max_against,
            approx: false,
            engine: "Bob's Buddy".to_string(),
        })
    }

    pub fn kill(&mut self) {
        self.stdin = None;
        self.stdout = None;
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

fn encode_board(board: &[MinionSnapshot]) -> String {
    board
        .iter()
        .map(|m| {
            let cid = m.card_id.replace([',', '|', '\t'], "");
            format!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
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
