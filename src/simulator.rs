use crate::state::MinionSnapshot;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CombatOdds {
    pub iterations: usize,
    pub wins: usize,
    pub ties: usize,
    pub losses: usize,
    pub lethal_for: usize,
    pub lethal_against: usize,
    pub total_damage_delta: i64, // positive = dealt to opponent, negative = taken
    pub max_damage_for: i32,
    pub max_damage_against: i32,
    #[serde(default)]
    pub approx: bool,
    #[serde(default)]
    pub engine: String,
}

impl CombatOdds {
    pub fn win_pct(&self) -> f64 {
        if self.iterations == 0 {
            0.0
        } else {
            self.wins as f64 * 100.0 / self.iterations as f64
        }
    }

    pub fn tie_pct(&self) -> f64 {
        if self.iterations == 0 {
            0.0
        } else {
            self.ties as f64 * 100.0 / self.iterations as f64
        }
    }

    pub fn loss_pct(&self) -> f64 {
        if self.iterations == 0 {
            0.0
        } else {
            self.losses as f64 * 100.0 / self.iterations as f64
        }
    }

    pub fn lethal_for_pct(&self) -> f64 {
        if self.iterations == 0 {
            0.0
        } else {
            self.lethal_for as f64 * 100.0 / self.iterations as f64
        }
    }

    pub fn lethal_against_pct(&self) -> f64 {
        if self.iterations == 0 {
            0.0
        } else {
            self.lethal_against as f64 * 100.0 / self.iterations as f64
        }
    }

    pub fn avg_damage(&self) -> f64 {
        if self.iterations == 0 {
            0.0
        } else {
            self.total_damage_delta as f64 / self.iterations as f64
        }
    }
}

#[derive(Clone)]
struct SimMinion {
    card_id: String,
    atk: i32,
    hp: i32,
    max_hp: i32,
    tech_level: u8,
    is_golden: bool,
    taunt: bool,
    divine_shield: bool,
    poisonous: bool,
    venomous: bool,
    reborn: bool,
    windfury: bool,
    mega_windfury: bool,
    stealth: bool,
    cleave: bool,
    has_attacked_once: bool,
}

impl From<&MinionSnapshot> for SimMinion {
    fn from(m: &MinionSnapshot) -> Self {
        Self {
            card_id: m.card_id.clone(),
            atk: m.atk.max(0),
            hp: m.health.max(1),
            max_hp: m.health.max(1),
            tech_level: m.tech_level.max(1),
            is_golden: m.is_golden,
            taunt: m.taunt,
            divine_shield: m.divine_shield,
            poisonous: m.poisonous,
            venomous: m.venomous,
            reborn: m.reborn,
            windfury: m.windfury,
            mega_windfury: m.mega_windfury,
            stealth: m.stealth,
            cleave: m.cleave,
            has_attacked_once: false,
        }
    }
}

impl SimMinion {
    fn reborn_copy(&self) -> Self {
        Self {
            card_id: self.card_id.clone(),
            atk: self.atk,
            hp: 1,
            max_hp: self.max_hp,
            tech_level: self.tech_level,
            is_golden: self.is_golden,
            taunt: self.taunt,
            divine_shield: false,
            poisonous: self.poisonous,
            venomous: self.venomous,
            reborn: false,
            windfury: self.windfury,
            mega_windfury: self.mega_windfury,
            stealth: self.stealth,
            cleave: self.cleave,
            has_attacked_once: false,
        }
    }

    fn attack_count(&self) -> usize {
        if self.mega_windfury {
            4
        } else if self.windfury {
            2
        } else {
            1
        }
    }
}

/// Fast deterministic SplitMix64 PRNG for Monte Carlo simulations.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn gen_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn simulate_combat(
    friendly_board: &[MinionSnapshot],
    opponent_board: &[MinionSnapshot],
    friendly_tier: u8,
    opponent_tier: u8,
    friendly_total_hp: i32,
    opponent_total_hp: i32,
    iterations: usize,
    seed: u64,
) -> CombatOdds {
    simulate_combat_capped(
        friendly_board,
        opponent_board,
        friendly_tier,
        opponent_tier,
        friendly_total_hp,
        opponent_total_hp,
        None,
        iterations,
        seed,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn simulate_combat_capped(
    friendly_board: &[MinionSnapshot],
    opponent_board: &[MinionSnapshot],
    friendly_tier: u8,
    opponent_tier: u8,
    friendly_total_hp: i32,
    opponent_total_hp: i32,
    damage_cap: Option<i32>,
    iterations: usize,
    seed: u64,
) -> CombatOdds {
    let approx = friendly_board
        .iter()
        .chain(opponent_board.iter())
        .any(has_unmodeled_script);
    let iters = iterations.max(1);
    let mut odds = CombatOdds {
        iterations: iters,
        approx,
        engine: "Rust".to_string(),
        ..Default::default()
    };
    let mut rng = Rng(seed ^ 0xA5A5_5A5A_1234_5678);

    let f_base: Vec<SimMinion> = friendly_board.iter().map(SimMinion::from).collect();
    let o_base: Vec<SimMinion> = opponent_board.iter().map(SimMinion::from).collect();

    for _ in 0..iters {
        let mut f = f_base.clone();
        let mut o = o_base.clone();
        let mut f_idx = 0usize;
        let mut o_idx = 0usize;

        let mut friendly_turn = if f.len() > o.len() {
            true
        } else if o.len() > f.len() {
            false
        } else {
            rng.gen_usize(2) == 0
        };

        // Guard against 0-attack stalemate loops
        let mut steps = 0usize;
        while !f.is_empty() && !o.is_empty() && steps < 250 {
            steps += 1;
            let has_any_atk =
                f.iter().any(|m| m.atk > 0) || o.iter().any(|m| m.atk > 0);
            if !has_any_atk {
                break;
            }

            if friendly_turn {
                if !perform_attack(&mut f, &mut o, &mut f_idx, &mut o_idx, &mut rng) {
                    // No eligible attacker with atk > 0 on friendly side
                    friendly_turn = false;
                    continue;
                }
            } else if !perform_attack(&mut o, &mut f, &mut o_idx, &mut f_idx, &mut rng) {
                friendly_turn = true;
                continue;
            }
            friendly_turn = !friendly_turn;
        }

        match (f.is_empty(), o.is_empty()) {
            (false, true) => {
                let mut dmg = friendly_tier as i32
                    + f.iter().map(|m| m.tech_level as i32).sum::<i32>();
                if let Some(cap) = damage_cap {
                    if cap > 0 {
                        dmg = dmg.min(cap);
                    }
                }
                odds.wins += 1;
                odds.total_damage_delta += dmg as i64;
                if dmg > odds.max_damage_for {
                    odds.max_damage_for = dmg;
                }
                if dmg >= opponent_total_hp {
                    odds.lethal_for += 1;
                }
            }
            (true, false) => {
                let mut dmg = opponent_tier as i32
                    + o.iter().map(|m| m.tech_level as i32).sum::<i32>();
                if let Some(cap) = damage_cap {
                    if cap > 0 {
                        dmg = dmg.min(cap);
                    }
                }
                odds.losses += 1;
                odds.total_damage_delta -= dmg as i64;
                if dmg > odds.max_damage_against {
                    odds.max_damage_against = dmg;
                }
                if dmg >= friendly_total_hp {
                    odds.lethal_against += 1;
                }
            }
            _ => {
                odds.ties += 1;
            }
        }
    }

    odds
}

fn perform_attack(
    attackers: &mut Vec<SimMinion>,
    defenders: &mut Vec<SimMinion>,
    atk_cursor: &mut usize,
    def_cursor: &mut usize,
    rng: &mut Rng,
) -> bool {
    if attackers.is_empty() || defenders.is_empty() {
        return false;
    }

    // Find next attacker with atk > 0 starting at atk_cursor
    let mut found = None;
    for offset in 0..attackers.len() {
        let idx = (*atk_cursor + offset) % attackers.len();
        if attackers[idx].atk > 0 {
            found = Some(idx);
            break;
        }
    }
    let Some(a_idx) = found else {
        return false;
    };

    let swings = attackers[a_idx].attack_count();
    for swing in 0..swings {
        if a_idx >= attackers.len() || defenders.is_empty() || attackers[a_idx].atk <= 0 {
            break;
        }
        let target_idx = choose_defender(defenders, rng);
        let Some(d_idx) = target_idx else {
            break;
        };

        // Attacking removes Stealth
        attackers[a_idx].stealth = false;
        attackers[a_idx].has_attacked_once = true;

        // Card-specific on-attack hooks
        let d_atk = defenders[d_idx].atk;
        if attackers[a_idx].card_id == "BG34_604" || attackers[a_idx].card_id == "BG34_604_G" {
            let mult = if attackers[a_idx].is_golden || attackers[a_idx].card_id.ends_with("_G") {
                2
            } else {
                1
            };
            attackers[a_idx].atk += d_atk * mult;
        }

        let a_atk = attackers[a_idx].atk;
        let a_poison = attackers[a_idx].poisonous;
        let a_venom = attackers[a_idx].venomous;
        let a_cleave = attackers[a_idx].cleave;

        let d_poison = defenders[d_idx].poisonous;
        let d_venom = defenders[d_idx].venomous;

        // Apply damage to defender (and adjacent if cleave)
        let mut atk_dealt_dmg = false;
        if apply_damage(&mut defenders[d_idx], a_atk, a_poison || a_venom) {
            atk_dealt_dmg = true;
        }
        if a_cleave {
            if d_idx > 0
                && apply_damage(&mut defenders[d_idx - 1], a_atk, a_poison || a_venom)
            {
                atk_dealt_dmg = true;
            }
            if d_idx + 1 < defenders.len()
                && apply_damage(&mut defenders[d_idx + 1], a_atk, a_poison || a_venom)
            {
                atk_dealt_dmg = true;
            }
        }
        if a_venom && atk_dealt_dmg {
            attackers[a_idx].venomous = false;
        }

        // Defender retaliates onto attacker
        let def_dealt_dmg = apply_damage(&mut attackers[a_idx], d_atk, d_poison || d_venom);
        if d_venom && def_dealt_dmg {
            defenders[d_idx].venomous = false;
        }

        // Resolve deaths + Reborn
        let atk_died = resolve_death_at(attackers, a_idx, atk_cursor);
        resolve_deaths_defenders(defenders, def_cursor);

        if atk_died {
            break;
        }
        if swing + 1 < swings && a_idx >= attackers.len() {
            break;
        }
        // Keep cursor pointing just after this attacker when finished
        if swing + 1 == swings {
            *atk_cursor = (a_idx + 1) % attackers.len().max(1);
        }
    }

    if !attackers.is_empty() && *atk_cursor >= attackers.len() {
        *atk_cursor %= attackers.len();
    }
    true
}

fn has_unmodeled_script(m: &MinionSnapshot) -> bool {
    m.deathrattle
        || m.name.contains("Timewarped")
        || m.card_id.contains("Giant_")
        || m.card_id == "BG36_099"
        || m.card_id == "BG36_099_G"
}

fn choose_defender(defenders: &[SimMinion], rng: &mut Rng) -> Option<usize> {
    let targetable: Vec<usize> = defenders
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.stealth)
        .map(|(i, _)| i)
        .collect();
    if targetable.is_empty() {
        return None;
    }
    let taunts: Vec<usize> = targetable
        .iter()
        .copied()
        .filter(|&i| defenders[i].taunt)
        .collect();
    if !taunts.is_empty() {
        Some(taunts[rng.gen_usize(taunts.len())])
    } else {
        Some(targetable[rng.gen_usize(targetable.len())])
    }
}

/// Returns true if actual health damage was dealt (not absorbed by Divine Shield).
fn apply_damage(target: &mut SimMinion, dmg: i32, lethal: bool) -> bool {
    if dmg <= 0 {
        return false;
    }
    if target.divine_shield {
        target.divine_shield = false;
        return false;
    }
    if lethal {
        target.hp = 0;
    } else {
        target.hp -= dmg;
    }
    true
}

fn resolve_death_at(board: &mut Vec<SimMinion>, idx: usize, cursor: &mut usize) -> bool {
    if idx >= board.len() || board[idx].hp > 0 {
        return false;
    }
    let dead = board.remove(idx);
    if dead.reborn && board.len() < 7 {
        board.insert(idx, dead.reborn_copy());
        // The reborn copy replaces the slot; cursor moves past it on next turn.
        *cursor = (idx + 1) % board.len().max(1);
    } else if !board.is_empty() {
        *cursor = idx % board.len();
    } else {
        *cursor = 0;
    }
    true
}

fn resolve_deaths_defenders(board: &mut Vec<SimMinion>, cursor: &mut usize) {
    let mut i = 0;
    while i < board.len() {
        if board[i].hp <= 0 {
            let dead = board.remove(i);
            if dead.reborn && board.len() < 7 {
                board.insert(i, dead.reborn_copy());
                i += 1;
            } else if i < *cursor && *cursor > 0 {
                *cursor -= 1;
            }
        } else {
            i += 1;
        }
    }
    if !board.is_empty() {
        *cursor %= board.len();
    } else {
        *cursor = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(atk: i32, hp: i32, tier: u8) -> MinionSnapshot {
        MinionSnapshot {
            atk,
            health: hp,
            tech_level: tier,
            ..Default::default()
        }
    }

    #[test]
    fn decisive_win_and_loss() {
        let odds = simulate_combat(&[m(10, 10, 3)], &[m(1, 1, 1)], 4, 2, 30, 5, 500, 42);
        assert_eq!(odds.wins, 500);
        assert_eq!(odds.lethal_for, 500); // 4 + 3 = 7 >= 5
    }

    #[test]
    fn divine_shield_venomous_reborn_work() {
        let mut a = m(1, 1, 1);
        a.divine_shield = true;
        a.venomous = true;
        a.reborn = true;
        let b = m(50, 50, 6);
        let odds = simulate_combat(&[a], &[b], 3, 6, 30, 30, 300, 7);
        // DS eats the 50/50 hit and venomous kills it!
        assert_eq!(odds.wins, 300);
    }

    #[test]
    fn identical_boards_are_balanced() {
        let a = vec![m(4, 4, 2), m(2, 3, 1)];
        let b = vec![m(4, 4, 2), m(2, 3, 1)];
        let odds = simulate_combat(&a, &b, 3, 3, 30, 30, 1000, 99);
        assert!(odds.wins > 0 || odds.ties > 0);
        assert_eq!(odds.wins + odds.ties + odds.losses, 1000);
    }
}
