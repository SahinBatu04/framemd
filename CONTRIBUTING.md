# Contributing to FrameMD

Thank you for your interest in contributing to **FrameMD**!
FrameMD is built around **honest, passive, zero-injection Windows telemetry**, reproducible deterministic rules, and clean cross-vendor hardware support.

---

## Core Design Principles (Please Read Before Opening a PR)

1. **Strictly Passive & Zero-Injection:** Never introduce `OpenProcess(PROCESS_VM_READ | PROCESS_VM_WRITE)`, `ReadProcessMemory`, `WriteProcessMemory`, `VirtualAllocEx`, `CreateRemoteThread`, `SetWindowsHookEx`, or custom/unsigned kernel drivers (`WinRing0`, `RTCore64`, etc.). CI enforces `0` forbidden PE imports automatically.
2. **Single Source of Truth for Rules & Thresholds:** Every diagnostic threshold lives in `crates/framemd-core/src/thresholds.rs`. After modifying any rule or constant, regenerate `config/thresholds.json` and `docs/DIAGNOSTIC_RULES.md`:
   ```powershell
   cargo run -p framemd-service -- sync-docs
   ```
   CI fails if `thresholds.rs`, `config/thresholds.json`, and `docs/DIAGNOSTIC_RULES.md` drift out of sync.
3. **Privacy-First (Zero PII):** Never commit personal paths, usernames, hostnames, `.db` files, or local signing certificates. All exports (`export-diag`, HTML, PNG) must remain strictly PII-free.
4. **Honest Language:** FrameMD reports *observed temporal correlations* and *deterministic OS/network states* — never overclaim causal proof or anti-cheat whitelisting guarantees.

---

## Local Development Setup (Windows 10 / 11 x64)

### Prerequisites
- **Rust stable** (`rustup`, MSVC `x86_64-pc-windows-msvc` recommended; MSYS2 UCRT64 `x86_64-pc-windows-gnu` also supported)
- **Node.js 22 LTS** & `npm`
- **Microsoft Edge WebView2 Runtime** (preinstalled on Windows 11)
- Optional (for real ETW frame capture & single-file launcher builds): Intel PresentMon v2.6.0 placed at `sidecar/PresentMon-2.6.0-x64.exe` matching the SHA-256 digest in `sidecar/SHA256SUMS.txt`.

### Build & Run
```powershell
# 1. Install and build the Svelte 5 frontend
cd app
npm ci
npm run check
npm run build
cd ..

# 2. Run Rust formatting, linter, and full test suite
cargo fmt --all -- --check
cargo clippy --workspace --exclude framemd-launcher --all-targets -- -D warnings
cargo test --workspace --exclude framemd-launcher

# 3. Build portable single-file FrameMD.exe (requires sidecar/PresentMon-2.6.0-x64.exe)
.\scripts\build_release.ps1 -SkipFrontend
```

### MinGW GNU Toolchain Note
If you build with `x86_64-pc-windows-gnu` via MSYS2 UCRT64 instead of Visual Studio MSVC, create a local (gitignored) `.cargo/config.toml`:
```toml
[target.x86_64-pc-windows-gnu]
linker = "C:/msys64/ucrt64/bin/gcc.exe"
ar = "C:/msys64/ucrt64/bin/ar.exe"
rustflags = ["-C", "link-self-contained=no"]
```

---

## Contributing New Game Graphics Settings Profiles

You can add or refine per-game graphics settings recommendations directly in `config/game_settings_db.json` (no Rust changes required!):

1. Add a new object under `"games"` with unique `id`, lowercase `exe_patterns`, `title_keywords`, bilingual `engine_note_tr` / `engine_note_en`, and `settings` entries.
2. Keep FPS gain ranges realistic and separate GPU-bound vs. CPU-bound expectations honestly (`fps_gain_gpu_bound_pct`, `fps_gain_cpu_bound_pct`).
3. Verify schema parsing with:
   ```powershell
   cargo test -p framemd-core -- game_settings
   ```
4. If you have a real Before/After capture from your PC, feel free to share the session delta in your Pull Request!

---

## Pull Request Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --exclude framemd-launcher --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace --exclude framemd-launcher` passes (including doc-sync guard)
- [ ] `cd app && npm run check && npm run build` passes with 0 errors / 0 warnings
- [ ] No forbidden PE imports introduced
- [ ] No personal paths, secrets, `.exe` binaries, or `.db` files staged
