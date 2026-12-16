# FrameMD Architecture

FrameMD splits responsibilities across isolated components so gaming overhead stays minimal and telemetry remains strictly read-only:

1. **`framemd-core` (Pure Rust Library):**
   - **Single Source of Truth (`thresholds.rs` & `config/thresholds.json`):** Centralizes every ring-buffer capacity, spike-detector constant, smoothing prior, and rule threshold; `docs/DIAGNOSTIC_RULES.md` is auto-generated from this source and verified in CI.
   - **SQLite WAL Persistence (`db/`):** `PRAGMA journal_mode = WAL` storing `sessions`, `frame_buckets` (including passive dual-target ICMP ping columns), `spike_events`, `findings`, `user_bookmarks`, `setting_measurements`, `config_snapshots`, and `games`, plus additive column migrations and historical session re-analysis (`reanalyze_all_sessions`).
   - **Bounded `SessionRingBuffer`:** Retains up to **`360,000` raw frame samples** (~1 hour @ 100 FPS) and **`14,400` 1 Hz telemetry windows** (4 hours @ 1 Hz) in bounded memory.
   - **Detection & Settings Engine (`detector/`, `game_settings.rs`):** DLSS/FSR Frame-Generation `< 1.2 ms` sub-present coalescing, `120`-frame moving-median spike detector (`M >= 2.5 ms` floor, `>= 21.0 ms` stutter threshold), `BottleneckProfile` classification, `17` deterministic correlation & network/configuration rules, `Alt+F11` `±1.5 s` FPS-vs-Wi-Fi-vs-ISP bookmark evaluation, and an extensible 15-game + 12-setting universal graphics impact database (`config/game_settings_db.json`).

2. **`framemd-ipc` (Hardened Win32 Named Pipe JSON-RPC 2.0):**
   - Newline-delimited JSON-RPC 2.0 over `\\.\pipe\framemd-v1`.
   - Enforces `PIPE_REJECT_REMOTE_CLIENTS` and an explicit **owner-only Win32 DACL** (`SECURITY_ATTRIBUTES` scoped to the current user SID) so neither remote hosts nor other local accounts can query telemetry or stop the daemon.

3. **`framemd-service` (Telemetry Collector, CLI & Watchdog Daemon):**
   - Passive Win32/PDH/DXGI/NVML/D3DKMT telemetry collectors, user-mode `iphlpapi.dll` dual-target ICMP ping worker (`net_probe.rs`), and SHA-256 verified PresentMon v2.6.0 sidecar.
   - `daemon` subcommand runs inside a crash-resilient watchdog supervisor (`catch_unwind` + bounded restart backoff + local log) polling tracked games every 3s at ~0% idle CPU, accepting `capture.bookmark` over the hardened Named Pipe, and writing full session reports on game exit.
   - `export-diag` exports a PII-free hardware/threshold/metrics diagnostic bundle for external bug reports.

4. **`framemd-tray` (Pure Win32 System Tray, < 5 MB RAM):**
   - WebView-free Win32 notification-area agent (`Shell_NotifyIconW`) for Toast/Balloon alerts, quick UI launch, and automatic daemon health monitoring/restart when watcher mode is enabled.

5. **`framemd-app` (`Tauri v2` + `Svelte 5`):**
   - On-demand standalone desktop UI with `custom-protocol` embedded assets (`app/dist/`), zero local HTTP port exposure, Dark/Light mode + 10 high-contrast `oklch()` palettes, and native Win32 `RegisterHotKey` (`Alt+F10` capture toggle, `Alt+F11` stutter bookmark).

6. **`framemd-launcher` (`FrameMD.exe`):**
   - Single-file self-extracting launcher caching versioned runtime binaries under `%LOCALAPPDATA%\FrameMD\runtime\` and focusing any existing window on repeat launches.

---

## PresentMon Sidecar Versioning & Update Policy

FrameMD bundles Intel PresentMon CLI (`sidecar/PresentMon-2.6.0-x64.exe`, MIT License) and verifies its SHA-256 hash against `sidecar/SHA256SUMS.txt` and `PRESENTMON_SHA256` before every launch:

1. **Pinned Release Verification:** Any binary mismatch immediately aborts sidecar execution and falls back to passive sensor-only mode.
2. **Controlled Upgrades:** Upgrading PresentMon requires updating `PRESENTMON_VERSION` + `PRESENTMON_SHA256` in `crates/framemd-service/src/sidecar.rs`, refreshing `sidecar/SHA256SUMS.txt`, verifying CSV header compatibility (`parse_presentmon_row` unit tests + live cross-validation script `scripts/cross_validate_presentmon.py`), and cutting a new versioned release with updated `release/SHA256SUMS.txt`.
3. **Repository Hygiene:** Sidecar `.exe` binaries are excluded from Git via `.gitignore` and fetched/verified in CI from official Intel GitHub releases against `sidecar/SHA256SUMS.txt`.
