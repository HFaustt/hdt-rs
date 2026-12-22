using System;
using System.Collections.Generic;
using System.Globalization;
using BobsBuddy;
using BobsBuddy.Simulation;
using BobsBuddy.Spells;
using HearthDb.Enums;

namespace HdtRsBridge
{
    class Program
    {
        static Race ParseRace(string name)
        {
            if (string.IsNullOrEmpty(name)) return Race.INVALID;
            string trimmed = name.Trim();
            if (trimmed.Length == 0 || char.IsDigit(trimmed[0]) || trimmed[0] == '-' || trimmed[0] == '+')
                return Race.INVALID;

            switch (trimmed.ToLowerInvariant())
            {
                case "beast": return Race.BEAST;
                case "demon": return Race.DEMON;
                case "dragon": return Race.DRAGON;
                case "elemental": return Race.ELEMENTAL;
                case "mech":
                case "mechanical": return Race.MECHANICAL;
                case "murloc": return Race.MURLOC;
                case "naga": return Race.NAGA;
                case "pirate": return Race.PIRATE;
                case "quilboar":
                case "quillboar": return Race.QUILBOAR;
                case "undead": return Race.UNDEAD;
                case "all": return Race.ALL;
                case "aberration":
                    Race abr;
                    if (Enum.TryParse<Race>("ABERRATION", true, out abr) && Enum.IsDefined(typeof(Race), abr))
                        return abr;
                    return Race.INVALID;
                default:
                    Race parsed;
                    if (Enum.TryParse<Race>(trimmed, true, out parsed) && Enum.IsDefined(typeof(Race), parsed))
                        return parsed;
                    return Race.INVALID;
            }
        }

        static int ParseIntSafe(string s, int fallback)
        {
            int val;
            return int.TryParse(s, NumberStyles.Integer, CultureInfo.InvariantCulture, out val) ? val : fallback;
        }

        static Minion ParseMinion(Simulator sim, string spec, bool friendly)
        {
            var f = spec.Split(',');
            string cardId = f.Length > 0 ? f[0] : "";
            int atk = f.Length > 1 ? ParseIntSafe(f[1], 0) : 0;
            int hp = f.Length > 2 ? ParseIntSafe(f[2], 1) : 1;
            int techLevel = f.Length > 3 ? ParseIntSafe(f[3], 1) : 1;
            bool golden = f.Length > 4 && f[4] == "1";
            bool taunt = f.Length > 5 && f[5] == "1";
            bool ds = f.Length > 6 && f[6] == "1";
            bool poison = f.Length > 7 && f[7] == "1";
            bool venom = f.Length > 8 && f[8] == "1";
            bool reborn = f.Length > 9 && f[9] == "1";
            bool wf = f.Length > 10 && f[10] == "1";
            bool mwf = f.Length > 11 && f[11] == "1";
            bool stealth = f.Length > 12 && f[12] == "1";
            bool cleave = f.Length > 13 && f[13] == "1";
            int sd1 = f.Length > 14 ? ParseIntSafe(f[14], 0) : 0;
            int sd2 = f.Length > 15 ? ParseIntSafe(f[15], 0) : 0;

            Minion m = null;
            if (!string.IsNullOrEmpty(cardId))
            {
                try { m = sim.MinionFactory.CreateFromCardId(cardId, friendly); } catch { m = null; }
                if (m == null && cardId.EndsWith("_G", StringComparison.Ordinal))
                {
                    try { m = sim.MinionFactory.CreateFromCardId(cardId.Substring(0, cardId.Length - 2), friendly); }
                    catch { m = null; }
                }
            }
            if (m == null) m = new Minion(cardId, friendly, sim);

            m.baseAttack = Math.Max(0, atk);
            m.baseHealth = Math.Max(1, hp);
            if (m.tier <= 0 && techLevel > 0) m.tier = techLevel;
            if (golden) m.golden = true;
            m.taunt = taunt;
            m.div = ds ? 1 : 0;
            m.poisonous = poison;
            m.venomous = venom;
            m.reborn = reborn;
            m.windfury = wf || mwf;
            m.megaWindfury = mwf;
            m.stealth = stealth;
            if (cleave) m.cleave = true;
            if (sd1 != 0) m.ScriptDataNum1 = sd1;
            if (sd2 != 0) m.ScriptDataNum2 = sd2;
            return m;
        }

        // Format: undeadAtk,spellAtk,spellHp,spellsPlayed,gemAtk,gemHp,deityCardId,deityAtk,deityHp,deityReq
        static void ApplyPlayerBuffs(Simulator sim, Player player, string spec, bool friendly)
        {
            if (string.IsNullOrEmpty(spec)) return;
            var f = spec.Split(',');
            if (f.Length > 0) player.UndeadAttackBonus = Math.Max(0, ParseIntSafe(f[0], 0));
            if (f.Length > 1) player.TavernSpellAtkBuff = Math.Max(0, ParseIntSafe(f[1], 0));
            if (f.Length > 2) player.TavernSpellHealthBuff = Math.Max(0, ParseIntSafe(f[2], 0));
            if (f.Length > 3) player.TavernSpellCounter = Math.Max(0, ParseIntSafe(f[3], 0));
            if (f.Length > 4) player.BloodGemAtkBuff = Math.Max(0, ParseIntSafe(f[4], 0));
            if (f.Length > 5) player.BloodGemHealthBuff = Math.Max(0, ParseIntSafe(f[5], 0));

            string deityCardId = f.Length > 6 ? f[6] : "";
            int deityAtk = f.Length > 7 ? ParseIntSafe(f[7], 0) : 0;
            int deityHp = f.Length > 8 ? ParseIntSafe(f[8], 0) : 0;
            int deityReq = f.Length > 9 ? ParseIntSafe(f[9], 4) : 4;
            if (deityAtk > 0 && deityHp > 0)
            {
                try
                {
                    var obj = sim.ObjectiveFactory.Create("BG_OldGod", friendly);
                    var sigil = obj as DeitySigil;
                    if (sigil != null)
                    {
                        sigil.ScriptDataNum1 = deityReq > 0 ? deityReq : 4;
                        sigil.ScriptDataNum2 = deityAtk;
                        sigil.ScriptDataNum3 = deityHp;

                        Minion dm = null;
                        if (!string.IsNullOrEmpty(deityCardId))
                        {
                            try { dm = sim.MinionFactory.CreateFromCardId(deityCardId, friendly); }
                            catch { dm = null; }
                        }
                        if (dm == null) dm = new Minion(string.IsNullOrEmpty(deityCardId) ? "BGFYM_000" : deityCardId, friendly, sim);
                        dm.baseAttack = deityAtk;
                        dm.baseHealth = deityHp;
                        dm.IsDeity = true;
                        sigil.AttachedMinion = dm;
                        player.Objectives.Add(sigil);
                    }
                }
                catch { /* ignore unsupported objective setup */ }
            }
        }

        static string Sanitize(string s)
        {
            if (string.IsNullOrEmpty(s)) return "";
            return s.Replace('\t', ' ').Replace('\n', ' ').Replace('\r', ' ');
        }

        static string HandleLine(string line)
        {
            if (line == "PING")
                return "PONG\t1.2";

            var parts = line.Split('\t');
            if (parts.Length < 13 || parts[0] != "SIM")
                return "ERR\tbad request";

            int fTier, oTier, fHp, oHp, turn, dmgCap, iters, maxMs;
            if (!int.TryParse(parts[1], NumberStyles.Integer, CultureInfo.InvariantCulture, out fTier) ||
                !int.TryParse(parts[2], NumberStyles.Integer, CultureInfo.InvariantCulture, out oTier) ||
                !int.TryParse(parts[3], NumberStyles.Integer, CultureInfo.InvariantCulture, out fHp) ||
                !int.TryParse(parts[4], NumberStyles.Integer, CultureInfo.InvariantCulture, out oHp) ||
                !int.TryParse(parts[5], NumberStyles.Integer, CultureInfo.InvariantCulture, out turn) ||
                !int.TryParse(parts[6], NumberStyles.Integer, CultureInfo.InvariantCulture, out dmgCap) ||
                !int.TryParse(parts[8], NumberStyles.Integer, CultureInfo.InvariantCulture, out iters) ||
                !int.TryParse(parts[9], NumberStyles.Integer, CultureInfo.InvariantCulture, out maxMs))
            {
                return "ERR\tinvalid numeric field";
            }

            fTier = Math.Max(1, fTier);
            oTier = Math.Max(1, oTier);
            fHp = Math.Max(1, fHp);
            oHp = Math.Max(1, oHp);
            turn = Math.Max(1, turn);
            bool isDuos = parts[7] == "1";
            iters = Math.Max(100, iters);
            maxMs = Math.Max(200, maxMs);

            var races = new List<Race>();
            if (!string.IsNullOrEmpty(parts[10]))
            {
                foreach (var r in parts[10].Split(','))
                {
                    var parsed = ParseRace(r);
                    if (parsed != Race.INVALID && !races.Contains(parsed))
                        races.Add(parsed);
                }
            }

            var input = new Input();
            input.SetHealths(fHp, oHp);
            input.SetTiers(fTier, oTier);
            input.SetTurn(turn);
            input.isDuos = isDuos;
            if (dmgCap > 0) input.DamageCap = dmgCap;
            input.availableRaces = races;

            var sim = new Simulator();
            if (!string.IsNullOrEmpty(parts[11]))
            {
                foreach (var ms in parts[11].Split('|'))
                    if (!string.IsNullOrEmpty(ms))
                        input.Player.Side.Add(ParseMinion(sim, ms, true));
            }
            if (!string.IsNullOrEmpty(parts[12]))
            {
                foreach (var ms in parts[12].Split('|'))
                    if (!string.IsNullOrEmpty(ms))
                        input.Opponent.Side.Add(ParseMinion(sim, ms, false));
            }
            if (parts.Length > 13) ApplyPlayerBuffs(sim, input.Player, parts[13], true);
            if (parts.Length > 14) ApplyPlayerBuffs(sim, input.Opponent, parts[14], false);

            int threads = Math.Max(1, Math.Min(8, Environment.ProcessorCount));
            var runner = new SimulationRunner();
            var output = runner.SimulateMultiThreaded(input, iters, threads, maxMs)
                               .GetAwaiter().GetResult();

            int maxFor = 0;
            int maxAgainst = 0;
            if (output.damageResults != null)
            {
                foreach (var d in output.damageResults)
                {
                    if (d > maxFor) maxFor = d;
                    if (-d > maxAgainst) maxAgainst = -d;
                }
            }

            return string.Format(
                CultureInfo.InvariantCulture,
                "OK\t{0}\t{1:F6}\t{2:F6}\t{3:F6}\t{4:F4}\t{5:F6}\t{6:F6}\t{7}\t{8}\t{9}",
                output.simulationCount,
                output.winRate,
                output.tieRate,
                output.lossRate,
                output.avDamage,
                output.myDeathRate,
                output.theirDeathRate,
                maxFor,
                maxAgainst,
                Sanitize(output.myExitCondition.ToString())
            );
        }

        static void Main(string[] args)
        {
            string line;
            while ((line = Console.ReadLine()) != null)
            {
                if (string.IsNullOrWhiteSpace(line)) continue;
                string resp;
                try
                {
                    resp = HandleLine(line.TrimEnd('\r'));
                }
                catch (Exception ex)
                {
                    resp = "ERR\t" + Sanitize(ex.GetType().Name + ": " + ex.Message);
                }
                Console.WriteLine(resp);
                Console.Out.Flush();
            }
        }
    }
}
