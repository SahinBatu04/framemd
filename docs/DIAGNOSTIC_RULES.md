<!-- AUTO-GENERATED FROM crates/framemd-core/src/thresholds.rs — DO NOT EDIT MANUALLY.
     Run `framemd-service.exe sync-docs` to regenerate after updating canonical thresholds. -->

# Diagnostic Rules Catalog (17 Deterministic Rules)

> **Epistemic Scope (Correlation != Causation):** Every finding produced by FrameMD reports **observed temporal co-occurrence (correlation)** or deterministic Windows kernel/hardware configuration states — **never unproven causal proof**. Thresholds below are engineering heuristics defined in a single source of truth ([`thresholds.rs`](../crates/framemd-core/src/thresholds.rs) & [`config/thresholds.json`](../config/thresholds.json)) and validated against controlled experiments in [`docs/VALIDATION.md`](VALIDATION.md).

---

## 1. Spike Detection & Signal Correlation Math

### Moving-Median Baseline & Frame-Generation Coalescing
- **Frame-Gen Coalescing (`< 1.2 ms`):** DLSS 3 / FSR 3 Frame Generation produces sub-millisecond paired present intervals (`~0.2–0.8 ms`) that would collapse a naive rolling median below 1 ms. Intervals `< 1.2 ms` are merged onto the following presented frame; Frame Generation is flagged when at least `4` samples and `>= 10%` of intervals fall below `1.2 ms`.
- **Window Length (`120` frames):** Corresponds to 2.0 s @ 60 FPS, 1.0 s @ 120 FPS, or 0.5 s @ 240 FPS. Using the **median** rather than mean gives a 50% breakdown point so clusters of stalls cannot inflate the baseline and mask subsequent hitches.
- **Baseline Floor (`2.5 ms` = 400 FPS):** Prevents ultra-high-FPS menus from collapsing relative thresholds into imperceptible sub-5 ms micro-jitter.
- **Spike Threshold:** A frame is flagged as a stutter only when `window.len() >= 10` and:
  $$\text{frame\_time\_ms} > \max(2.5 \cdot M,\; M + 15.0,\; 21.0)$$
  requiring at least `21.0 ms` (momentary drop below ~47.6 FPS) to reject benign high-refresh pacing jitter.
- **Severity & Debounce:** `freeze` if `> 100.0 ms` (standard perceptual motion-halt boundary); `major` if `> max(4.0 * M, M + 35.0)`; otherwise `minor`. Consecutive events within `80 ms` are merged so one stall's recovery frames are not double-counted.
- **Correlation Window (`±900 ms`):** Matches 1 Hz telemetry cadence (`PDH` / `NVML` / `NtQuerySystemInformation`) plus OS scheduler jitter, guaranteeing nearest-neighbor coverage around each spike timestamp.

### Hybrid Lift & Chronic Detection (Resolving the Lift Paradox)

$$\text{Lift} = \frac{P(\text{signal} \mid \text{spike})}{P(\text{signal} \mid \text{session}) + 0.05}$$

- **Why `0.05` (Laplace / Additive Smoothing Prior):** Unsmoothed Lift diverges toward $+\infty$ when a signal is rare (`P(signal | session) -> 0`). Adding `0.05` bounds maximum Lift to `20.0`, prevents single-blip ratio explosion, and stabilizes estimates on short captures while preserving ordering when `P(base) >= 0.05`.
- **Why `1.35`:** Requires the telemetry signal to appear at least **35% more frequently inside spike windows** than across the session baseline (adjusted for the smoothing prior).
- **Why Chronic Fallback (`>= 22%` of spikes):** If a fault persists across 100% of a session (`P(base) = 1.0`, e.g., constant thermal throttling), even `P(signal | spike) = 1.0` yields `Lift = 1.0 / 1.05 = 0.95 < 1.35` (the *Lift Paradox*). Hybrid rules (`DISK_BOTTLENECK`, `DPC_DRIVER_LATENCY`, `SHADER_PSO_COMPILE`) therefore fire when `count >= 3` (or `>= 2` with a freeze and `Lift >= 2.2`) AND either `Lift >= 1.35` OR `P(signal | spike) >= 0.22`.

### Ring Buffer Capacities
- **Raw frames (`SessionRingBuffer`):** `360000` samples (~1 hour @ 100 FPS).
- **Telemetry signals (1 Hz):** `14400` windows (4 hours @ 1 Hz).

---

## 2. Canonical 17-Rule Reference Table

| # | Rule ID | Category | Exact Trigger Condition (from `thresholds.rs`) |
|---|---|---|---|
| 1 | `WRONG_GPU_IGPU` | `hardware` | Active adapter is iGPU while a discrete GPU is present (`active_gpu_is_igpu && has_discrete_gpu`). |
| 2 | `POWER_LIMIT_BATTERY` | `config` | `GetSystemPowerStatus` reports `power_source == "battery"`. |
| 3 | `OVERLAY_CONFLICT` | `config` | `>= 2` distinct active overlay tools detected simultaneously. |
| 4 | `CPU_THERMAL_THROTTLE` | `hardware` | Peak CPU temp `>= 93.0°C` AND (`>= 3` hot spikes OR `>= 15%` hot signals OR `>= 1` spike at `>= 97.0°C`). Critical at `>= 97.0°C` or `>= 10` spikes. |
| 5 | `THERMAL_POWER_THROTTLE` | `hardware` | Dedicated GPU peak temp `>= 84.0°C` OR `>= 3` spikes with NVML HW thermal/power-brake throttle (`SW_POWER_CAP` excluded). Critical at `>= 87.0°C`. |
| 6 | `VRAM_OVERCOMMIT` | `hardware` | `>= 3` spikes with VRAM `>= 85.0%` / spill `> 256 MB`, OR peak VRAM `>= 91.0%`, OR (`>= 85.0%` with `>= 2` freezes or pacing consistency `< 45%`). Critical at `>= 93.0%` or (`>= 88.0%` & `>= 5` freezes). |
| 7 | `RAM_PRESSURE` | `hardware` | Min available RAM `< 1150 MB` AND (`>= 2` correlated spikes OR `< 800 MB` anywhere). Critical at `< 700 MB`. |
| 8 | `BG_CPU_SPIKE` | `background` | Closable non-system, non-anti-cheat process at `>= 6.0%` normalized CPU during `>= 2` spikes OR peak `>= 9.0%` (signal peak `>= 8.5%`). Warning at `>= 14.0%` or `>= 4` hits. |
| 9 | `CPU_BOUND_UNCAPPED` | `config` | `>= 15` buckets, `0 < gpu_util_avg < 55%`, `avg_fps >= 110`, AND (`cpu_temp_peak >= 88.0°C` OR `spikes >= 5`). |
| 10 | `SEVERE_FREEZE_SPIKES` | `game` | `>= 2` freeze spikes (`> 100 ms`) OR single stall `>= 350 ms`. Critical at `>= 5` freezes or `>= 600 ms`. |
| 11 | `DISK_BOTTLENECK` | `hardware` | Hybrid Lift/chronic correlation with PhysicalDisk `Avg. Disk sec/Transfer >= 30.0 ms`. |
| 12 | `DPC_DRIVER_LATENCY` | `driver` | Hybrid Lift/chronic correlation with PDH `% DPC Time >= 2.5%` or `% Interrupt Time >= 3.0%`. |
| 13 | `SHADER_PSO_COMPILE` | `game` | Hybrid Lift/chronic correlation with isolated `>= 45.0 ms` hitches paired with disk read `>= 40 MB/s` & CPU `>= 65%` (while not GPU-throttled or VRAM-spilling). |
| 14 | `SYSTEM_CONFIG_AUDIT` | `config` | `D3DKMTQueryAdapterInfo(WDDM_2_7_CAPS)` reports `hags_enabled == Some(false)` OR registry reports `game_mode == Some(false)` (`None`/unknown is never falsely flagged). |
| 15 | `DISPLAY_REFRESH_SUBOPTIMAL` | `config` | Panel max refresh `>= 100 Hz` and active refresh is `> 5 Hz` below panel maximum at current resolution. |
| 16 | `NETWORK_WIFI_JITTER` | `network` | Passive local-gateway ICMP RTT spikes `>= 18.0 ms` (`>= 2` windows) OR gateway jitter `>= 8.0 ms` OR local packet loss `>= 2.0%`. Isolates home Wi-Fi/router lag from PC FPS issues. |
| 17 | `NETWORK_ISP_LAG` | `network` | Local gateway remains clean (`< 10.0 ms`) while external ICMP target (`1.1.1.1` or user-configured host) spikes `>= +40 ms` above median / `>= 110 ms` (`>= 2` windows) OR external packet loss `>= 2.0%`. |
