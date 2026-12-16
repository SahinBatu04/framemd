use super::{is_unclosable_system_or_ac_proc, RawFrameSample, TelemetrySignalWindow};
use crate::models::SpikeEvent;
use crate::thresholds::{
    BASELINE_FLOOR_MS, BG_CPU_SPIKE_MIN_PCT, CORRELATION_WINDOW_MS, CPU_THERMAL_WARN_C,
    DISK_LATENCY_THRESHOLD_MS, DPC_TIME_THRESHOLD_PCT, FRAME_GEN_MIN_SUB_PCT,
    FRAME_GEN_MIN_SUB_SAMPLES, FRAME_GEN_SUB_MS_THRESHOLD_MS, FREEZE_FRAME_TIME_MS,
    ISR_TIME_THRESHOLD_PCT, MAJOR_SPIKE_ADDITIVE_MS, MAJOR_SPIKE_MULTIPLIER,
    MIN_BASELINE_WINDOW_FRAMES, MIN_STUTTER_FRAME_TIME_MS, MOVING_MEDIAN_WINDOW_FRAMES,
    RAM_PRESSURE_WARN_MB, SHADER_SPIKE_MIN_MS, SPIKE_ADDITIVE_MS, SPIKE_DEBOUNCE_MS,
    SPIKE_MULTIPLIER, VRAM_SPILL_THRESHOLD_MB, VRAM_WARN_PCT,
};
use serde_json::json;
use std::collections::VecDeque;

/// Calculates median of a slice without mutating the caller's window.
pub fn median_f64(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) * 0.5
    }
}

/// Calculates percentile `p` in `[0.0, 1.0]` from frame times (e.g. `0.99` for 1% low FPS).
pub fn percentile_f64(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let idx = ((sorted.len() - 1) as f64 * p.clamp(0.0, 1.0)).round() as usize;
    sorted[idx]
}

/// Coalesces paired DLSS/FSR Frame-Generation `< 1.2 ms` sub-present intervals onto the following
/// presented frame so the 120-frame moving median baseline cannot collapse to `~0.37 ms`.
pub fn coalesce_frame_gen_samples(samples: &[RawFrameSample]) -> (Vec<RawFrameSample>, bool) {
    if samples.is_empty() {
        return (Vec::new(), false);
    }
    let sub_ms_count = samples
        .iter()
        .filter(|s| s.frame_time_ms < FRAME_GEN_SUB_MS_THRESHOLD_MS)
        .count();
    let frame_gen_detected = sub_ms_count >= FRAME_GEN_MIN_SUB_SAMPLES
        && (sub_ms_count * 100 / samples.len().max(1)) >= FRAME_GEN_MIN_SUB_PCT;

    let mut out = Vec::with_capacity(samples.len());
    let mut carry_ft = 0.0_f64;
    let mut carry_gb = 0.0_f64;

    for s in samples {
        if s.frame_time_ms < FRAME_GEN_SUB_MS_THRESHOLD_MS {
            carry_ft += s.frame_time_ms;
            if let Some(gb) = s.gpu_busy_ms {
                carry_gb += gb;
            }
            continue;
        }
        let merged_ft = s.frame_time_ms + carry_ft;
        let merged_gb = match (s.gpu_busy_ms, carry_gb > 0.0) {
            (Some(gb), true) => Some(gb + carry_gb),
            (Some(gb), false) => Some(gb),
            (None, true) => Some(carry_gb),
            (None, false) => None,
        };
        out.push(RawFrameSample {
            t_offset_ms: s.t_offset_ms,
            frame_time_ms: merged_ft,
            gpu_busy_ms: merged_gb,
        });
        carry_ft = 0.0;
        carry_gb = 0.0;
    }

    (out, frame_gen_detected)
}

/// Detects frame-time spikes using a coalesced 120-frame moving median baseline (`M >= 2.5 ms`).
/// Requires both `ft > max(2.5 * M, M + 15.0)` ms and `ft >= 21.0` ms so high-FPS micro-jitter
/// or DLSS Frame Generation sub-millisecond pairs do not flood real freeze diagnostics.
pub fn detect_spikes(
    session_id: &str,
    samples: &[RawFrameSample],
    signals: &[TelemetrySignalWindow],
) -> Vec<SpikeEvent> {
    let (cleaned, _) = coalesce_frame_gen_samples(samples);
    let mut window: VecDeque<f64> = VecDeque::with_capacity(MOVING_MEDIAN_WINDOW_FRAMES);
    let mut spikes = Vec::new();
    let mut last_spike_ms: Option<i64> = None;

    for sample in &cleaned {
        let raw_baseline = if window.len() >= MIN_BASELINE_WINDOW_FRAMES {
            let slice: Vec<f64> = window.iter().copied().collect();
            median_f64(&slice)
        } else {
            sample.frame_time_ms.min(16.67)
        };
        let baseline = raw_baseline.max(BASELINE_FLOOR_MS);

        let threshold = (SPIKE_MULTIPLIER * baseline)
            .max(baseline + SPIKE_ADDITIVE_MS)
            .max(MIN_STUTTER_FRAME_TIME_MS);
        if window.len() >= MIN_BASELINE_WINDOW_FRAMES && sample.frame_time_ms > threshold {
            let should_emit = last_spike_ms
                .map(|prev| sample.t_offset_ms - prev >= SPIKE_DEBOUNCE_MS)
                .unwrap_or(true);

            if should_emit {
                let severity = if sample.frame_time_ms > FREEZE_FRAME_TIME_MS {
                    "freeze"
                } else if sample.frame_time_ms
                    > (MAJOR_SPIKE_MULTIPLIER * baseline).max(baseline + MAJOR_SPIKE_ADDITIVE_MS)
                {
                    "major"
                } else {
                    "minor"
                };

                let (cause_tags, evidence) =
                    correlate_window(sample.t_offset_ms, sample.frame_time_ms, signals);
                spikes.push(SpikeEvent {
                    id: 0,
                    session_id: session_id.to_string(),
                    t_offset_ms: sample.t_offset_ms,
                    frame_time_ms: (sample.frame_time_ms * 100.0).round() / 100.0,
                    baseline_ms: (baseline * 100.0).round() / 100.0,
                    severity: severity.to_string(),
                    cause_tags,
                    evidence,
                });
                last_spike_ms = Some(sample.t_offset_ms);
            }
        }

        if window.len() == MOVING_MEDIAN_WINDOW_FRAMES {
            window.pop_front();
        }
        window.push_back(sample.frame_time_ms);
    }

    spikes
}

fn correlate_window(
    t_ms: i64,
    frame_time_ms: f64,
    signals: &[TelemetrySignalWindow],
) -> (Vec<String>, serde_json::Value) {
    let mut tags = Vec::new();
    let nearby: Vec<&TelemetrySignalWindow> = signals
        .iter()
        .filter(|s| (s.t_offset_ms - t_ms).abs() <= CORRELATION_WINDOW_MS)
        .collect();

    let mut max_vram_spill = 0.0_f64;
    let mut max_vram_pct = 0.0_f64;
    let mut gpu_throttled = false;
    let mut cpu_hot = false;
    let mut max_dpc = 0.0_f64;
    let mut max_isr = 0.0_f64;
    let mut max_disk_ms = 0.0_f64;
    let mut shader_hint = false;
    let mut max_cpu_temp: Option<f64> = None;
    let mut min_ram_mb = u64::MAX;
    let mut top_bg: Option<(String, f64)> = None;

    for sig in &nearby {
        if sig.vram_spill_mb > max_vram_spill {
            max_vram_spill = sig.vram_spill_mb;
        }
        if sig.vram_pct > max_vram_pct {
            max_vram_pct = sig.vram_pct;
        }
        if sig.thermal_or_power_throttle {
            gpu_throttled = true;
        }
        if sig
            .cpu_temp_c
            .map(|c| c >= CPU_THERMAL_WARN_C)
            .unwrap_or(false)
        {
            cpu_hot = true;
        }
        if sig.dpc_pct > max_dpc {
            max_dpc = sig.dpc_pct;
        }
        if sig.interrupt_pct > max_isr {
            max_isr = sig.interrupt_pct;
        }
        if sig.disk_latency_ms > max_disk_ms {
            max_disk_ms = sig.disk_latency_ms;
        }
        if sig.shader_burst_hint {
            shader_hint = true;
        }
        if let Some(c) = sig.cpu_temp_c {
            max_cpu_temp = Some(max_cpu_temp.map(|prev| prev.max(c)).unwrap_or(c));
        }
        if sig.ram_available_mb < min_ram_mb {
            min_ram_mb = sig.ram_available_mb;
        }
        if let Some((ref name, pct)) = sig.bg_cpu_proc {
            let lower = name.to_lowercase();
            if !is_unclosable_system_or_ac_proc(&lower) {
                let replace = top_bg.as_ref().map(|(_, p)| pct > *p).unwrap_or(true);
                if replace {
                    top_bg = Some((name.clone(), pct));
                }
            }
        }
    }

    if max_vram_spill > VRAM_SPILL_THRESHOLD_MB || max_vram_pct >= VRAM_WARN_PCT {
        tags.push("vram_spill".to_string());
    }
    if cpu_hot {
        tags.push("cpu_thermal".to_string());
    }
    if gpu_throttled {
        tags.push("gpu_thermal".to_string());
    }
    if cpu_hot || gpu_throttled {
        tags.push("throttle".to_string());
    }
    if max_dpc >= DPC_TIME_THRESHOLD_PCT || max_isr >= ISR_TIME_THRESHOLD_PCT {
        tags.push("dpc_latency".to_string());
    }
    if max_disk_ms >= DISK_LATENCY_THRESHOLD_MS {
        tags.push("disk_bottleneck".to_string());
    }
    if min_ram_mb < RAM_PRESSURE_WARN_MB {
        tags.push("ram_pressure".to_string());
    }
    if let Some((ref name, pct)) = top_bg {
        if pct >= BG_CPU_SPIKE_MIN_PCT {
            tags.push(format!("bg_cpu:{name}"));
        }
    }
    if shader_hint
        && frame_time_ms >= SHADER_SPIKE_MIN_MS
        && !gpu_throttled
        && max_vram_spill <= VRAM_SPILL_THRESHOLD_MB
    {
        tags.push("shader_pso".to_string());
    }

    let evidence = json!({
        "vram_spill_mb": (max_vram_spill * 10.0).round() / 10.0,
        "vram_pct": (max_vram_pct * 10.0).round() / 10.0,
        "throttled": cpu_hot || gpu_throttled,
        "cpu_hot": cpu_hot,
        "gpu_throttled": gpu_throttled,
        "cpu_temp_c": max_cpu_temp,
        "dpc_pct": (max_dpc * 100.0).round() / 100.0,
        "isr_pct": (max_isr * 100.0).round() / 100.0,
        "disk_latency_ms": (max_disk_ms * 10.0).round() / 10.0,
        "min_ram_mb": if min_ram_mb == u64::MAX { None } else { Some(min_ram_mb) },
        "bg_cpu": top_bg.map(|(n, p)| json!({ "process": n, "pct": (p * 10.0).round() / 10.0 }))
    });

    (tags, evidence)
}
