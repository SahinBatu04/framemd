use super::{build_bottleneck_profile, is_unclosable_system_or_ac_proc, TelemetrySignalWindow};
use crate::models::{ConfigSnapshot, Finding, FrameBucket, SpikeEvent};
use crate::thresholds::{
    BG_CPU_MIN_SPIKES, BG_CPU_SIGNAL_PEAK_PCT, BG_CPU_SINGLE_PEAK_TRIGGER_PCT,
    BG_CPU_SPIKE_MIN_PCT, BG_CPU_WARN_PCT, BG_CPU_WARN_SPIKE_COUNT, CHRONIC_SPIKE_SHARE_MIN,
    CPU_BOUND_MAX_GPU_UTIL_PCT, CPU_BOUND_MIN_AVG_FPS, CPU_BOUND_MIN_BUCKETS,
    CPU_BOUND_MIN_CPU_TEMP_C, CPU_BOUND_MIN_SPIKES, CPU_THERMAL_CHRONIC_RATIO, CPU_THERMAL_CRIT_C,
    CPU_THERMAL_CRIT_SPIKE_COUNT, CPU_THERMAL_MIN_SPIKES, CPU_THERMAL_WARN_C,
    DISK_LATENCY_THRESHOLD_MS, DISPLAY_HIGH_REFRESH_MIN_HZ, DISPLAY_REFRESH_GAP_HZ,
    DPC_TIME_THRESHOLD_PCT, GPU_THERMAL_CRIT_C, GPU_THERMAL_MIN_SPIKES, GPU_THERMAL_WARN_C,
    HYBRID_FREEZE_MIN_LIFT, HYBRID_FREEZE_MIN_SPIKES, HYBRID_HIGH_CONF_LIFT,
    HYBRID_HIGH_CONF_PBASE, HYBRID_MED_CONF_LIFT, HYBRID_MIN_SPIKES, ISR_TIME_THRESHOLD_PCT,
    LIFT_SMOOTHING_PRIOR, MIN_LIFT_THRESHOLD, OVERLAY_CONFLICT_MIN_COUNT, RAM_PRESSURE_ALWAYS_MB,
    RAM_PRESSURE_CRIT_MB, RAM_PRESSURE_MIN_SPIKES, RAM_PRESSURE_WARN_MB, SEVERE_FREEZE_CRIT_COUNT,
    SEVERE_FREEZE_CRIT_MS, SEVERE_FREEZE_MIN_COUNT, SEVERE_FREEZE_SINGLE_MS, VRAM_ALWAYS_PCT,
    VRAM_CRIT_PCT, VRAM_CRIT_WITH_FREEZES_PCT, VRAM_MIN_SPIKES, VRAM_PACING_CONSISTENCY_MIN_PCT,
    VRAM_WARN_PCT,
};
use serde_json::json;
use std::collections::HashMap;

/// Backward-compatible entry point delegating to `analyze_session_deep` without bucket summaries.
#[allow(clippy::too_many_arguments)]
pub fn analyze_session(
    session_id: &str,
    active_gpu_is_igpu: bool,
    active_gpu_name: Option<&str>,
    has_discrete_gpu: bool,
    display_refresh_hz: u32,
    display_max_refresh_hz: u32,
    spikes: &[SpikeEvent],
    signals: &[TelemetrySignalWindow],
    config: &ConfigSnapshot,
) -> Vec<Finding> {
    analyze_session_deep(
        session_id,
        active_gpu_is_igpu,
        active_gpu_name,
        has_discrete_gpu,
        display_refresh_hz,
        display_max_refresh_hz,
        None,
        None,
        8192.0,
        false,
        &[],
        spikes,
        signals,
        config,
    )
}

/// Evaluates all deterministic rules, bottleneck heuristics, and hardware/background-app insights.
/// Fixes the Lift Paradox by combining spike-lift correlation with sustained chronic detection.
#[allow(clippy::too_many_arguments)]
pub fn analyze_session_deep(
    session_id: &str,
    active_gpu_is_igpu: bool,
    active_gpu_name: Option<&str>,
    has_discrete_gpu: bool,
    display_refresh_hz: u32,
    display_max_refresh_hz: u32,
    avg_fps: Option<f64>,
    p99_fps: Option<f64>,
    vram_total_mb: f64,
    frame_gen_hint: bool,
    buckets: &[FrameBucket],
    spikes: &[SpikeEvent],
    signals: &[TelemetrySignalWindow],
    config: &ConfigSnapshot,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let profile = build_bottleneck_profile(
        avg_fps,
        p99_fps,
        buckets,
        spikes,
        signals,
        vram_total_mb,
        frame_gen_hint,
    );

    // 1. WRONG_GPU_IGPU
    if active_gpu_is_igpu && has_discrete_gpu {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "WRONG_GPU_IGPU".to_string(),
            category: "hardware".to_string(),
            severity: "critical".to_string(),
            confidence: "high".to_string(),
            affected_spikes: spikes.len() as i64,
            lift_score: Some(10.0),
            title_key: "finding.wrong_gpu_igpu.title".to_string(),
            params: json!({
                "gpu_name": active_gpu_name.unwrap_or("Integrated GPU"),
            }),
            remedy_key: "finding.wrong_gpu_igpu.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // 2. POWER_LIMIT_BATTERY
    if config.power_source == "battery" {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "POWER_LIMIT_BATTERY".to_string(),
            category: "config".to_string(),
            severity: "critical".to_string(),
            confidence: "high".to_string(),
            affected_spikes: spikes.len() as i64,
            lift_score: None,
            title_key: "finding.power_battery.title".to_string(),
            params: json!({ "power_mode": config.power_mode }),
            remedy_key: "finding.power_battery.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // 3. OVERLAY_CONFLICT
    if config.overlays.len() >= OVERLAY_CONFLICT_MIN_COUNT {
        let names: Vec<String> = config.overlays.iter().map(|o| o.label.clone()).collect();
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "OVERLAY_CONFLICT".to_string(),
            category: "config".to_string(),
            severity: "warning".to_string(),
            confidence: "medium".to_string(),
            affected_spikes: 0,
            lift_score: None,
            title_key: "finding.overlay_conflict.title".to_string(),
            params: json!({ "count": names.len(), "overlays": names.join(", ") }),
            remedy_key: "finding.overlay_conflict.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    let total_signals = signals.len().max(1) as f64;
    let total_spikes = spikes.len().max(1) as f64;
    let cpu_peak_str = profile
        .cpu_temp_peak_c
        .map(|c| format!("{c:.1}"))
        .unwrap_or_else(|| "95+".to_string());
    let gpu_peak_str = profile
        .gpu_temp_peak_c
        .map(|c| format!("{c:.0}"))
        .unwrap_or_else(|| "?".to_string());

    // 4A. CPU_THERMAL_THROTTLE (separates blazing CPU from cool GPU cleanly, never killed by Lift Paradox!)
    let cpu_hot_spikes: Vec<i64> = spikes
        .iter()
        .filter(|s| {
            s.cause_tags.iter().any(|t| t == "cpu_thermal")
                || s.evidence
                    .get("cpu_temp_c")
                    .and_then(|v| v.as_f64())
                    .map(|c| c >= CPU_THERMAL_WARN_C)
                    .unwrap_or(false)
        })
        .map(|s| s.id)
        .filter(|&id| id > 0)
        .collect();
    let cpu_hot_spike_count = spikes
        .iter()
        .filter(|s| {
            s.cause_tags.iter().any(|t| t == "cpu_thermal")
                || s.evidence
                    .get("cpu_temp_c")
                    .and_then(|v| v.as_f64())
                    .map(|c| c >= CPU_THERMAL_WARN_C)
                    .unwrap_or(false)
        })
        .count();
    let cpu_hot_sig_ratio = signals
        .iter()
        .filter(|s| {
            s.cpu_temp_c
                .map(|c| c >= CPU_THERMAL_WARN_C)
                .unwrap_or(false)
        })
        .count() as f64
        / total_signals;

    if profile.cpu_temp_peak_c.unwrap_or(0.0) >= CPU_THERMAL_WARN_C
        && (cpu_hot_spike_count >= CPU_THERMAL_MIN_SPIKES
            || cpu_hot_sig_ratio >= CPU_THERMAL_CHRONIC_RATIO
            || (cpu_hot_spike_count >= 1
                && profile.cpu_temp_peak_c.unwrap_or(0.0) >= CPU_THERMAL_CRIT_C))
    {
        let lift = if !spikes.is_empty() {
            let p_sp = cpu_hot_spike_count as f64 / total_spikes;
            Some(((p_sp / (cpu_hot_sig_ratio + LIFT_SMOOTHING_PRIOR)) * 100.0).round() / 100.0)
        } else {
            None
        };
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "CPU_THERMAL_THROTTLE".to_string(),
            category: "hardware".to_string(),
            severity: if profile.cpu_temp_peak_c.unwrap_or(0.0) >= CPU_THERMAL_CRIT_C
                || cpu_hot_spike_count >= CPU_THERMAL_CRIT_SPIKE_COUNT
            {
                "critical"
            } else {
                "warning"
            }
            .to_string(),
            confidence: "high".to_string(),
            affected_spikes: cpu_hot_spike_count as i64,
            lift_score: lift,
            title_key: "finding.cpu_thermal.title".to_string(),
            params: json!({
                "cpu_peak_c": cpu_peak_str,
                "gpu_peak_c": gpu_peak_str,
                "count": cpu_hot_spike_count,
                "avg_fps": avg_fps.map(|v| format!("{v:.0}")).unwrap_or_else(|| "?".to_string()),
            }),
            remedy_key: "finding.cpu_thermal.remedy".to_string(),
            spike_ids: cpu_hot_spikes,
        });
    }

    // 4B. GPU_THERMAL_THROTTLE (only triggered when GPU itself exceeds safe temp / HW slowdown!)
    let gpu_hot_spikes_count = spikes
        .iter()
        .filter(|s| {
            s.cause_tags.iter().any(|t| t == "gpu_thermal")
                || s.evidence
                    .get("gpu_throttled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                || (s.cause_tags.iter().any(|t| t == "throttle")
                    && !s.cause_tags.iter().any(|t| t == "cpu_thermal")
                    && s.evidence
                        .get("cpu_temp_c")
                        .and_then(|v| v.as_f64())
                        .is_none())
        })
        .count();
    let gpu_hot_sig_ratio = signals
        .iter()
        .filter(|s| s.thermal_or_power_throttle)
        .count() as f64
        / total_signals;

    if profile.gpu_temp_peak_c.unwrap_or(0.0) >= GPU_THERMAL_WARN_C
        || gpu_hot_spikes_count >= GPU_THERMAL_MIN_SPIKES
    {
        let lift = if !spikes.is_empty() {
            let p_sp = gpu_hot_spikes_count as f64 / total_spikes;
            Some(((p_sp / (gpu_hot_sig_ratio + LIFT_SMOOTHING_PRIOR)) * 100.0).round() / 100.0)
        } else {
            None
        };
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "THERMAL_POWER_THROTTLE".to_string(),
            category: "hardware".to_string(),
            severity: if profile.gpu_temp_peak_c.unwrap_or(0.0) >= GPU_THERMAL_CRIT_C {
                "critical"
            } else {
                "warning"
            }
            .to_string(),
            confidence: "high".to_string(),
            affected_spikes: gpu_hot_spikes_count as i64,
            lift_score: lift,
            title_key: "finding.thermal_throttle.title".to_string(),
            params: json!({
                "count": gpu_hot_spikes_count,
                "gpu_peak_c": gpu_peak_str,
            }),
            remedy_key: "finding.thermal_throttle.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // 5. VRAM_OVERCOMMIT (8 GB laptop saturation >= 85% + freezes or pacing drop, OR >= 91%)
    let vram_spikes_count = spikes
        .iter()
        .filter(|s| s.cause_tags.iter().any(|t| t == "vram_spill"))
        .count();
    let vram_pct = profile.vram_peak_pct.unwrap_or(0.0);
    if vram_spikes_count >= VRAM_MIN_SPIKES
        || vram_pct >= VRAM_ALWAYS_PCT
        || (vram_pct >= VRAM_WARN_PCT
            && (profile.freeze_count >= SEVERE_FREEZE_MIN_COUNT
                || profile.pacing_consistency_pct < VRAM_PACING_CONSISTENCY_MIN_PCT))
    {
        let used_gb = profile.vram_peak_mb.unwrap_or(0.0) / 1024.0;
        let tot_gb = profile.vram_total_mb / 1024.0;
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "VRAM_OVERCOMMIT".to_string(),
            category: "hardware".to_string(),
            severity: if vram_pct >= VRAM_CRIT_PCT
                || (vram_pct >= VRAM_CRIT_WITH_FREEZES_PCT
                    && profile.freeze_count >= SEVERE_FREEZE_CRIT_COUNT)
            {
                "critical"
            } else {
                "warning"
            }
            .to_string(),
            confidence: "high".to_string(),
            affected_spikes: vram_spikes_count as i64,
            lift_score: None,
            title_key: "finding.vram_overcommit.title".to_string(),
            params: json!({
                "count": vram_spikes_count.max(profile.freeze_count),
                "vram_used_gb": format!("{used_gb:.1}"),
                "vram_total_gb": format!("{tot_gb:.1}"),
                "vram_pct": format!("{vram_pct:.0}"),
                "freeze_count": profile.freeze_count,
                "max_freeze_ms": format!("{:.0}", profile.max_freeze_ms),
            }),
            remedy_key: if profile.frame_gen_detected {
                "finding.vram_overcommit_fg.remedy"
            } else {
                "finding.vram_overcommit.remedy"
            }
            .to_string(),
            spike_ids: vec![],
        });
    }

    // 6. RAM_PRESSURE (< 1150 MB free RAM with spikes OR critical < 800 MB free RAM anywhere)
    let ram_spikes_count = spikes
        .iter()
        .filter(|s| {
            s.cause_tags.iter().any(|t| t == "ram_pressure")
                || s.evidence
                    .get("min_ram_mb")
                    .and_then(|v| v.as_u64())
                    .map(|r| r < RAM_PRESSURE_WARN_MB)
                    .unwrap_or(false)
        })
        .count();
    let min_ram = profile.min_free_ram_mb.unwrap_or(u64::MAX);
    if min_ram < RAM_PRESSURE_WARN_MB
        && (ram_spikes_count >= RAM_PRESSURE_MIN_SPIKES || min_ram < RAM_PRESSURE_ALWAYS_MB)
    {
        let top_app_hint = if profile.top_background_apps.is_empty() {
            "tarayıcı ve arka plan uygulamalarını".to_string()
        } else {
            profile
                .top_background_apps
                .iter()
                .take(2)
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "RAM_PRESSURE".to_string(),
            category: "hardware".to_string(),
            severity: if min_ram < RAM_PRESSURE_CRIT_MB {
                "critical"
            } else {
                "warning"
            }
            .to_string(),
            confidence: "high".to_string(),
            affected_spikes: ram_spikes_count as i64,
            lift_score: None,
            title_key: "finding.ram_pressure.title".to_string(),
            params: json!({
                "count": ram_spikes_count,
                "min_ram_mb": min_ram,
                "apps": top_app_hint,
            }),
            remedy_key: "finding.ram_pressure.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // 7. BG_CPU_SPIKE — aggregate per closable background app >= 6.0% peak CPU
    let mut bg_spike_hits: HashMap<String, (usize, f64, Vec<i64>)> = HashMap::new();
    for sp in spikes {
        if let Some(bg) = sp.evidence.get("bg_cpu") {
            if let (Some(proc_name), Some(pct)) = (
                bg.get("process").and_then(|v| v.as_str()),
                bg.get("pct").and_then(|v| v.as_f64()),
            ) {
                if pct >= BG_CPU_SPIKE_MIN_PCT
                    && !is_unclosable_system_or_ac_proc(&proc_name.to_lowercase())
                {
                    let e =
                        bg_spike_hits
                            .entry(proc_name.to_string())
                            .or_insert((0, 0.0, Vec::new()));
                    e.0 += 1;
                    if pct > e.1 {
                        e.1 = pct;
                    }
                    if sp.id > 0 {
                        e.2.push(sp.id);
                    }
                }
            }
        }
    }
    for (proc_name, sig_peak) in &profile.top_background_apps {
        if *sig_peak >= BG_CPU_SIGNAL_PEAK_PCT && !bg_spike_hits.contains_key(proc_name) {
            bg_spike_hits.insert(proc_name.clone(), (1, *sig_peak, Vec::new()));
        }
    }
    let mut bg_sorted: Vec<(String, usize, f64, Vec<i64>)> = bg_spike_hits
        .into_iter()
        .filter(|(_, (cnt, peak, _))| {
            *cnt >= BG_CPU_MIN_SPIKES || *peak >= BG_CPU_SINGLE_PEAK_TRIGGER_PCT
        })
        .map(|(n, (cnt, peak, ids))| (n, cnt, peak, ids))
        .collect();
    bg_sorted.sort_by(|a, b| b.2.total_cmp(&a.2));

    for (proc_name, cnt, peak, sp_ids) in bg_sorted.into_iter().take(2) {
        let lower = proc_name.to_lowercase();
        let remedy_key = if lower.contains("leagueclient") || lower.contains("riotclient") {
            "finding.bg_riot_client.remedy"
        } else if lower.contains("blitz")
            || lower.contains("overwolf")
            || lower.contains("msedgewebview2")
            || lower.contains("discord")
        {
            "finding.bg_companion.remedy"
        } else {
            "finding.bg_cpu_spike.remedy"
        };
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "BG_CPU_SPIKE".to_string(),
            category: "background".to_string(),
            severity: if peak >= BG_CPU_WARN_PCT || cnt >= BG_CPU_WARN_SPIKE_COUNT {
                "warning"
            } else {
                "info"
            }
            .to_string(),
            confidence: if cnt >= BG_CPU_MIN_SPIKES {
                "high"
            } else {
                "medium"
            }
            .to_string(),
            affected_spikes: cnt as i64,
            lift_score: None,
            title_key: "finding.bg_cpu_spike.title".to_string(),
            params: json!({
                "process": proc_name,
                "count": cnt,
                "peak_pct": format!("{peak:.1}"),
            }),
            remedy_key: remedy_key.to_string(),
            spike_ids: sp_ids,
        });
    }

    // 8. CPU_BOUND_UNCAPPED (GPU under-utilized while running >110 FPS & hammering CPU/thermals)
    if buckets.len() >= CPU_BOUND_MIN_BUCKETS
        && profile.gpu_util_avg > 0.0
        && profile.gpu_util_avg < CPU_BOUND_MAX_GPU_UTIL_PCT
        && avg_fps.unwrap_or(0.0) >= CPU_BOUND_MIN_AVG_FPS
        && (profile.cpu_temp_peak_c.unwrap_or(0.0) >= CPU_BOUND_MIN_CPU_TEMP_C
            || spikes.len() >= CPU_BOUND_MIN_SPIKES)
    {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "CPU_BOUND_UNCAPPED".to_string(),
            category: "config".to_string(),
            severity: "info".to_string(),
            confidence: "high".to_string(),
            affected_spikes: 0,
            lift_score: None,
            title_key: "finding.cpu_bound_uncapped.title".to_string(),
            params: json!({
                "gpu_util": format!("{:.0}", profile.gpu_util_avg),
                "cpu_util": format!("{:.0}", profile.cpu_util_avg),
                "avg_fps": avg_fps.map(|v| format!("{v:.0}")).unwrap_or_else(|| "?".to_string()),
                "cpu_peak_c": cpu_peak_str,
                "hz": display_max_refresh_hz.max(display_refresh_hz).max(144),
            }),
            remedy_key: "finding.cpu_bound_uncapped.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // 9. SEVERE_FREEZE_SPIKES (> 100ms freezes or > 350ms major hitch)
    let freeze_ids: Vec<i64> = spikes
        .iter()
        .filter(|s| s.severity == "freeze" || s.frame_time_ms >= SEVERE_FREEZE_SINGLE_MS)
        .map(|s| s.id)
        .filter(|&id| id > 0)
        .collect();
    if profile.freeze_count >= SEVERE_FREEZE_MIN_COUNT
        || profile.max_freeze_ms >= SEVERE_FREEZE_SINGLE_MS
    {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "SEVERE_FREEZE_SPIKES".to_string(),
            category: "game".to_string(),
            severity: if profile.freeze_count >= SEVERE_FREEZE_CRIT_COUNT
                || profile.max_freeze_ms >= SEVERE_FREEZE_CRIT_MS
            {
                "critical"
            } else {
                "warning"
            }
            .to_string(),
            confidence: "high".to_string(),
            affected_spikes: profile.freeze_count.max(1) as i64,
            lift_score: None,
            title_key: "finding.severe_freeze.title".to_string(),
            params: json!({
                "freeze_count": profile.freeze_count.max(1),
                "max_freeze_ms": format!("{:.0}", profile.max_freeze_ms),
                "low1_fps": p99_fps.map(|v| format!("{v:.0}")).unwrap_or_else(|| "?".to_string()),
                "avg_fps": avg_fps.map(|v| format!("{v:.0}")).unwrap_or_else(|| "?".to_string()),
            }),
            remedy_key: "finding.severe_freeze.remedy".to_string(),
            spike_ids: freeze_ids,
        });
    }

    // 10..12 Sustained Hybrid Correlation Rules (Disk, DPC, Shader)
    if !spikes.is_empty() {
        push_hybrid_finding(
            &mut findings,
            session_id,
            spikes,
            "DISK_BOTTLENECK",
            "hardware",
            "finding.disk_bottleneck.title",
            "finding.disk_bottleneck.remedy",
            |s| s.cause_tags.iter().any(|t| t == "disk_bottleneck"),
            signals
                .iter()
                .filter(|s| s.disk_latency_ms >= DISK_LATENCY_THRESHOLD_MS)
                .count() as f64
                / total_signals,
            total_spikes,
            |cnt| json!({ "count": cnt }),
            false,
        );

        push_hybrid_finding(
            &mut findings,
            session_id,
            spikes,
            "DPC_DRIVER_LATENCY",
            "driver",
            "finding.dpc_latency.title",
            "finding.dpc_latency.remedy",
            |s| s.cause_tags.iter().any(|t| t == "dpc_latency"),
            signals
                .iter()
                .filter(|s| {
                    s.dpc_pct >= DPC_TIME_THRESHOLD_PCT || s.interrupt_pct >= ISR_TIME_THRESHOLD_PCT
                })
                .count() as f64
                / total_signals,
            total_spikes,
            |cnt| json!({ "count": cnt }),
            false,
        );

        push_hybrid_finding(
            &mut findings,
            session_id,
            spikes,
            "SHADER_PSO_COMPILE",
            "game",
            "finding.shader_pso.title",
            "finding.shader_pso.remedy",
            |s| s.cause_tags.iter().any(|t| t == "shader_pso"),
            signals.iter().filter(|s| s.shader_burst_hint).count() as f64 / total_signals,
            total_spikes,
            |cnt| json!({ "count": cnt }),
            false,
        );
    }

    // 13. SYSTEM_CONFIG_AUDIT (only trigger when explicitly false)
    if config.hags_enabled == Some(false) || config.game_mode == Some(false) {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "SYSTEM_CONFIG_AUDIT".to_string(),
            category: "config".to_string(),
            severity: "info".to_string(),
            confidence: "medium".to_string(),
            affected_spikes: 0,
            lift_score: None,
            title_key: "finding.system_config.title".to_string(),
            params: json!({
                "hags": config.hags_enabled.unwrap_or(false),
                "game_mode": config.game_mode.unwrap_or(false),
            }),
            remedy_key: "finding.system_config.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // 14. DISPLAY_REFRESH_SUBOPTIMAL
    if display_max_refresh_hz >= DISPLAY_HIGH_REFRESH_MIN_HZ
        && display_refresh_hz > 0
        && display_refresh_hz + DISPLAY_REFRESH_GAP_HZ < display_max_refresh_hz
    {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "DISPLAY_REFRESH_SUBOPTIMAL".to_string(),
            category: "config".to_string(),
            severity: "warning".to_string(),
            confidence: "high".to_string(),
            affected_spikes: 0,
            lift_score: None,
            title_key: "finding.display_refresh.title".to_string(),
            params: json!({
                "current_hz": display_refresh_hz,
                "max_hz": display_max_refresh_hz,
            }),
            remedy_key: "finding.display_refresh.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // 16 & 17. NETWORK_WIFI_JITTER & NETWORK_ISP_LAG (dual-target passive ICMP telemetry)
    findings.extend(super::network::analyze_network_rules(session_id, buckets));

    // Order findings cleanly: critical -> warning -> info, then by affected spikes desc
    findings.sort_by(|a, b| {
        let rank = |s: &str| match s {
            "critical" => 0,
            "warning" => 1,
            _ => 2,
        };
        rank(&a.severity)
            .cmp(&rank(&b.severity))
            .then_with(|| b.affected_spikes.cmp(&a.affected_spikes))
    });

    findings
}

#[allow(clippy::too_many_arguments)]
fn push_hybrid_finding<P, F>(
    findings: &mut Vec<Finding>,
    session_id: &str,
    spikes: &[SpikeEvent],
    rule_id: &str,
    category: &str,
    title_key: &str,
    remedy_key: &str,
    predicate: P,
    p_base: f64,
    total_spikes: f64,
    params_fn: F,
    can_escalate_critical: bool,
) where
    P: Fn(&SpikeEvent) -> bool,
    F: FnOnce(usize) -> serde_json::Value,
{
    let matched: Vec<&SpikeEvent> = spikes.iter().filter(|s| predicate(s)).collect();
    let count = matched.len();
    if count == 0 {
        return;
    }
    let p_spike = count as f64 / total_spikes;
    let lift = p_spike / (p_base + LIFT_SMOOTHING_PRIOR);
    let has_freeze = matched.iter().any(|s| s.severity == "freeze");
    let sustained = count >= HYBRID_MIN_SPIKES
        || (count >= HYBRID_FREEZE_MIN_SPIKES && has_freeze && lift >= HYBRID_FREEZE_MIN_LIFT);
    // Allow either sharp spike lift OR chronic widespread presence (>=22% of spikes)
    if !sustained || (lift < MIN_LIFT_THRESHOLD && p_spike < CHRONIC_SPIKE_SHARE_MIN) {
        return;
    }
    let conf = if count >= HYBRID_MIN_SPIKES
        && (lift >= HYBRID_HIGH_CONF_LIFT || p_base >= HYBRID_HIGH_CONF_PBASE)
    {
        "high"
    } else if lift >= HYBRID_MED_CONF_LIFT || count >= HYBRID_FREEZE_MIN_SPIKES {
        "medium"
    } else {
        "low"
    };
    let severity = if can_escalate_critical && conf == "high" {
        "critical"
    } else {
        "warning"
    };
    let ids: Vec<i64> = matched.iter().map(|s| s.id).filter(|&id| id > 0).collect();
    findings.push(Finding {
        id: 0,
        session_id: session_id.to_string(),
        rule_id: rule_id.to_string(),
        category: category.to_string(),
        severity: severity.to_string(),
        confidence: conf.to_string(),
        affected_spikes: count as i64,
        lift_score: Some((lift * 100.0).round() / 100.0),
        title_key: title_key.to_string(),
        params: params_fn(count),
        remedy_key: remedy_key.to_string(),
        spike_ids: ids,
    });
}
