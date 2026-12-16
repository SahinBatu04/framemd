# Benchmark Cross-Validation & Competitor Comparison

> **Reproducibility:** Run `python scripts/cross_validate_presentmon.py` to capture a live Windows DXGI ETW stream directly via Intel `PresentMon-2.6.0-x64.exe` (`--v2_metrics --qpc_time_ms --exclude_dropped`), compute ground-truth FPS percentiles independently in Python, and compare against `framemd-service.exe verify-presentmon-csv`.

---

## 1. Live DXGI Stream Cross-Validation: Intel PresentMon v2.6.0 Raw CSV vs FrameMD

On a live 7-second Windows 11 DXGI capture (`Hardware Composed: Independent Flip`, non-elevated `Performance Log Users` ETW session), the exact same captured CSV stream was evaluated independently by:
1. **Standalone Reference (`scripts/cross_validate_presentmon.py`):** Python `csv.DictReader` directly aggregating Intel PresentMon v2.6.0 `FrameTime` rows on the primary `SwapChainAddress`.
2. **FrameMD Engine (`framemd-service.exe verify-presentmon-csv`):** Production `sidecar::parse_presentmon_row`, swapchain selector, `coalesce_frame_gen_samples`, and `percentile_f64`.

| Metric | Intel PresentMon v2.6.0 Raw Reference | FrameMD Parser & Metrics Engine | Absolute Difference | Relative Error |
|---|---:|---:|---:|---:|
| Parsed Frames (Primary SwapChain) | `183` | `183` | `0` | `0.0000%` |
| Average Frame Time (`ms`) | `37.80 ms` | `37.80 ms` | `0.00 ms` | `0.0000%` |
| Average FPS | `26.46 FPS` | `26.46 FPS` | `0.00 FPS` | `0.0000%` |
| **1% Low FPS (`p99`)** | `20.34 FPS` | `20.34 FPS` | `0.00 FPS` | `0.0000%` |
| **0.1% Low FPS (`p999`)** | `19.79 FPS` | `19.79 FPS` | `0.00 FPS` | `0.0000%` |
| Detected Stutters | `0` | `0` | `0` | — |

### Real Engineering Defect Caught During Cross-Validation
During initial execution of `scripts/cross_validate_presentmon.py`, standalone `PresentMon-2.6.0-x64.exe --output_file` prepended a **UTF-8 BOM (`\uFEFF`)** before `Application` on line 1, causing naive header matching (`cols.contains(&"Application")`) to miss line 1 (`"\uFEFFApplication"`). Both `sidecar.rs` and `validation.rs` were patched to strip leading `\u{FEFF}` before header parsing.

### Frame-Time Metric Definition Note (CapFrameX / PresentMon Alignment)
- **Average FPS:** `1000.0 / mean(FrameTime_ms)` (identical to PresentMon & CapFrameX total-frames / total-time definition).
- **1% Low / 0.1% Low:** `1000.0 / P99(FrameTime_ms)` and `1000.0 / P99.9(FrameTime_ms)` using nearest-rank percentile on raw frame times (note: CapFrameX also offers *1% Low Average* — mean of the slowest 1% frames — which is typically slightly lower than the P99 boundary value during extreme single-frame freezes).
- **DLSS / FSR Frame Generation:** Raw FPS reflects total presented cadence, while FrameMD's stutter detector merges `< 1.2 ms` Frame-Gen paired intervals (`coalesce_frame_gen_samples`) so interpolated pairs do not collapse the 120-frame moving median and generate hundreds of false minor stutters.

---

## 2. Honest Feature & Architecture Comparison Matrix

This matrix intentionally highlights both **where FrameMD adds value** and **where mature tools currently outperform FrameMD**:

| Capability | **FrameMD (v0.2.0)** | **CapFrameX** | **Intel PresentMon** | **MSI Afterburner + RTSS** |
|---|---|---|---|---|
| **Primary Goal** | Automated post-session bottleneck correlation + plain-language fixes | Deep enthusiast benchmarking & percentile comparison | Low-level GPU/CPU ETW capture & latency telemetry | Live in-game HUD overlay & GPU overclocking/fan curves |
| **Frame Capture Source** | Intel PresentMon v2.6.0 ETW (SHA-256 verified) | PresentMon ETW | Native Intel ETW | RTSS DirectX/Vulkan API hooking |
| **In-Game DLL / Hook Injection** | **None (0 hooks, 0 overlays)** | Optional RTSS overlay | Optional PresentMon overlay | **Yes (RTSS swapchain hook)** |
| **Kernel Drivers Required** | **None** | LibreHardwareMonitor / WinRing0 (for full sensors) | None | Optional kernel driver (MSI / RivaTuner) |
| **Automated Diagnostic Rules** | **17 deterministic rules** (FPS/hardware + Wi-Fi vs. ISP network + `Alt+F11` bookmarks + single-source thresholds) | Stutter threshold % & manual analysis | Raw metrics / graphs (no automated rule diagnosis) | None (manual sensor reading) |
| **Non-Technical UX (`Simple` Mode)** | **Yes (0–100 smoothness score + actionable steps)** | Enthusiast-oriented | Engineer-oriented | Enthusiast-oriented |
| **NVIDIA GPU Sensors** | Yes (dynamic `nvml.dll`) | Yes (NVAPI + NVML) | Yes (Intel/NV/AMD) | Yes (full OC + voltage + fan) |
| **AMD / Intel GPU Sensors** | **WDDM/DXGI/PDH (Real GPU %, Dedicated/Shared VRAM, WDDM Temp/Mem Clock; zero drivers)** | **Full (AMD ADL/ADLX, Intel IGCL)** | **Full (all vendors)** | **Full (all vendors)** |
| **Multi-PC Battle-Testing** | **Early (single dev laptop + 150-case validation suite)** | **Mature (thousands of users)** | **Mature (Intel official)** | **Mature (industry standard)** |
| **Code Signing / SmartScreen** | **Unsigned (SHA256SUMS.txt; OSS signing planned)** | Signed | Signed (Intel) | Signed (MSI) |

### Summary of Honest Positioning
- Choose **MSI Afterburner + RTSS** if you want real-time in-game HUD overlays, custom voltage/fan curves, or GPU overclocking.
- Choose **CapFrameX** or **Intel PresentMon** if you are running hardware reviews across AMD/Intel GPUs and want deep percentile comparison tables or live overlay graphs.
- Choose **FrameMD** if you want a **strictly zero-injection, zero-kernel-driver** background watcher that stays out of your game process and automatically translates frame-time freezes into correlated hardware/config findings and concrete remediation steps.
