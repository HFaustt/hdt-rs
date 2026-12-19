using System;
using System.Collections.Generic;
using System.Globalization;
using BobsBuddy;
using BobsBuddy.Simulation;
using HearthDb.Enums;

namespace HdtRsBridge
{
    class Program
    {
        static Race ParseRace(string name)
        {
            if (string.IsNullOrEmpty(name)) return Race.INVALID;
            switch (name.Trim().ToLowerInvariant())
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
                case "aberration":
                    Race abr;
                    if (Enum.TryParse<Race>("ABERRATION", true, out abr)) return abr;
                    return Race.INVALID;
                default:
                    Race parsed;
                    if (Enum.TryParse<Race>(name, true, out parsed)) return parsed;
                    return Race.INVALID;
            }
        }

        static Minion ParseMinion(Simulator sim, string spec, bool friendly)
        {
            var f = spec.Split(',');
            string cardId = f.Length > 0 ? f[0] : "";
            int atk = f.Length > 1 ? int.Parse(f[1], CultureInfo.InvariantCulture) : 0;
            int hp = f.Length > 2 ? int.Parse(f[2], CultureInfo.InvariantCulture) : 1;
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

            Minion m = null;
            if (!string.IsNullOrEmpty(cardId))
            {
                try { m = sim.MinionFactory.CreateFromCardId(cardId, friendly); } catch { m = null; }
                if (m == null && cardId.EndsWith("_G"))
                {
                    try { m = sim.MinionFactory.CreateFromCardId(cardId.Substring(0, cardId.Length - 2), friendly); }
                    catch { m = null; }
                }
            }
            if (m == null) m = new Minion(cardId, friendly, sim);

            m.baseAttack = Math.Max(0, atk);
            m.baseHealth = Math.Max(1, hp);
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
            return m;
        }

        static string HandleLine(string line)
        {
            var parts = line.Split('\t');
            if (parts.Length < 13 || parts[0] != "SIM")
                return "ERR\tbad request";

            int fTier = Math.Max(1, int.Parse(parts[1], CultureInfo.InvariantCulture));
            int oTier = Math.Max(1, int.Parse(parts[2], CultureInfo.InvariantCulture));
            int fHp = Math.Max(1, int.Parse(parts[3], CultureInfo.InvariantCulture));
            int oHp = Math.Max(1, int.Parse(parts[4], CultureInfo.InvariantCulture));
            int turn = Math.Max(1, int.Parse(parts[5], CultureInfo.InvariantCulture));
            int dmgCap = int.Parse(parts[6], CultureInfo.InvariantCulture);
            bool isDuos = parts[7] == "1";
            int iters = Math.Max(100, int.Parse(parts[8], CultureInfo.InvariantCulture));
            int maxMs = Math.Max(200, int.Parse(parts[9], CultureInfo.InvariantCulture));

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
            sim.MinionFactory.InitializeMinionPools(races, fTier, oTier, null, turn, isDuos);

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

            int threads = Math.Max(1, Math.Min(4, Environment.ProcessorCount));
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
                output.myExitCondition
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
                    resp = HandleLine(line);
                }
                catch (Exception ex)
                {
                    resp = "ERR\t" + (ex.GetType().Name + ": " + ex.Message).Replace('\t', ' ').Replace('\n', ' ');
                }
                Console.WriteLine(resp);
                Console.Out.Flush();
            }
        }
    }
}
