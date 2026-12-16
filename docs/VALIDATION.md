# FrameMD Validation Report & Controlled Ground-Truth Experiments

> **Reproducibility:** Every table and telemetry value in this document was generated directly by running `framemd-service.exe run-validation` (`crates/framemd-service/src/validation.rs`) against the canonical thresholds in [`config/thresholds.json`](../config/thresholds.json).

---

## 1. Methodology & Scope Separation

To avoid conflating software correctness with real-world hardware generalization, validation is strictly separated into **two distinct tiers**:

1. **Tier A — Live Host Controlled Hardware Experiments (`LIVE-01` .. `LIVE-04`):** Uses FrameMD's real Windows telemetry collectors (`pdh_sys::SystemSampler`, `ntdll!NtQuerySystemInformation`, `GlobalMemoryStatusEx`, `nvml.dll`) on a physical Windows 11 host under controlled induced load (real external CPU worker process, real 1,024 MB physical memory allocation, live NVML/ACPI thermal readings).
2. **Tier B — 15-Rule Deterministic Fault-Injection Benchmark (`150` Labeled Scenarios):** Feeds 10 labeled ground-truth scenarios per rule (5 positive variants across acute/chronic/boundary intensities + 5 negative variants including sub-threshold values, single transient spikes, excluded system/anti-cheat processes, and DLSS/FSR Frame-Gen `< 1.2 ms` pairs) through production `detect_spikes` + `analyze_session_deep`.

**Testbed Profile (Anonymized):**
- OS: Windows 11 Home (Build 26200, non-English locale `tr-TR` testing English PDH counter resilience)
- CPU / RAM: 6C/12T mobile Ryzen processor, 16 GB DDR5 (`15,654 MB` usable)
- GPU / Display: Hybrid iGPU + 8 GB discrete RTX-class GPU (`8,188 MB` NVML VRAM), 200 Hz panel
- Privilege: Standard user in `BUILTIN\Performance Log Users` (non-elevated ETW)

---

## 2. Tier A: Live Host Controlled Stress Experiments

| Exp ID | Experiment | Expected Outcome | Observed Result | Measured Real Telemetry Evidence | Status |
|---|---|---|---|---|---|
| `LIVE-01` | Idle Clean Baseline (PDH + NVML + Flat 120 FPS stream) | `0` spikes; `0` false GPU/VRAM/RAM/Disk/DPC/Shader findings | `0` spikes; `0` false GPU/VRAM/RAM/Disk/DPC/Shader findings *(observed `CPU_THERMAL_THROTTLE` — see note below)* | `samples = 4` @ 1 Hz, `min_ram = 5,469 MB`, `max_gpu_temp = 63.0°C`, `max_bg_cpu = 8.6%` | **PASS** *(see thermal soak note)* |
| `LIVE-02` | Induced Real Background CPU Load (external 3-thread `python.exe` worker) | Detect `"python.exe"` `>= 6.0%` CPU & emit `BG_CPU_SPIKE` | Emitted `BG_CPU_SPIKE` identifying exact `"python.exe"` process | `measured_worker_process = "python.exe"`, `measured_worker_peak_cpu_pct = 8.5%`, `correlated_spikes = 3` | **PASS** |
| `LIVE-03` | Induced Real RAM Allocation Delta (`1,024 MB` touched buffer) | Detect `>= 700 MB` drop & recovery upon deallocation | Measured exact `1,022 MB` drop (**99.8% accuracy**, `0.2%` error) & full recovery | `avail_before = 5,489 MB` -> `avail_during = 4,467 MB` (`-1,022 MB`) -> `avail_after = 5,487 MB` | **PASS** |
| `LIVE-04` | Live NVML + ACPI Localized Thermal Sanity | Finite, physically valid GPU/VRAM/CPU readings | Valid NVML + non-English PDH ACPI thermal zone read | `gpu_temp = 63.0°C`, `vram = 2,377 / 8,188 MB`, `acpi_cpu_temp = 99.1°C`, `nvml_throttle = ["sw_thermal_slowdown"]` | **PASS** |

> [!NOTE]
> **Honest Field Observation from `LIVE-01` & `LIVE-04`:** Because `run-validation` executed immediately after a multi-core Rust build, the laptop's ACPI thermal zone remained thermally soaked at **`99.1°C`**. As a result, `CPU_THERMAL_THROTTLE` accurately fired on its chronic `>= 93°C` ratio rule (`>= 15%` of signals) even during the 0-spike baseline. This confirms real sensor sensitivity on non-English Windows while also demonstrating an inherent trade-off of chronic temperature alerts when a laptop is already hot before a session begins.

---

## 3. Tier B: 15-Rule Deterministic Confusion Matrix (`N = 150` Scenarios)

Each of the 15 canonical rules was evaluated across 5 positive ground-truth variants and 5 negative ground-truth variants (including boundary values right below canonical thresholds, single transient hitches, and excluded OS/anti-cheat processes such as `vgc.exe`, `dwm.exe`, `System`):

| # | Rule ID | TP | FP | TN | FN | Precision | Recall | F1 | FPR | FNR |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | `WRONG_GPU_IGPU` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 2 | `POWER_LIMIT_BATTERY` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 3 | `OVERLAY_CONFLICT` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 4 | `CPU_THERMAL_THROTTLE` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 5 | `THERMAL_POWER_THROTTLE` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 6 | `VRAM_OVERCOMMIT` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 7 | `RAM_PRESSURE` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 8 | `BG_CPU_SPIKE` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 9 | `CPU_BOUND_UNCAPPED` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 10 | `SEVERE_FREEZE_SPIKES` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 11 | `DISK_BOTTLENECK` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 12 | `DPC_DRIVER_LATENCY` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 13 | `SHADER_PSO_COMPILE` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 14 | `SYSTEM_CONFIG_AUDIT` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| 15 | `DISPLAY_REFRESH_SUBOPTIMAL` | 5 | 0 | 5 | 0 | 100.0% | 100.0% | 100.0% | 0.0% | 0.0% |
| **Total** | **All 15 Rules (150 Scenarios)** | **75** | **0** | **75** | **0** | **100.0%** | **100.0%** | **100.0%** | **0.0%** | **0.0%** |

---

## 4. Threats to Validity & Honest Limitations

1. **Specification Accuracy != Universal Wild-World Accuracy:** Achieving `100%` Precision/Recall on Tier B proves that **every rule strictly obeys its mathematical specification** (zero Lift Paradox suppression, zero Frame-Gen median collapse, zero accidental trigger on sub-threshold or excluded system processes). It does **not** prove `100%` diagnostic accuracy across every unseen game engine or hardware SKU.
2. **Non-Destructive Live Stress Boundary:** Tier A verified live OS CPU load (`LIVE-02`), live physical RAM allocation delta (`LIVE-03`), and live NVML/ACPI readings (`LIVE-04`). Faults requiring destructive thermal stress (`GPU >= 84°C`), kernel-mode DPC hangs (`>= 2.5%`), or live VRAM OOM inside a running DX12 game were validated via Tier B fault injection rather than risking host instability.
3. **Single-Host Sample Size:** Real-world gameplay testing still spans a single developer laptop plus synthetic multi-hardware profiles; external multi-PC validation (AMD, Intel, desktops, multi-monitor) is tracked in [`docs/TESTING_GUIDE.md`](TESTING_GUIDE.md).
4. **Threshold Calibration Bias:** Current numeric thresholds were calibrated as practical engineering priors for 8–16 GB GPUs and 16 GB RAM gaming systems; future releases may expose user-tunable profiles via `config/thresholds.json`.
