use serde::{Deserialize, Serialize};

// ============================================================================
// FrameMD Canonical Diagnostic Thresholds & Statistical Constants
// Single Source of Truth — docs/DIAGNOSTIC_RULES.md and config/thresholds.json
// are generated and verified against these exact values in CI.
// ============================================================================

/// Default raw frame capacity in `SessionRingBuffer` (~1 hour @ 100 FPS, bounded RAM).
pub const DEFAULT_MAX_FRAME_SAMPLES: usize = 360_000;
/// Minimum allowed raw frame ring buffer capacity (matches moving median window).
pub const MIN_RING_FRAME_SAMPLES: usize = 120;
/// Maximum 1 Hz telemetry signal windows retained in `SessionRingBuffer` (4 hours @ 1 Hz).
pub const MAX_SIGNAL_SAMPLES: usize = 14_400;

/// Rolling median window size in frames (0.5 s @ 240 FPS, 1.0 s @ 120 FPS, 2.0 s @ 60 FPS).
/// Median provides a 50% breakdown point so bursts of freezes cannot skew the baseline.
pub const MOVING_MEDIAN_WINDOW_FRAMES: usize = 120;
/// Minimum frames required in the rolling window before emitting spikes.
pub const MIN_BASELINE_WINDOW_FRAMES: usize = 10;
/// Floor applied to rolling baseline (2.5 ms = 400 FPS) to prevent sub-5ms micro-jitter spikes.
pub const BASELINE_FLOOR_MS: f64 = 2.5;
/// Multiplicative spike threshold factor (`ft > 2.5 * baseline`).
pub const SPIKE_MULTIPLIER: f64 = 2.5;
/// Additive spike threshold offset (`ft > baseline + 15.0 ms`).
pub const SPIKE_ADDITIVE_MS: f64 = 15.0;
/// Absolute minimum frame time to classify as a perceptual stutter (`21.0 ms` ≈ < 47.6 FPS hitch).
pub const MIN_STUTTER_FRAME_TIME_MS: f64 = 21.0;
/// Major spike multiplicative threshold (`4.0 * baseline`).
pub const MAJOR_SPIKE_MULTIPLIER: f64 = 4.0;
/// Major spike additive offset (`baseline + 35.0 ms`).
pub const MAJOR_SPIKE_ADDITIVE_MS: f64 = 35.0;
/// Freeze classification threshold (`> 100.0 ms`, standard perceptual motion-halt boundary).
pub const FREEZE_FRAME_TIME_MS: f64 = 100.0;
/// Minimum gap between consecutive emitted spikes (merges single-stall recovery frames).
pub const SPIKE_DEBOUNCE_MS: i64 = 80;

/// DLSS / FSR Frame-Generation paired sub-present interval merge threshold (`< 1.2 ms`).
pub const FRAME_GEN_SUB_MS_THRESHOLD_MS: f64 = 1.2;
/// Minimum sub-ms sample count to flag Frame Generation presence.
pub const FRAME_GEN_MIN_SUB_SAMPLES: usize = 4;
/// Minimum percentage of sub-ms samples (`>= 10%`) to flag Frame Generation presence.
pub const FRAME_GEN_MIN_SUB_PCT: usize = 10;

/// Symmetric temporal correlation window (`±900 ms`) matching 1 Hz telemetry cadence + OS jitter.
pub const CORRELATION_WINDOW_MS: i64 = 900;

/// Additive Laplace smoothing prior in Lift = P(sig|spike) / (P(sig|session) + 0.05).
/// Bounds maximum Lift to 20.0 and eliminates division-by-zero blowup on rare signals.
pub const LIFT_SMOOTHING_PRIOR: f64 = 0.05;
/// Minimum Lift ratio (`1.35` = >= 35% higher observed frequency during spikes vs baseline).
pub const MIN_LIFT_THRESHOLD: f64 = 1.35;
/// Chronic spike share fallback (`>= 22%` of spikes) resolving the Lift Paradox for persistent faults.
pub const CHRONIC_SPIKE_SHARE_MIN: f64 = 0.22;
/// Standard minimum correlated spike count for hybrid rules.
pub const HYBRID_MIN_SPIKES: usize = 3;
/// High-impact freeze shortcut: 2 spikes allowed if a freeze occurred and Lift >= 2.2.
pub const HYBRID_FREEZE_MIN_SPIKES: usize = 2;
pub const HYBRID_FREEZE_MIN_LIFT: f64 = 2.2;
/// High-confidence escalation thresholds for hybrid rules.
pub const HYBRID_HIGH_CONF_LIFT: f64 = 3.0;
pub const HYBRID_HIGH_CONF_PBASE: f64 = 0.35;
pub const HYBRID_MED_CONF_LIFT: f64 = 1.8;

// --- Rule-Specific Engineering Thresholds ---

/// Rule 3: OVERLAY_CONFLICT — minimum simultaneous detected overlay processes.
pub const OVERLAY_CONFLICT_MIN_COUNT: usize = 2;

/// Rule 4A: CPU_THERMAL_THROTTLE — ACPI thermal zone / CPU temperature thresholds (°C).
pub const CPU_THERMAL_WARN_C: f64 = 93.0;
pub const CPU_THERMAL_CRIT_C: f64 = 97.0;
pub const CPU_THERMAL_MIN_SPIKES: usize = 3;
pub const CPU_THERMAL_CHRONIC_RATIO: f64 = 0.15;
pub const CPU_THERMAL_CRIT_SPIKE_COUNT: usize = 10;

/// Rule 4B: THERMAL_POWER_THROTTLE — GPU thermal / hardware slowdown thresholds (°C).
pub const GPU_THERMAL_WARN_C: f64 = 84.0;
pub const GPU_THERMAL_CRIT_C: f64 = 87.0;
pub const GPU_THERMAL_MIN_SPIKES: usize = 3;

/// Rule 5: VRAM_OVERCOMMIT — dedicated VRAM saturation & shared-memory spillover thresholds.
pub const VRAM_SPILL_FRACTION: f64 = 0.85;
pub const VRAM_SPILL_THRESHOLD_MB: f64 = 256.0;
pub const VRAM_WARN_PCT: f64 = 85.0;
pub const VRAM_ALWAYS_PCT: f64 = 91.0;
pub const VRAM_CRIT_PCT: f64 = 93.0;
pub const VRAM_CRIT_WITH_FREEZES_PCT: f64 = 88.0;
pub const VRAM_MIN_SPIKES: usize = 3;
pub const VRAM_PACING_CONSISTENCY_MIN_PCT: f64 = 45.0;

/// Rule 6: RAM_PRESSURE — available physical RAM thresholds (MB).
pub const RAM_PRESSURE_WARN_MB: u64 = 1150;
pub const RAM_PRESSURE_ALWAYS_MB: u64 = 800;
pub const RAM_PRESSURE_CRIT_MB: u64 = 700;
pub const RAM_PRESSURE_MIN_SPIKES: usize = 2;

/// Rule 7: BG_CPU_SPIKE — normalized multi-core CPU % for closable background apps.
pub const BG_CPU_PROFILE_MIN_PCT: f64 = 4.0;
pub const BG_CPU_SPIKE_MIN_PCT: f64 = 6.0;
pub const BG_CPU_SIGNAL_PEAK_PCT: f64 = 8.5;
pub const BG_CPU_SINGLE_PEAK_TRIGGER_PCT: f64 = 9.0;
pub const BG_CPU_WARN_PCT: f64 = 14.0;
pub const BG_CPU_MIN_SPIKES: usize = 2;
pub const BG_CPU_WARN_SPIKE_COUNT: usize = 4;

/// Rule 8: CPU_BOUND_UNCAPPED — uncapped high-FPS CPU-bound thermal/stutter detection.
pub const CPU_BOUND_MIN_BUCKETS: usize = 15;
pub const CPU_BOUND_MAX_GPU_UTIL_PCT: f64 = 55.0;
pub const CPU_BOUND_MIN_AVG_FPS: f64 = 110.0;
pub const CPU_BOUND_MIN_CPU_TEMP_C: f64 = 88.0;
pub const CPU_BOUND_MIN_SPIKES: usize = 5;

/// Rule 9: SEVERE_FREEZE_SPIKES — severe >100 ms freezes or isolated >350 ms stalls.
pub const SEVERE_FREEZE_MIN_COUNT: usize = 2;
pub const SEVERE_FREEZE_SINGLE_MS: f64 = 350.0;
pub const SEVERE_FREEZE_CRIT_COUNT: usize = 5;
pub const SEVERE_FREEZE_CRIT_MS: f64 = 600.0;

/// Rule 10: DISK_BOTTLENECK — PhysicalDisk avg transfer latency threshold (ms).
pub const DISK_LATENCY_THRESHOLD_MS: f64 = 30.0;

/// Rule 11: DPC_DRIVER_LATENCY — PDH kernel DPC / Interrupt time thresholds (%).
pub const DPC_TIME_THRESHOLD_PCT: f64 = 2.5;
pub const ISR_TIME_THRESHOLD_PCT: f64 = 3.0;

/// Rule 12: SHADER_PSO_COMPILE — isolated hitch + CPU & disk read burst thresholds.
pub const SHADER_SPIKE_MIN_MS: f64 = 45.0;
pub const SHADER_DISK_READ_MIN_MB_S: f64 = 40.0;
pub const SHADER_CPU_UTIL_MIN_PCT: f64 = 65.0;

/// Rule 15: DISPLAY_REFRESH_SUBOPTIMAL — minimum panel capability and gap (Hz).
pub const DISPLAY_HIGH_REFRESH_MIN_HZ: u32 = 100;
pub const DISPLAY_REFRESH_GAP_HZ: u32 = 5;

/// Rule 16: NETWORK_WIFI_JITTER — local gateway/router RTT & jitter thresholds (ms / %).
pub const NET_WIFI_GATEWAY_SPIKE_MS: f64 = 18.0;
pub const NET_WIFI_JITTER_WARN_MS: f64 = 8.0;

/// Rule 17: NETWORK_ISP_LAG — external ICMP target spike while local gateway remains clean.
pub const NET_ISP_GATEWAY_CLEAN_MAX_MS: f64 = 10.0;
pub const NET_ISP_EXTERNAL_DELTA_MS: f64 = 40.0;
pub const NET_ISP_EXTERNAL_ABS_MS: f64 = 110.0;
pub const NET_PACKET_LOSS_WARN_PCT: f64 = 2.0;
pub const NET_MIN_BAD_SAMPLES: usize = 2;

/// Symmetric window (`±1500 ms`) inspected around each user `Alt+F11` bookmark timestamp.
pub const BOOKMARK_ANALYSIS_WINDOW_MS: i64 = 1_500;

/// Serializable snapshot of all canonical thresholds (exported to `config/thresholds.json`
/// and diagnostic bundles so documentation, UI, and tests stay strictly synchronized).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ThresholdConfig {
    pub schema_version: u32,
    pub ring_buffer: RingBufferThresholds,
    pub spike_detection: SpikeDetectionThresholds,
    pub correlation: CorrelationThresholds,
    pub rules: RuleThresholds,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RingBufferThresholds {
    pub default_max_frame_samples: usize,
    pub min_frame_samples: usize,
    pub max_signal_samples_1hz: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpikeDetectionThresholds {
    pub moving_median_window_frames: usize,
    pub min_baseline_window_frames: usize,
    pub baseline_floor_ms: f64,
    pub spike_multiplier: f64,
    pub spike_additive_ms: f64,
    pub min_stutter_frame_time_ms: f64,
    pub major_spike_multiplier: f64,
    pub major_spike_additive_ms: f64,
    pub freeze_frame_time_ms: f64,
    pub spike_debounce_ms: i64,
    pub frame_gen_sub_ms_threshold_ms: f64,
    pub frame_gen_min_sub_samples: usize,
    pub frame_gen_min_sub_pct: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CorrelationThresholds {
    pub window_ms: i64,
    pub lift_smoothing_prior: f64,
    pub min_lift_threshold: f64,
    pub chronic_spike_share_min: f64,
    pub hybrid_min_spikes: usize,
    pub hybrid_freeze_min_spikes: usize,
    pub hybrid_freeze_min_lift: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RuleThresholds {
    pub overlay_conflict_min_count: usize,
    pub cpu_thermal_warn_c: f64,
    pub cpu_thermal_crit_c: f64,
    pub cpu_thermal_min_spikes: usize,
    pub cpu_thermal_chronic_ratio: f64,
    pub gpu_thermal_warn_c: f64,
    pub gpu_thermal_crit_c: f64,
    pub gpu_thermal_min_spikes: usize,
    pub vram_spill_fraction: f64,
    pub vram_spill_threshold_mb: f64,
    pub vram_warn_pct: f64,
    pub vram_always_pct: f64,
    pub vram_crit_pct: f64,
    pub vram_min_spikes: usize,
    pub vram_pacing_consistency_min_pct: f64,
    pub ram_pressure_warn_mb: u64,
    pub ram_pressure_always_mb: u64,
    pub ram_pressure_crit_mb: u64,
    pub ram_pressure_min_spikes: usize,
    pub bg_cpu_spike_min_pct: f64,
    pub bg_cpu_signal_peak_pct: f64,
    pub bg_cpu_single_peak_trigger_pct: f64,
    pub bg_cpu_warn_pct: f64,
    pub bg_cpu_min_spikes: usize,
    pub cpu_bound_min_buckets: usize,
    pub cpu_bound_max_gpu_util_pct: f64,
    pub cpu_bound_min_avg_fps: f64,
    pub cpu_bound_min_cpu_temp_c: f64,
    pub cpu_bound_min_spikes: usize,
    pub severe_freeze_min_count: usize,
    pub severe_freeze_single_ms: f64,
    pub severe_freeze_crit_count: usize,
    pub severe_freeze_crit_ms: f64,
    pub disk_latency_threshold_ms: f64,
    pub dpc_time_threshold_pct: f64,
    pub isr_time_threshold_pct: f64,
    pub shader_spike_min_ms: f64,
    pub shader_disk_read_min_mb_s: f64,
    pub shader_cpu_util_min_pct: f64,
    pub display_high_refresh_min_hz: u32,
    pub display_refresh_gap_hz: u32,
    pub net_wifi_gateway_spike_ms: f64,
    pub net_wifi_jitter_warn_ms: f64,
    pub net_isp_gateway_clean_max_ms: f64,
    pub net_isp_external_delta_ms: f64,
    pub net_isp_external_abs_ms: f64,
    pub net_packet_loss_warn_pct: f64,
    pub net_min_bad_samples: usize,
    pub bookmark_analysis_window_ms: i64,
}

/// Returns the canonical threshold configuration mirroring every `pub const` above.
pub fn canonical_config() -> ThresholdConfig {
    ThresholdConfig {
        schema_version: 3,
        ring_buffer: RingBufferThresholds {
            default_max_frame_samples: DEFAULT_MAX_FRAME_SAMPLES,
            min_frame_samples: MIN_RING_FRAME_SAMPLES,
            max_signal_samples_1hz: MAX_SIGNAL_SAMPLES,
        },
        spike_detection: SpikeDetectionThresholds {
            moving_median_window_frames: MOVING_MEDIAN_WINDOW_FRAMES,
            min_baseline_window_frames: MIN_BASELINE_WINDOW_FRAMES,
            baseline_floor_ms: BASELINE_FLOOR_MS,
            spike_multiplier: SPIKE_MULTIPLIER,
            spike_additive_ms: SPIKE_ADDITIVE_MS,
            min_stutter_frame_time_ms: MIN_STUTTER_FRAME_TIME_MS,
            major_spike_multiplier: MAJOR_SPIKE_MULTIPLIER,
            major_spike_additive_ms: MAJOR_SPIKE_ADDITIVE_MS,
            freeze_frame_time_ms: FREEZE_FRAME_TIME_MS,
            spike_debounce_ms: SPIKE_DEBOUNCE_MS,
            frame_gen_sub_ms_threshold_ms: FRAME_GEN_SUB_MS_THRESHOLD_MS,
            frame_gen_min_sub_samples: FRAME_GEN_MIN_SUB_SAMPLES,
            frame_gen_min_sub_pct: FRAME_GEN_MIN_SUB_PCT,
        },
        correlation: CorrelationThresholds {
            window_ms: CORRELATION_WINDOW_MS,
            lift_smoothing_prior: LIFT_SMOOTHING_PRIOR,
            min_lift_threshold: MIN_LIFT_THRESHOLD,
            chronic_spike_share_min: CHRONIC_SPIKE_SHARE_MIN,
            hybrid_min_spikes: HYBRID_MIN_SPIKES,
            hybrid_freeze_min_spikes: HYBRID_FREEZE_MIN_SPIKES,
            hybrid_freeze_min_lift: HYBRID_FREEZE_MIN_LIFT,
        },
        rules: RuleThresholds {
            overlay_conflict_min_count: OVERLAY_CONFLICT_MIN_COUNT,
            cpu_thermal_warn_c: CPU_THERMAL_WARN_C,
            cpu_thermal_crit_c: CPU_THERMAL_CRIT_C,
            cpu_thermal_min_spikes: CPU_THERMAL_MIN_SPIKES,
            cpu_thermal_chronic_ratio: CPU_THERMAL_CHRONIC_RATIO,
            gpu_thermal_warn_c: GPU_THERMAL_WARN_C,
            gpu_thermal_crit_c: GPU_THERMAL_CRIT_C,
            gpu_thermal_min_spikes: GPU_THERMAL_MIN_SPIKES,
            vram_spill_fraction: VRAM_SPILL_FRACTION,
            vram_spill_threshold_mb: VRAM_SPILL_THRESHOLD_MB,
            vram_warn_pct: VRAM_WARN_PCT,
            vram_always_pct: VRAM_ALWAYS_PCT,
            vram_crit_pct: VRAM_CRIT_PCT,
            vram_min_spikes: VRAM_MIN_SPIKES,
            vram_pacing_consistency_min_pct: VRAM_PACING_CONSISTENCY_MIN_PCT,
            ram_pressure_warn_mb: RAM_PRESSURE_WARN_MB,
            ram_pressure_always_mb: RAM_PRESSURE_ALWAYS_MB,
            ram_pressure_crit_mb: RAM_PRESSURE_CRIT_MB,
            ram_pressure_min_spikes: RAM_PRESSURE_MIN_SPIKES,
            bg_cpu_spike_min_pct: BG_CPU_SPIKE_MIN_PCT,
            bg_cpu_signal_peak_pct: BG_CPU_SIGNAL_PEAK_PCT,
            bg_cpu_single_peak_trigger_pct: BG_CPU_SINGLE_PEAK_TRIGGER_PCT,
            bg_cpu_warn_pct: BG_CPU_WARN_PCT,
            bg_cpu_min_spikes: BG_CPU_MIN_SPIKES,
            cpu_bound_min_buckets: CPU_BOUND_MIN_BUCKETS,
            cpu_bound_max_gpu_util_pct: CPU_BOUND_MAX_GPU_UTIL_PCT,
            cpu_bound_min_avg_fps: CPU_BOUND_MIN_AVG_FPS,
            cpu_bound_min_cpu_temp_c: CPU_BOUND_MIN_CPU_TEMP_C,
            cpu_bound_min_spikes: CPU_BOUND_MIN_SPIKES,
            severe_freeze_min_count: SEVERE_FREEZE_MIN_COUNT,
            severe_freeze_single_ms: SEVERE_FREEZE_SINGLE_MS,
            severe_freeze_crit_count: SEVERE_FREEZE_CRIT_COUNT,
            severe_freeze_crit_ms: SEVERE_FREEZE_CRIT_MS,
            disk_latency_threshold_ms: DISK_LATENCY_THRESHOLD_MS,
            dpc_time_threshold_pct: DPC_TIME_THRESHOLD_PCT,
            isr_time_threshold_pct: ISR_TIME_THRESHOLD_PCT,
            shader_spike_min_ms: SHADER_SPIKE_MIN_MS,
            shader_disk_read_min_mb_s: SHADER_DISK_READ_MIN_MB_S,
            shader_cpu_util_min_pct: SHADER_CPU_UTIL_MIN_PCT,
            display_high_refresh_min_hz: DISPLAY_HIGH_REFRESH_MIN_HZ,
            display_refresh_gap_hz: DISPLAY_REFRESH_GAP_HZ,
            net_wifi_gateway_spike_ms: NET_WIFI_GATEWAY_SPIKE_MS,
            net_wifi_jitter_warn_ms: NET_WIFI_JITTER_WARN_MS,
            net_isp_gateway_clean_max_ms: NET_ISP_GATEWAY_CLEAN_MAX_MS,
            net_isp_external_delta_ms: NET_ISP_EXTERNAL_DELTA_MS,
            net_isp_external_abs_ms: NET_ISP_EXTERNAL_ABS_MS,
            net_packet_loss_warn_pct: NET_PACKET_LOSS_WARN_PCT,
            net_min_bad_samples: NET_MIN_BAD_SAMPLES,
            bookmark_analysis_window_ms: BOOKMARK_ANALYSIS_WINDOW_MS,
        },
    }
}

/// Renders `docs/DIAGNOSTIC_RULES.md` deterministically from the canonical Rust constants.
/// Tested in CI (`docs_match_canonical_thresholds`) so docs can never drift from code.
pub fn render_diagnostic_rules_markdown() -> String {
    let pct = (CHRONIC_SPIKE_SHARE_MIN * 100.0).round() as u32;
    let cpu_chronic_pct = (CPU_THERMAL_CHRONIC_RATIO * 100.0).round() as u32;
    format!(
        r#"<!-- AUTO-GENERATED FROM crates/framemd-core/src/thresholds.rs — DO NOT EDIT MANUALLY.
     Run `framemd-service.exe sync-docs` to regenerate after updating canonical thresholds. -->

# Diagnostic Rules Catalog (17 Deterministic Rules)

> **Epistemic Scope (Correlation != Causation):** Every finding produced by FrameMD reports **observed temporal co-occurrence (correlation)** or deterministic Windows kernel/hardware configuration states — **never unproven causal proof**. Thresholds below are engineering heuristics defined in a single source of truth ([`thresholds.rs`](../crates/framemd-core/src/thresholds.rs) & [`config/thresholds.json`](../config/thresholds.json)) and validated against controlled experiments in [`docs/VALIDATION.md`](VALIDATION.md).

---

## 1. Spike Detection & Signal Correlation Math

### Moving-Median Baseline & Frame-Generation Coalescing
- **Frame-Gen Coalescing (`< {FRAME_GEN_SUB_MS_THRESHOLD_MS:.1} ms`):** DLSS 3 / FSR 3 Frame Generation produces sub-millisecond paired present intervals (`~0.2–0.8 ms`) that would collapse a naive rolling median below 1 ms. Intervals `< {FRAME_GEN_SUB_MS_THRESHOLD_MS:.1} ms` are merged onto the following presented frame; Frame Generation is flagged when at least `{FRAME_GEN_MIN_SUB_SAMPLES}` samples and `>= {FRAME_GEN_MIN_SUB_PCT}%` of intervals fall below `{FRAME_GEN_SUB_MS_THRESHOLD_MS:.1} ms`.
- **Window Length (`{MOVING_MEDIAN_WINDOW_FRAMES}` frames):** Corresponds to 2.0 s @ 60 FPS, 1.0 s @ 120 FPS, or 0.5 s @ 240 FPS. Using the **median** rather than mean gives a 50% breakdown point so clusters of stalls cannot inflate the baseline and mask subsequent hitches.
- **Baseline Floor (`{BASELINE_FLOOR_MS:.1} ms` = 400 FPS):** Prevents ultra-high-FPS menus from collapsing relative thresholds into imperceptible sub-5 ms micro-jitter.
- **Spike Threshold:** A frame is flagged as a stutter only when `window.len() >= {MIN_BASELINE_WINDOW_FRAMES}` and:
  $$\text{{frame\_time\_ms}} > \max({SPIKE_MULTIPLIER:.1} \cdot M,\; M + {SPIKE_ADDITIVE_MS:.1},\; {MIN_STUTTER_FRAME_TIME_MS:.1})$$
  requiring at least `{MIN_STUTTER_FRAME_TIME_MS:.1} ms` (momentary drop below ~47.6 FPS) to reject benign high-refresh pacing jitter.
- **Severity & Debounce:** `freeze` if `> {FREEZE_FRAME_TIME_MS:.1} ms` (standard perceptual motion-halt boundary); `major` if `> max({MAJOR_SPIKE_MULTIPLIER:.1} * M, M + {MAJOR_SPIKE_ADDITIVE_MS:.1})`; otherwise `minor`. Consecutive events within `{SPIKE_DEBOUNCE_MS} ms` are merged so one stall's recovery frames are not double-counted.
- **Correlation Window (`±{CORRELATION_WINDOW_MS} ms`):** Matches 1 Hz telemetry cadence (`PDH` / `NVML` / `NtQuerySystemInformation`) plus OS scheduler jitter, guaranteeing nearest-neighbor coverage around each spike timestamp.

### Hybrid Lift & Chronic Detection (Resolving the Lift Paradox)

$$\text{{Lift}} = \frac{{P(\text{{signal}} \mid \text{{spike}})}}{{P(\text{{signal}} \mid \text{{session}}) + {LIFT_SMOOTHING_PRIOR:.2}}}$$

- **Why `{LIFT_SMOOTHING_PRIOR:.2}` (Laplace / Additive Smoothing Prior):** Unsmoothed Lift diverges toward $+\infty$ when a signal is rare (`P(signal | session) -> 0`). Adding `{LIFT_SMOOTHING_PRIOR:.2}` bounds maximum Lift to `20.0`, prevents single-blip ratio explosion, and stabilizes estimates on short captures while preserving ordering when `P(base) >= 0.05`.
- **Why `{MIN_LIFT_THRESHOLD:.2}`:** Requires the telemetry signal to appear at least **35% more frequently inside spike windows** than across the session baseline (adjusted for the smoothing prior).
- **Why Chronic Fallback (`>= {pct}%` of spikes):** If a fault persists across 100% of a session (`P(base) = 1.0`, e.g., constant thermal throttling), even `P(signal | spike) = 1.0` yields `Lift = 1.0 / 1.05 = 0.95 < {MIN_LIFT_THRESHOLD:.2}` (the *Lift Paradox*). Hybrid rules (`DISK_BOTTLENECK`, `DPC_DRIVER_LATENCY`, `SHADER_PSO_COMPILE`) therefore fire when `count >= {HYBRID_MIN_SPIKES}` (or `>= {HYBRID_FREEZE_MIN_SPIKES}` with a freeze and `Lift >= {HYBRID_FREEZE_MIN_LIFT:.1}`) AND either `Lift >= {MIN_LIFT_THRESHOLD:.2}` OR `P(signal | spike) >= {CHRONIC_SPIKE_SHARE_MIN:.2}`.

### Ring Buffer Capacities
- **Raw frames (`SessionRingBuffer`):** `{DEFAULT_MAX_FRAME_SAMPLES}` samples (~1 hour @ 100 FPS).
- **Telemetry signals (1 Hz):** `{MAX_SIGNAL_SAMPLES}` windows (4 hours @ 1 Hz).

---

## 2. Canonical 17-Rule Reference Table

| # | Rule ID | Category | Exact Trigger Condition (from `thresholds.rs`) |
|---|---|---|---|
| 1 | `WRONG_GPU_IGPU` | `hardware` | Active adapter is iGPU while a discrete GPU is present (`active_gpu_is_igpu && has_discrete_gpu`). |
| 2 | `POWER_LIMIT_BATTERY` | `config` | `GetSystemPowerStatus` reports `power_source == "battery"`. |
| 3 | `OVERLAY_CONFLICT` | `config` | `>= {OVERLAY_CONFLICT_MIN_COUNT}` distinct active overlay tools detected simultaneously. |
| 4 | `CPU_THERMAL_THROTTLE` | `hardware` | Peak CPU temp `>= {CPU_THERMAL_WARN_C:.1}°C` AND (`>= {CPU_THERMAL_MIN_SPIKES}` hot spikes OR `>= {cpu_chronic_pct}%` hot signals OR `>= 1` spike at `>= {CPU_THERMAL_CRIT_C:.1}°C`). Critical at `>= {CPU_THERMAL_CRIT_C:.1}°C` or `>= {CPU_THERMAL_CRIT_SPIKE_COUNT}` spikes. |
| 5 | `THERMAL_POWER_THROTTLE` | `hardware` | Dedicated GPU peak temp `>= {GPU_THERMAL_WARN_C:.1}°C` OR `>= {GPU_THERMAL_MIN_SPIKES}` spikes with NVML HW thermal/power-brake throttle (`SW_POWER_CAP` excluded). Critical at `>= {GPU_THERMAL_CRIT_C:.1}°C`. |
| 6 | `VRAM_OVERCOMMIT` | `hardware` | `>= {VRAM_MIN_SPIKES}` spikes with VRAM `>= {VRAM_WARN_PCT:.1}%` / spill `> {VRAM_SPILL_THRESHOLD_MB:.0} MB`, OR peak VRAM `>= {VRAM_ALWAYS_PCT:.1}%`, OR (`>= {VRAM_WARN_PCT:.1}%` with `>= 2` freezes or pacing consistency `< {VRAM_PACING_CONSISTENCY_MIN_PCT:.0}%`). Critical at `>= {VRAM_CRIT_PCT:.1}%` or (`>= {VRAM_CRIT_WITH_FREEZES_PCT:.1}%` & `>= 5` freezes). |
| 7 | `RAM_PRESSURE` | `hardware` | Min available RAM `< {RAM_PRESSURE_WARN_MB} MB` AND (`>= {RAM_PRESSURE_MIN_SPIKES}` correlated spikes OR `< {RAM_PRESSURE_ALWAYS_MB} MB` anywhere). Critical at `< {RAM_PRESSURE_CRIT_MB} MB`. |
| 8 | `BG_CPU_SPIKE` | `background` | Closable non-system, non-anti-cheat process at `>= {BG_CPU_SPIKE_MIN_PCT:.1}%` normalized CPU during `>= {BG_CPU_MIN_SPIKES}` spikes OR peak `>= {BG_CPU_SINGLE_PEAK_TRIGGER_PCT:.1}%` (signal peak `>= {BG_CPU_SIGNAL_PEAK_PCT:.1}%`). Warning at `>= {BG_CPU_WARN_PCT:.1}%` or `>= {BG_CPU_WARN_SPIKE_COUNT}` hits. |
| 9 | `CPU_BOUND_UNCAPPED` | `config` | `>= {CPU_BOUND_MIN_BUCKETS}` buckets, `0 < gpu_util_avg < {CPU_BOUND_MAX_GPU_UTIL_PCT:.0}%`, `avg_fps >= {CPU_BOUND_MIN_AVG_FPS:.0}`, AND (`cpu_temp_peak >= {CPU_BOUND_MIN_CPU_TEMP_C:.1}°C` OR `spikes >= {CPU_BOUND_MIN_SPIKES}`). |
| 10 | `SEVERE_FREEZE_SPIKES` | `game` | `>= {SEVERE_FREEZE_MIN_COUNT}` freeze spikes (`> {FREEZE_FRAME_TIME_MS:.0} ms`) OR single stall `>= {SEVERE_FREEZE_SINGLE_MS:.0} ms`. Critical at `>= {SEVERE_FREEZE_CRIT_COUNT}` freezes or `>= {SEVERE_FREEZE_CRIT_MS:.0} ms`. |
| 11 | `DISK_BOTTLENECK` | `hardware` | Hybrid Lift/chronic correlation with PhysicalDisk `Avg. Disk sec/Transfer >= {DISK_LATENCY_THRESHOLD_MS:.1} ms`. |
| 12 | `DPC_DRIVER_LATENCY` | `driver` | Hybrid Lift/chronic correlation with PDH `% DPC Time >= {DPC_TIME_THRESHOLD_PCT:.1}%` or `% Interrupt Time >= {ISR_TIME_THRESHOLD_PCT:.1}%`. |
| 13 | `SHADER_PSO_COMPILE` | `game` | Hybrid Lift/chronic correlation with isolated `>= {SHADER_SPIKE_MIN_MS:.1} ms` hitches paired with disk read `>= {SHADER_DISK_READ_MIN_MB_S:.0} MB/s` & CPU `>= {SHADER_CPU_UTIL_MIN_PCT:.0}%` (while not GPU-throttled or VRAM-spilling). |
| 14 | `SYSTEM_CONFIG_AUDIT` | `config` | `D3DKMTQueryAdapterInfo(WDDM_2_7_CAPS)` reports `hags_enabled == Some(false)` OR registry reports `game_mode == Some(false)` (`None`/unknown is never falsely flagged). |
| 15 | `DISPLAY_REFRESH_SUBOPTIMAL` | `config` | Panel max refresh `>= {DISPLAY_HIGH_REFRESH_MIN_HZ} Hz` and active refresh is `> {DISPLAY_REFRESH_GAP_HZ} Hz` below panel maximum at current resolution. |
| 16 | `NETWORK_WIFI_JITTER` | `network` | Passive local-gateway ICMP RTT spikes `>= {NET_WIFI_GATEWAY_SPIKE_MS:.1} ms` (`>= {NET_MIN_BAD_SAMPLES}` windows) OR gateway jitter `>= {NET_WIFI_JITTER_WARN_MS:.1} ms` OR local packet loss `>= {NET_PACKET_LOSS_WARN_PCT:.1}%`. Isolates home Wi-Fi/router lag from PC FPS issues. |
| 17 | `NETWORK_ISP_LAG` | `network` | Local gateway remains clean (`< {NET_ISP_GATEWAY_CLEAN_MAX_MS:.1} ms`) while external ICMP target (`1.1.1.1` or user-configured host) spikes `>= +{NET_ISP_EXTERNAL_DELTA_MS:.0} ms` above median / `>= {NET_ISP_EXTERNAL_ABS_MS:.0} ms` (`>= {NET_MIN_BAD_SAMPLES}` windows) OR external packet loss `>= {NET_PACKET_LOSS_WARN_PCT:.1}%`. |
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
    }

    #[test]
    fn docs_and_config_json_stay_in_sync_with_canonical_thresholds() {
        let root = workspace_root();
        let expected_md = render_diagnostic_rules_markdown().replace("\r\n", "\n");
        let actual_md = std::fs::read_to_string(root.join("docs").join("DIAGNOSTIC_RULES.md"))
            .expect("docs/DIAGNOSTIC_RULES.md must exist")
            .replace("\r\n", "\n");
        assert_eq!(
            actual_md, expected_md,
            "docs/DIAGNOSTIC_RULES.md drifted from thresholds.rs — run `framemd-service.exe sync-docs`"
        );

        let expected_json =
            (serde_json::to_string_pretty(&canonical_config()).expect("serialize config") + "\n")
                .replace("\r\n", "\n");
        let actual_json = std::fs::read_to_string(root.join("config").join("thresholds.json"))
            .expect("config/thresholds.json must exist")
            .replace("\r\n", "\n");
        assert_eq!(
            actual_json, expected_json,
            "config/thresholds.json drifted from thresholds.rs — run `framemd-service.exe sync-docs`"
        );

        let arch_md = std::fs::read_to_string(root.join("docs").join("ARCHITECTURE.md"))
            .expect("docs/ARCHITECTURE.md must exist");
        assert!(
            arch_md.contains("360,000") && arch_md.contains("14,400"),
            "docs/ARCHITECTURE.md must document exact SessionRingBuffer capacities (360,000 frames / 14,400 signals)"
        );
        assert!(
            !arch_md.contains("60-second"),
            "docs/ARCHITECTURE.md must not contain stale 60-second ring buffer claim"
        );
    }
}
