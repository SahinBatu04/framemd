# Multi-PC External Testing Guide & Code-Signing Roadmap

> **Honest Status:** FrameMD's core engine, controlled stress experiments, and PresentMon CSV cross-validation have so far been verified on a single developer machine (Windows 11, AMD Ryzen 5 7640HS, NVIDIA RTX 4060 Laptop GPU, 16 GB RAM, 200 Hz display, Turkish locale). Real-world validation across **5–10 diverse PCs** requires external testers on AMD/Intel GPUs, desktops, multi-monitor setups, and other Windows builds/locales.

---

## 1. External Tester Hardware Matrix (Target Coverage)

| Profile | GPU Vendor | Form Factor | OS / Locale | Key Checks |
|---|---|---|---|---|
| Desktop NVIDIA | NVIDIA RTX 30/40/50 | Desktop | Win 10/11 (EN) | NVML fan %, GPU temp, multi-monitor refresh audit |
| Desktop AMD | AMD Radeon RX 6000/7000 | Desktop | Win 11 | DXGI VRAM budget fallback, zero crash when `nvml.dll` absent |
| Laptop Hybrid AMD+NVIDIA | AMD iGPU + NVIDIA dGPU | Laptop | Win 11 (non-EN) | PDH localized English counter API, iGPU routing check, EC fan fallback |
| Intel Arc / iGPU-Only | Intel Arc or UHD/Iris | Laptop/Desktop | Win 11 | No false `WRONG_GPU_IGPU` when no discrete GPU exists |
| Standard User (No ETW) | Any | Any | Win 10/11 | Clean fallback to passive sensor mode, zero UAC nag |
| Multi-Monitor Mixed Hz | Any | Desktop | Win 11 | Primary monitor refresh vs panel max accuracy |

---

## 2. 10-Minute External Test Protocol

1. **Verify Download Integrity:**
   ```powershell
   Get-FileHash .\FrameMD.exe -Algorithm SHA256
   ```
   Compare the hash against `SHA256SUMS.txt` published with the release.
2. **Launch & Home Dashboard Check:**
   - Open `FrameMD.exe` -> confirm CPU %, RAM %, uptime, GPU name, and display Hz populate within 2 seconds without console errors or crashes.
   - Check **System & Hardware** tab: verify HAGS, Game Mode, and monitor refresh rate match actual Windows Settings.
3. **Game Discovery Check:**
   - Open **My Games** -> click **Auto-Find Installed Games** -> verify uninstalled leftovers are NOT added and your actual games ARE found (or add one via **+ Scan Folder**).
4. **Live Capture & Report Check:**
   - Launch a game, press `Alt+F10` (or click **Start Live Capture**), play for at least **2 minutes**, stop capture, and inspect **Avg FPS**, **1% Low**, **Stutters**, and **Diagnostic Findings**.
   - Optional: compare the same gameplay segment against Intel PresentMon CLI or CapFrameX.
5. **Export PII-Free Diagnostic Bundle:**
   ```powershell
   framemd-service.exe export-diag > framemd_diag.json
   ```
   Inspect `framemd_diag.json` to confirm it contains **zero** username, hostname, or local file paths, then attach it to a GitHub Issue using `.github/ISSUE_TEMPLATE/bug_report.yml`.

---

## 3. Release Integrity & Windows Code-Signing Roadmap

### Current Verification (Available Today)
- Every release build produced via `scripts/build_release.ps1` or GitHub Actions `.github/workflows/release.yml` publishes `SHA256SUMS.txt` covering `FrameMD.exe`, `framemd-ui.exe`, `framemd-service.exe`, `framemd-tray.exe`, and `PresentMon-2.6.0-x64.exe`.
- Every release build is statically audited with `objdump -p` / `dumpbin /imports` to guarantee **0 forbidden memory/hook/driver imports**.

### Why Windows SmartScreen Warns on Unsigned Executables
- Portable executables without an Authenticode signature trigger Windows Defender SmartScreen ("Windows protected your PC") until signed with a trusted certificate and reputation builds.

### Planned Code-Signing Milestones
1. **Milestone A (Open-Source Signing — Zero Cost):** Apply for [SignPath Foundation](https://signpath.org/) free OSS code signing integrated directly into GitHub Actions release builds once the repository is public with reproducible builds enabled.
2. **Milestone B (Commercial / Instant Reputation):** Transition to **Azure Trusted Signing** (Microsoft's managed short-lived Authenticode service, ~\$9.99/mo) or an **EV Code Signing certificate** for immediate SmartScreen reputation on every tagged release.
