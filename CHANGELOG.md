# Changelog

All notable changes to **FrameMD** are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/).

## [0.2.1] - 2026-12-17

### Fixed
- **Live Capture Persistence on Window Close (`Close-to-Tray`):** Closing the FrameMD window (`X`) while a live game capture is active now hides the window cleanly into the system tray (`api.prevent_close()` + `window.hide()` + `framemd-tray --ui-tray`) instead of terminating the recording thread mid-session. Clicking the tray icon (left-click, double-click, or right-click *"Show / Open"*) or relaunching `FrameMD.exe` restores the exact live capturing window without spawning duplicates.
- **Background Watcher Daemon PID Tracking & Auto-Detection (`daemon.rs`):**
  - Preserves `seen_target_pids` across the entire session (including trailing PresentMon stdout pipe flushes after game exit) so Vanguard/anti-cheat protected games that emit `<unknown>` in PresentMon's `Application` column without Administrator elevation are always matched and saved cleanly.
  - Detects both explicitly tracked games (`games` table) and built-in popular game executables (including `TFTClient-Win64-Shipping.exe`, `VALORANT`, `CS2`, `Apex Legends`, etc.) automatically, with full lifecycle logging in `%LOCALAPPDATA%\FrameMD\daemon.log`.
  - Streams live watcher capture status (`active_exe`, FPS, frame count, `Alt+F11` bookmarks) over the hardened Named Pipe so opening FrameMD immediately displays the live auto-watcher capture bar and allows stopping/viewing the session from the UI or `Alt+F10`.
  - Pops system tray balloon notifications on both auto-capture start and report completion, and dynamically updates the tray hover tooltip with live FPS.
- **Lobby & Browser Capture Filter (`recorder/capture.rs`):** Excludes game launchers/lobbies (`LeagueClientUxRender.exe`, `RiotClientUx.exe`, `Steam`, `Discord`, browsers) and automatically upgrades desktop/lobby captures to the real game executable the instant the game starts presenting frames.

---

## [0.2.0] - 2026-12-16

### Added
- **Passive Dual-Target Network Monitoring (FPS vs. Home Wi-Fi vs. ISP):**
  - Native user-mode Win32 `iphlpapi.dll` (`GetBestRoute` + `IcmpSendEcho`, 1 Hz, 32 bytes, zero elevation / zero hooks) probing both the auto-discovered local router/gateway and a configurable external target (default `1.1.1.1`).
  - Two new deterministic rules synced via single-source `thresholds.rs` (total **17 rules**): **Rule 16 (`NETWORK_WIFI_JITTER`)** and **Rule 17 (`NETWORK_ISP_LAG`)**.
  - 5th live card (**Network & Ping**) on the Home Dashboard plus toggleable **Ping (ms)** overlay curve and session network summary in Session Report.
- **In-Game `Alt+F11` Stutter Bookmarking:**
  - Safe Win32 `RegisterHotKey` (`Alt+F11`, zero `SetWindowsHookEx`) with optional soft confirmation tone (`Beep`, zero focus steal) working across both manual captures and the background watcher daemon (`capture.bookmark` Named Pipe RPC).
  - Automatic `±1.5 s` window classification (`fps_hardware`, `wifi_router`, `isp_internet`, `both`, `clean`) rendered as clickable `⚑` chart pins and summary cards.
- **Bottleneck-Aware Graphics Settings Impact Guide (15 Games + Universal 12-Setting Guide):**
  - Extensible database (`config/game_settings_db.json` + optional `%LOCALAPPDATA%\FrameMD\game_settings_db.json` user override) covering 15 popular titles (*League of Legends, TFT, VALORANT, CS2, Dying Light: The Beast / DL2, Cyberpunk 2077, GTA V, RDR2, Fortnite, Apex Legends, PUBG, The Witcher 3, Elden Ring, Call of Duty / Warzone, Minecraft*) plus a 12-setting universal fallback.
  - Dynamic bottleneck sorting/warnings matched to each game's latest session (`BottleneckProfile` + peak VRAM %), 1-click jump from Session Report hardware findings, and 1-click personal A/B session binding persisted in SQLite (`setting_measurements`).
- **Dark / Light Mode & 10 WCAG 2.2 AA Color Palettes:**
  - Instant `☀ / ☾` topbar theme switch and 10 curated `oklch()` palettes in Settings, dynamically reflected across all HTML5 Canvas charts (`InteractiveChart`, `SessionComparePanel`, live CPU/GPU sparkline).
- **Dashboard & Library Quality-of-Life:**
  - Mini FrameMD self-overhead chip on Home Dashboard, live game search filter, and 1-click **"Compare Last 2 Sessions"** button in *My Games*.
- **Cross-Toolchain Portability & Local Authenticode Signing:**
  - `build.rs` scripts now support both MSVC (`rc.exe` + static WebView2) and MinGW GNU (`windres.exe` + `WebView2Loader.dll`), plus optional Authenticode SHA-256 signing helper (`scripts/sign_release.ps1`).

### Fixed
- Resilient `AppSettings` deserialization (`#[serde(default)]` + UTF-8 BOM stripping) so partial or externally edited `settings.json` files never reset preferences.
- Additive SQLite schema migrations (`frame_buckets.net_*`, `user_bookmarks`, `setting_measurements`) preserving existing session history safely.

---

## [0.1.0] - 2026-12-01

### Added
- Standalone desktop Windows diagnostics suite (`Tauri v2` + `Svelte 5` + Rust workspace: `framemd-core`, `framemd-ipc`, `framemd-service`, `framemd-tray`, `framemd-launcher`).
- Cross-vendor GPU telemetry: dynamic `nvml.dll` on NVIDIA + universal Windows WDDM `D3DKMT_ADAPTER_PERFDATA` / DXGI 1.4 `QueryVideoMemoryInfo` / PDH `GPU Engine` on AMD & Intel GPUs.
- SHA-256 verified Intel PresentMon v2.6.0 ETW frame-time pipeline with DLSS/FSR Frame Generation coalescing and 15 deterministic bottleneck/configuration rules.
- Before/After (A/B) Session Comparison with normalized `0% → 100%` FPS overlay and finding diff panel.
- One-click PII-free `1200×675` PNG summary card and offline single-file HTML+SVG report exports.
- Owner-only Win32 DACL + `PIPE_REJECT_REMOTE_CLIENTS` hardened Named Pipe IPC (`\\.\pipe\framemd-v1`) and crash-resilient background watcher daemon.
