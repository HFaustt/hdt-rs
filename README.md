# hdt-rs

A fast, log-only **Hearthstone Battlegrounds** companion written in **Rust**. Originally built for native **Linux / Hyprland** (GTK4 + `gtk4-layer-shell`), its parsing, tracking, stats, card database, combat simulation, and art-caching core is **platform-agnostic** and straightforward to port or embed on **Windows**.

> **Design constraint:** `hdt-rs` is strictly **log-only** — it reads Hearthstone's `Power.log` and never reads or injects into Hearthstone's process memory.

---

## Features

- **Real-time `Power.log` tailing & state engine** (`log_parser.rs`, `tailer.rs`, `state.rs`) — tracks phase (`Menu` / `Mulligan` / `Recruit` / `Combat` / `GameOver`), turn, damage cap, lobby leaderboard (`#1..#8`), tier/HP/armor/tribe, head-to-head record, last-seen opponent boards, Duos support, and active rotating tribes (**single-tribe pool inference** so dual-tribe minions don't leak banned tribes).
- **Combat odds via Bob's Buddy bridge + Rust fallback** (`bobs_buddy.rs`, `simulator.rs`, `bridge/BobsBuddyBridge.cs`) — spawns a persistent `dotnet` `BobsBuddyBridge.exe` subprocess (when supplied with `BobsBuddy.dll` + `HearthDb.dll`) forwarding buffs (`Undead`, `Spell`, `Blood Gem`, `ScriptDataNum1/2`, `OldGod`/`DeitySigil`), with automatic Rust fallback. Reports 1-decimal W/T/L %, Kill/Die lethal %, damage range, average damage, and suppresses `"Game Over"` spoilers during final combat animations.
- **Hero Select tier & pick-rate overlay** (`hero_stats.rs`) — live MMR-selectable (`100`/`50`/`25`/`10`/`1`) stats from Firestone/ZeroToHeroes, plus a `Heroes` tab in the control panel.
- **Live Meta Comps tier list** (`comp_stats.rs`) — combines Firestone/ZeroToHeroes comp stats and curated strategies (core/timewarped/addon/flex/cycle/economy cards, "when to commit" callouts, tips), with a synced **`Pool` | `All`** toggle filtering comps playable in the current lobby.
- **Interactive Battlegrounds overlay** (`src/ui/`):
  - Hover strip positioned **to the left** of Hearthstone's 8 hero portraits so hovering directly on the in-game portraits passes through to Hearthstone's native tooltips; hovering the left strip opens the last-seen board popup cleanly to the **right** of the portraits.
  - Minion Pool card browser with Tier, Tribe, and Effect dropdown filters + pinned minions.
  - Buff tracker pills next to Hero Power (**Tavern Spell**, **Extra Gold / Max Gold bonus**, **Blood Gems** when Quilboar are in, **Undead Attack** when Undead are in, **Free Refreshes**) with flicker-free hover/click popups showing buff source minions.
  - Match history & session recap (`history.rs`) and local card-art caching (`art_cache.rs`).

---

## Repository Structure

```text
hdt-rs/
├── Cargo.toml
├── assets/                          # SVG icon, banner, coverart
├── bridge/
│   ├── BobsBuddyBridge.cs           # Persistent stdin/stdout .NET bridge to BobsBuddy.dll
│   └── BobsBuddyBridge.runtimeconfig.json
└── src/
    ├── main.rs                      # CLI entry point (--check-config, --refresh-*, --replay)
    ├── config.rs                    # AppConfig, paths, log.config & client.config management
    ├── log_parser.rs                # Power.log line/event parser
    ├── tailer.rs                    # Live Power.log follower + offline replay_power_log()
    ├── state.rs                     # GameTracker, UiSnapshot, lobby/board/buff/tribe state
    ├── card_defs.rs                 # CardDb loader (local CardDefs.base.xml or HearthstoneJSON)
    ├── bobs_buddy.rs                # Subprocess client for BobsBuddyBridge.exe
    ├── simulator.rs                 # Pure-Rust fallback Monte Carlo combat simulator
    ├── hero_stats.rs                # Hero tier & pick-rate feed + disk cache
    ├── comp_stats.rs                # Meta comps tier list + strategies feed + disk cache
    ├── history.rs                   # Match history JSON persistence
    ├── art_cache.rs                 # Async HearthstoneJSON tile/portrait disk cache
    └── ui/
        ├── mod.rs                   # GTK4 event loop, state wiring, Hyprland workspace check
        ├── overlay.rs               # Layer-shell overlay window & Cairo input regions
        ├── panel.rs                 # Multi-tab control panel (Pool, Heroes, Comps, Live, History, Settings)
        ├── cards.rs                 # Card/comp/hero/popup widget builders
        └── theme.rs                 # CSS themes (Dark, Classic, Frost, Minimal)
```

---

## Windows Integration Guide (For AI Agents & Developers)

**Short version:** Everything outside `src/ui/` and a few path helpers in `src/config.rs` is **100% portable Rust**. On Windows, you can either:

1. **Option A — Embed the headless core** (recommended for integrating into an existing Windows app or game tool): copy/depend on the pure-Rust modules below and feed `UiSnapshot` into your own UI (Tauri, egui, WPF, WinUI, Electron, Unity, Godot, etc.).
2. **Option B — Port the standalone overlay app to Windows**: swap out the Linux windowing/input-region glue (`gtk4-layer-shell` + `hyprctl`) with Win32 APIs and update default Windows paths.

### 1. What is Already Platform-Agnostic (Zero Changes Needed)

These modules have **no** GTK, Wayland, X11, or Linux-only dependencies:

- `src/log_parser.rs`
- `src/tailer.rs`
- `src/state.rs`
- `src/card_defs.rs` (only calls `config::data_dir()` and `config::write_atomic()`)
- `src/simulator.rs`
- `src/hero_stats.rs` (only calls `config::data_dir()` and `config::write_atomic()`)
- `src/comp_stats.rs` (only calls `config::data_dir()` and `config::write_atomic()`)
- `src/history.rs` (only calls `config::data_dir()` and `config::write_atomic()`)
- `src/art_cache.rs` (only calls `config::data_dir()` and `config::write_atomic()`)
- `bridge/BobsBuddyBridge.cs` (pure C# console app over stdin/stdout; actually easier to run natively on Windows!)

### 2. Exact Linux-Specific Spots to Adapt for Windows

| File | Current Linux Behavior | Windows Replacement |
| --- | --- | --- |
| `Cargo.toml` | Unconditional `gtk4-layer-shell = { version = "0.9", features = ["v1_3"] }` (won't build on Windows). | Move `gtk4-layer-shell` under `[target.'cfg(target_os = "linux")'.dependencies]` — or drop `gtk4` + `gtk4-layer-shell` entirely if embedding the headless core. |
| `src/config.rs` (`default_paths`, `detect_battlenet_prefix`, `detect_wine_user_dir`, `detect_hdt_card_defs`) | Searches Wine prefixes (`~/Games/battlenet/drive_c/...`). | Use native Windows paths:<br>• **Hearthstone dir:** `C:\Program Files (x86)\Hearthstone` (or read `InstallPath` from Windows registry / Battle.net config)<br>• **Logs dir:** `<Hearthstone dir>\Logs`<br>• **Hearthstone AppData (`log.config`):** `%LOCALAPPDATA%\Blizzard\Hearthstone`<br>• **Optional HDT `CardDefs.base.xml`:** `%APPDATA%\HearthstoneDeckTracker\CardDefs\CardDefs.base.xml` (if not present, `CardDb` auto-fetches from HearthstoneJSON) |
| `src/config.rs` (`config_dir`, `data_dir`) | Uses `XDG_CONFIG_HOME` / `XDG_DATA_HOME` / `$HOME`. | Use `%APPDATA%\hdt-rs` for `config_dir()` and `%LOCALAPPDATA%\hdt-rs` for `data_dir()` (e.g., via `std::env::var("APPDATA")` / `std::env::var("LOCALAPPDATA")`). |
| `src/bobs_buddy.rs` (`bridge_exe_path`, `simulate`/`warm_up`) | Calls `Command::new("dotnet")` with `<data_dir>/bobsbuddy/BobsBuddyBridge.exe`. | On Windows, either keep `Command::new("dotnet")` if targeting .NET runtime, or compile `BobsBuddyBridge.cs` directly as a Windows `.exe` against .NET Framework / .NET and spawn `bridge_exe_path()` directly. Set `CREATE_NO_WINDOW` (`0x08000000`) via `std::os::windows::process::CommandExt::creation_flags` so no console window flashes. |
| `src/ui/overlay.rs` | Uses `gtk4_layer_shell` (`init_layer_shell`, `Layer::Overlay`, `Edge::*`) and `cairo::Region` via `surface.set_input_region(...)` for click-through. | Replace with a borderless topmost transparent window anchored to Hearthstone's client rect (`FindWindowW` + `GetClientRect` + `ClientToScreen`):<br>• Click-through: `WS_EX_LAYERED \| WS_EX_TRANSPARENT \| WS_EX_TOPMOST \| WS_EX_NOACTIVATE`<br>• Interactive widgets (hover strip, popups, drawer buttons): dynamically toggle `WS_EX_TRANSPARENT` based on whether the cursor is over an active widget rect (poll `GetCursorPos`, or use `WM_NCHITTEST` returning `HTTRANSPARENT` outside widget rects).<br>• Consider `egui`/`eframe`, Tauri, or native WinUI/WPF if you don't want to bundle GTK4 DLLs on Windows. |
| `src/ui/mod.rs` (`is_hearthstone_on_active_workspace`) | Shells out to `hyprctl activeworkspace -j` and `hyprctl clients -j`. | Replace with Win32: check `GetForegroundWindow()` / `FindWindowW(None, "Hearthstone")` + `IsIconic(hwnd)` + `GetWindowRect(hwnd)` (only show overlay when Hearthstone is open and in the foreground, or behind the overlay). |
| `src/ui/mod.rs` (`present_control_panel`) | Shells out to `hyprctl dispatch focuswindow class:dev.faust.hdt-rs`. | Call `win.present()` directly (or Win32 `SetForegroundWindow`). |

### 3. Hearthstone Logging Setup on Windows

`ensure_hearthstone_log_configs(&cfg)` in `src/config.rs` already writes the right format — it just needs the Windows paths above:

- **`%LOCALAPPDATA%\Blizzard\Hearthstone\log.config`** must enable `[Power]` with `LogLevel=1`, `FilePrinting=True`, `Verbose=True`, plus `[Achievements]`, `[Arena]`, `[FullScreenFX]`, `[LoadingScreen]` with `FilePrinting=True`.
- **`<Hearthstone dir>\client.config`** should contain `[Log]` with `FileSizeLimit.Int=-1`.
- Restart Hearthstone once after creating/updating these files so it begins writing `Logs\Hearthstone_*\Power.log`.

### 4. Bob's Buddy Bridge Setup (Optional)

`BobsBuddy.dll` and `HearthDb.dll` are **not** bundled in this repository. To enable exact Bob's Buddy combat odds instead of the Rust fallback (`src/simulator.rs`):

1. Obtain `BobsBuddy.dll` and `HearthDb.dll` (e.g., from your own local **Hearthstone Deck Tracker** installation on Windows).
2. Compile `bridge/BobsBuddyBridge.cs` referencing `BobsBuddy.dll` and `HearthDb.dll` into `BobsBuddyBridge.exe`.
3. Place `BobsBuddyBridge.exe`, `BobsBuddyBridge.runtimeconfig.json` (if targeting .NET Core/.NET), `BobsBuddy.dll`, and `HearthDb.dll` in `<data_dir>\bobsbuddy\` (`%LOCALAPPDATA%\hdt-rs\bobsbuddy\`).
4. If absent, `hdt-rs` automatically degrades cleanly to its built-in Rust Monte Carlo simulator (`src/simulator.rs`).

### 5. Public Data Feeds Used (No API Keys Required)

- **Cards:** `https://api.hearthstonejson.com/v1/latest/enUS/cards.json`
- **Card art:** `https://art.hearthstonejson.com/v1/tiles/{id}.png` and `/v1/256x/{id}.jpg`
- **Hero stats:** `https://static.zerotoheroes.com/api/bgs/hero-stats/mmr-{pct}/last-patch/overview-from-hourly.gz.json`
- **Meta comps:**
  - `https://static.zerotoheroes.com/api/bgs/comp-stats/last-patch/overview-v3.gz.json`
  - `https://static.zerotoheroes.com/hearthstone/data/battlegrounds-strategies/bgs-comps-strategies.gz.json`

### 6. Quick Headless Smoke Test (Works on Windows Too)

Once `config.rs` uses Windows paths and Linux-only UI deps are gated out, you can verify the entire core without any overlay window:

```powershell
cargo run --release -- --check-config
cargo run --release -- --replay "C:\Program Files (x86)\Hearthstone\Logs\Hearthstone_YYYY_MM_DD_HH_MM_SS\Power.log"
cargo test
```

### 7. Recommended Core API Entry Points for Embedding

```rust
// 1. Load card definitions (local CardDefs.base.xml or cached/fetched HearthstoneJSON)
let db = CardDb::load(cfg.local_card_defs_path.as_deref(), cfg.auto_fetch_cards)?;

// 2. Create tracker, tailer, and match history
let mut tracker = GameTracker::new(cfg.sim_iterations);
let mut tailer = LogTailer::new(cfg.hearthstone_logs_dir.clone());
let mut history = MatchHistory::load();

// 3. Poll every ~100ms in your app/game loop
if tailer.poll(&mut tracker, &db, &mut history) {
    let snap: UiSnapshot = tracker.snapshot(&db);
    // Optional: forward tracker.pending_bobs_buddy_job.take() to BobsBuddyClient
    // Render snap.phase, snap.turn, snap.lobby, snap.buffs, snap.available_tribes,
    // snap.last_combat_odds, snap.hero_choices, etc.
}
```

### 8. Ready-to-Use Prompt for Your Friend's AI

> Clone this repository and port/integrate it for **Windows**. Read the "Windows Integration Guide" in `README.md` first.
>
> 1. Keep `log_parser.rs`, `tailer.rs`, `state.rs`, `card_defs.rs`, `simulator.rs`, `hero_stats.rs`, `comp_stats.rs`, `history.rs`, and `art_cache.rs` unchanged in behavior (they are already OS-agnostic).
> 2. Update `src/config.rs` to detect native Windows paths (`C:\Program Files (x86)\Hearthstone`, `%LOCALAPPDATA%\Blizzard\Hearthstone`, `%APPDATA%\hdt-rs`, `%LOCALAPPDATA%\hdt-rs`).
> 3. Gate `gtk4-layer-shell` to Linux in `Cargo.toml` and replace the `hyprctl` calls in `src/ui/mod.rs` and layer-shell click-through in `src/ui/overlay.rs` with Win32 equivalents (`FindWindowW`, `GetClientRect`, `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE`), **or** expose the core as a headless module driving our existing Windows UI/game loop via `LogTailer::poll` + `GameTracker::snapshot`.
> 4. In `src/bobs_buddy.rs`, pass `CREATE_NO_WINDOW` when spawning `BobsBuddyBridge.exe` on Windows (and fall back cleanly to `simulator.rs` if the DLLs aren't present).
> 5. Verify with `cargo test`, `--check-config`, and `--replay <Power.log>`.

---

## Linux / Hyprland Quick Start

```bash
cargo test
cargo build --release
./target/release/hdt-rs --check-config
./target/release/hdt-rs
```

Requires GTK4 development headers (`gtk4 >= 4.14`) and `gtk4-layer-shell`.

### CLI Flags

| Flag | Description |
| --- | --- |
| *(none)* | Launch overlay & control panel |
| `--check-config` | Verify paths, `log.config`, `client.config`, CardDefs, HeroStats, CompStats |
| `--refresh-cards` | Force-download latest `cards.json` from HearthstoneJSON |
| `--refresh-heroes` | Force-refresh BG hero tier/pick-rate stats |
| `--refresh-comps` | Force-refresh BG meta comps tier list |
| `--replay <file>` | Offline replay of a Hearthstone `Power.log` |

---

## Disclaimer

This is an unofficial, fan-made companion project not affiliated with or endorsed by Blizzard Entertainment or Hearthstone Deck Tracker. Use at your own discretion; it only reads Hearthstone's officially supported log files (`Power.log`) and public community data feeds.
