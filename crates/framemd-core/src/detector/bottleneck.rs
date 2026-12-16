use super::{is_unclosable_system_or_ac_proc, TelemetrySignalWindow};
use crate::models::{BottleneckProfile, FrameBucket, SpikeEvent};
use crate::thresholds::{BG_CPU_PROFILE_MIN_PCT, FRAME_GEN_SUB_MS_THRESHOLD_MS};
use std::collections::HashMap;

/// Computes an overall GPU-vs-CPU bottleneck & hardware envelope summary for UI display and rule calibration.
pub fn build_bottleneck_profile(
    avg_fps: Option<f64>,
    p99_fps: Option<f64>,
    buckets: &[FrameBucket],
    spikes: &[SpikeEvent],
    signals: &[TelemetrySignalWindow],
    vram_total_mb: f64,
    frame_gen_hint: bool,
) -> BottleneckProfile {
    let cpu_utils: Vec<f64> = buckets.iter().filter_map(|b| b.cpu_util_pct).collect();
    let gpu_utils: Vec<f64> = buckets.iter().filter_map(|b| b.gpu_util_pct).collect();
    let gpu_busy_vals: Vec<f64> = buckets.iter().filter_map(|b| b.gpu_busy_ms).collect();
    let vram_vals: Vec<f64> = buckets.iter().filter_map(|b| b.vram_ded_mb).collect();
    let gpu_temps: Vec<f64> = buckets.iter().filter_map(|b| b.gpu_temp_c).collect();

    let cpu_util_avg = mean_round1(&cpu_utils);
    let cpu_util_peak = cpu_utils.iter().copied().fold(0.0_f64, f64::max);
    let gpu_util_avg = mean_round1(&gpu_utils);
    let gpu_util_peak = gpu_utils.iter().copied().fold(0.0_f64, f64::max);
    let gpu_busy_ms_avg = if gpu_busy_vals.is_empty() {
        None
    } else {
        Some(mean_round2(&gpu_busy_vals))
    };

    let gpu_temp_peak_c = if gpu_temps.is_empty() {
        None
    } else {
        Some(gpu_temps.iter().copied().fold(0.0_f64, f64::max))
    };

    let mut cpu_temp_peak_c: Option<f64> = None;
    for sig in signals {
        if let Some(c) = sig.cpu_temp_c {
            cpu_temp_peak_c = Some(cpu_temp_peak_c.map(|p| p.max(c)).unwrap_or(c));
        }
    }
    for sp in spikes {
        if let Some(c) = sp.evidence.get("cpu_temp_c").and_then(|v| v.as_f64()) {
            cpu_temp_peak_c = Some(cpu_temp_peak_c.map(|p| p.max(c)).unwrap_or(c));
        }
    }

    let vram_total = vram_total_mb.max(1024.0);
    let vram_peak_mb = if vram_vals.is_empty() {
        None
    } else {
        Some((vram_vals.iter().copied().fold(0.0_f64, f64::max) * 10.0).round() / 10.0)
    };
    let vram_peak_pct = vram_peak_mb.map(|u| (u / vram_total * 1000.0).round() / 10.0);

    let mut min_free_ram_mb: Option<u64> = None;
    for sig in signals {
        if sig.ram_available_mb > 0 {
            min_free_ram_mb = Some(
                min_free_ram_mb
                    .map(|p| p.min(sig.ram_available_mb))
                    .unwrap_or(sig.ram_available_mb),
            );
        }
    }
    for sp in spikes {
        if let Some(r) = sp.evidence.get("min_ram_mb").and_then(|v| v.as_u64()) {
            min_free_ram_mb = Some(min_free_ram_mb.map(|p| p.min(r)).unwrap_or(r));
        }
    }

    let mut bg_peaks: HashMap<String, f64> = HashMap::new();
    for sig in signals {
        if let Some((ref name, pct)) = sig.bg_cpu_proc {
            if pct >= BG_CPU_PROFILE_MIN_PCT
                && !is_unclosable_system_or_ac_proc(&name.to_lowercase())
            {
                let entry = bg_peaks.entry(name.clone()).or_insert(0.0);
                if pct > *entry {
                    *entry = pct;
                }
            }
        }
    }
    for sp in spikes {
        if let Some(bg) = sp.evidence.get("bg_cpu") {
            if let (Some(name), Some(pct)) = (
                bg.get("process").and_then(|v| v.as_str()),
                bg.get("pct").and_then(|v| v.as_f64()),
            ) {
                if pct >= BG_CPU_PROFILE_MIN_PCT
                    && !is_unclosable_system_or_ac_proc(&name.to_lowercase())
                {
                    let entry = bg_peaks.entry(name.to_string()).or_insert(0.0);
                    if pct > *entry {
                        *entry = pct;
                    }
                }
            }
        }
    }
    let mut top_background_apps: Vec<(String, f64)> = bg_peaks
        .into_iter()
        .map(|(n, p)| (n, (p * 10.0).round() / 10.0))
        .collect();
    top_background_apps.sort_by(|a, b| b.1.total_cmp(&a.1));
    top_background_apps.truncate(4);

    let freeze_count = spikes.iter().filter(|s| s.severity == "freeze").count();
    let max_freeze_ms = spikes
        .iter()
        .map(|s| s.frame_time_ms)
        .fold(0.0_f64, f64::max);

    let pacing_consistency_pct = match (avg_fps, p99_fps) {
        (Some(avg), Some(low1)) if avg > 1.0 => ((low1 / avg) * 100.0).clamp(0.0, 100.0),
        _ => 100.0,
    };
    let pacing_consistency_pct = (pacing_consistency_pct * 10.0).round() / 10.0;

    let frame_gen_detected = frame_gen_hint
        || buckets
            .iter()
            .any(|b| b.ft_median_ms < FRAME_GEN_SUB_MS_THRESHOLD_MS);

    let bound_type = if freeze_count >= 5 || pacing_consistency_pct < 32.0 {
        "stutter_bound"
    } else if gpu_util_avg >= 82.0 {
        "gpu_bound"
    } else if !gpu_utils.is_empty() && gpu_util_avg < 60.0 {
        "cpu_bound"
    } else {
        "balanced_capped"
    };

    BottleneckProfile {
        bound_type: bound_type.to_string(),
        cpu_util_avg,
        cpu_util_peak,
        cpu_temp_peak_c: cpu_temp_peak_c.map(|v| (v * 10.0).round() / 10.0),
        gpu_util_avg,
        gpu_util_peak,
        gpu_temp_peak_c: gpu_temp_peak_c.map(|v| (v * 10.0).round() / 10.0),
        gpu_busy_ms_avg,
        vram_peak_mb,
        vram_total_mb: (vram_total * 10.0).round() / 10.0,
        vram_peak_pct,
        min_free_ram_mb,
        pacing_consistency_pct,
        frame_gen_detected,
        freeze_count,
        max_freeze_ms: (max_freeze_ms * 10.0).round() / 10.0,
        top_background_apps,
    }
}

fn mean_round1(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let avg = vals.iter().sum::<f64>() / vals.len() as f64;
    (avg * 10.0).round() / 10.0
}

fn mean_round2(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let avg = vals.iter().sum::<f64>() / vals.len() as f64;
    (avg * 100.0).round() / 100.0
}
