use super::*;
use crate::models::{ConfigSnapshot, FrameBucket, OverlayInfo};
use crate::thresholds::MAX_SIGNAL_SAMPLES;

fn healthy_config() -> ConfigSnapshot {
    ConfigSnapshot {
        session_id: "s-test".to_string(),
        power_source: "ac".to_string(),
        power_mode: Some("balanced".to_string()),
        hags_enabled: Some(true),
        game_mode: Some(true),
        vrr_enabled: Some(true),
        overlays: vec![],
        gpu_list: vec![],
    }
}

fn make_frame_stream_with_spikes(
    total_frames: i64,
    step_ms: i64,
    base_ft: f64,
    spike_indices: &[i64],
    spike_ft: f64,
) -> Vec<RawFrameSample> {
    (0..total_frames)
        .map(|i| RawFrameSample {
            t_offset_ms: i * step_ms,
            frame_time_ms: if spike_indices.contains(&i) {
                spike_ft
            } else {
                base_ft
            },
            gpu_busy_ms: Some(base_ft * 0.7),
        })
        .collect()
}

fn make_buckets(count: usize, gpu_util: f64, gpu_temp: f64, vram_mb: f64) -> Vec<FrameBucket> {
    (0..count)
        .map(|i| FrameBucket {
            session_id: "s-test".to_string(),
            t_offset_ms: (i as i64) * 1000,
            ft_median_ms: 8.0,
            ft_p99_ms: 11.0,
            ft_max_ms: 14.0,
            gpu_busy_ms: Some(6.0),
            cpu_util_pct: Some(45.0),
            gpu_util_pct: Some(gpu_util),
            vram_ded_mb: Some(vram_mb),
            vram_shared_mb: Some(0.0),
            gpu_temp_c: Some(gpu_temp),
            perf_limit_pct: Some(0.0),
            net_gateway_ms: None,
            net_external_ms: None,
            net_loss_pct: None,
        })
        .collect()
}

fn rule_ids(findings: &[crate::models::Finding]) -> Vec<&str> {
    findings.iter().map(|f| f.rule_id.as_str()).collect()
}

// ============================================================================
// Core Spike Detector, Coalescing & Ring Buffer Invariants
// ============================================================================

#[test]
fn flat_frame_stream_yields_zero_spikes() {
    let samples = make_frame_stream_with_spikes(300, 8, 8.33, &[], 8.33);
    let spikes = detect_spikes("s1", &samples, &[]);
    assert!(spikes.is_empty());
}

#[test]
fn frame_gen_sub_ms_pairs_do_not_trigger_false_spikes() {
    let mut samples = Vec::new();
    for i in 0..300 {
        let ft = if i % 2 == 0 { 0.37 } else { 10.5 };
        samples.push(RawFrameSample {
            t_offset_ms: i * 5,
            frame_time_ms: ft,
            gpu_busy_ms: Some(4.8),
        });
    }
    let (coalesced, fg_detected) = coalesce_frame_gen_samples(&samples);
    assert!(
        fg_detected,
        "expected DLSS Frame Generation sub-ms pairs to be detected"
    );
    assert_eq!(coalesced.len(), 150);
    let total_raw: f64 = samples.iter().map(|s| s.frame_time_ms).sum();
    let total_merged: f64 = coalesced.iter().map(|s| s.frame_time_ms).sum();
    assert!((total_raw - total_merged).abs() < 1e-6);

    let spikes = detect_spikes("s-fg", &samples, &[]);
    assert!(
        spikes.is_empty(),
        "paired Frame-Gen frames must yield 0 false spikes: {spikes:?}"
    );
}

#[test]
fn single_transient_spike_does_not_emit_bottleneck_findings() {
    let samples = make_frame_stream_with_spikes(200, 5, 5.0, &[100], 75.0);
    let signals = vec![TelemetrySignalWindow {
        t_offset_ms: 500,
        disk_latency_ms: 42.0,
        ram_available_mb: 1050,
        dpc_pct: 5.0,
        ..Default::default()
    }];
    let spikes = detect_spikes("s-one", &samples, &signals);
    assert_eq!(spikes.len(), 1);
    let findings = analyze_session(
        "s-one",
        false,
        Some("dGPU"),
        true,
        200,
        200,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(
        findings.is_empty(),
        "single transient hitch must not emit noisy bottleneck findings: {findings:?}"
    );
}

#[test]
fn ring_buffer_caps_frames_and_14400_signals() {
    let mut rb = SessionRingBuffer::new(150);
    for i in 0..500 {
        rb.push_frame(RawFrameSample {
            t_offset_ms: i * 10,
            frame_time_ms: 8.0,
            gpu_busy_ms: None,
        });
    }
    assert_eq!(rb.frames_len(), 150);

    for i in 0..(MAX_SIGNAL_SAMPLES + 50) {
        rb.push_signal(TelemetrySignalWindow {
            t_offset_ms: (i as i64) * 1000,
            ..Default::default()
        });
    }
    let (_, sigs) = rb.snapshot();
    assert_eq!(sigs.len(), MAX_SIGNAL_SAMPLES);
    assert_eq!(sigs.first().unwrap().t_offset_ms, 50_000);
}

#[test]
fn healthy_session_emits_zero_findings() {
    let buckets = make_buckets(20, 88.0, 68.0, 4200.0);
    let signals: Vec<TelemetrySignalWindow> = (0..20)
        .map(|i| TelemetrySignalWindow {
            t_offset_ms: i * 1000,
            vram_pct: 52.0,
            cpu_temp_c: Some(74.0),
            ram_available_mb: 6400,
            ..Default::default()
        })
        .collect();
    let findings = analyze_session_deep(
        "s-clean",
        false,
        Some("RTX 4060"),
        true,
        200,
        200,
        Some(120.0),
        Some(102.0),
        8192.0,
        false,
        &buckets,
        &[],
        &signals,
        &healthy_config(),
    );
    assert!(
        findings.is_empty(),
        "clean session must emit 0 findings: {findings:?}"
    );
}

// ============================================================================
// Rule 01: WRONG_GPU_IGPU (Positive + Negative)
// ============================================================================

#[test]
fn rule01_wrong_gpu_igpu_positive() {
    let findings = analyze_session(
        "r1-pos",
        true,
        Some("Radeon 760M"),
        true,
        144,
        144,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"WRONG_GPU_IGPU"));
}

#[test]
fn rule01_wrong_gpu_igpu_negative_igpu_only_system_or_dgpu_active() {
    let no_dgpu = analyze_session(
        "r1-neg1",
        true,
        Some("Intel Iris"),
        false,
        60,
        60,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&no_dgpu).contains(&"WRONG_GPU_IGPU"));

    let using_dgpu = analyze_session(
        "r1-neg2",
        false,
        Some("RTX 4060"),
        true,
        144,
        144,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&using_dgpu).contains(&"WRONG_GPU_IGPU"));
}

// ============================================================================
// Rule 02: POWER_LIMIT_BATTERY (Positive + Negative)
// ============================================================================

#[test]
fn rule02_power_limit_battery_positive() {
    let mut cfg = healthy_config();
    cfg.power_source = "battery".to_string();
    let findings = analyze_session(
        "r2-pos",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &[],
        &[],
        &cfg,
    );
    assert!(rule_ids(&findings).contains(&"POWER_LIMIT_BATTERY"));
}

#[test]
fn rule02_power_limit_battery_negative_on_ac() {
    let findings = analyze_session(
        "r2-neg",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"POWER_LIMIT_BATTERY"));
}

// ============================================================================
// Rule 03: OVERLAY_CONFLICT (Positive + Negative)
// ============================================================================

#[test]
fn rule03_overlay_conflict_positive_two_overlays() {
    let mut cfg = healthy_config();
    cfg.overlays = vec![
        OverlayInfo {
            process_name: "RTSS.exe".to_string(),
            pid: 1001,
            label: "RivaTuner".to_string(),
        },
        OverlayInfo {
            process_name: "Overwolf.exe".to_string(),
            pid: 1002,
            label: "Overwolf".to_string(),
        },
    ];
    let findings = analyze_session(
        "r3-pos",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &[],
        &[],
        &cfg,
    );
    assert!(rule_ids(&findings).contains(&"OVERLAY_CONFLICT"));
}

#[test]
fn rule03_overlay_conflict_negative_single_overlay() {
    let mut cfg = healthy_config();
    cfg.overlays = vec![OverlayInfo {
        process_name: "RTSS.exe".to_string(),
        pid: 1001,
        label: "RivaTuner".to_string(),
    }];
    let findings = analyze_session(
        "r3-neg",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &[],
        &[],
        &cfg,
    );
    assert!(!rule_ids(&findings).contains(&"OVERLAY_CONFLICT"));
}

// ============================================================================
// Rule 04: CPU_THERMAL_THROTTLE (Positive + Negative)
// ============================================================================

#[test]
fn rule04_cpu_thermal_throttle_positive_chronic_not_killed_by_lift() {
    let samples = make_frame_stream_with_spikes(400, 15, 6.0, &[150, 220, 290, 340], 125.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| TelemetrySignalWindow {
            t_offset_ms: i * 150,
            cpu_temp_c: Some(96.5), // 100% of signals hot -> tests Lift Paradox fix
            ..Default::default()
        })
        .collect();
    let spikes = detect_spikes("r4-pos", &samples, &signals);
    let findings = analyze_session_deep(
        "r4-pos",
        false,
        Some("RTX 4060"),
        true,
        200,
        200,
        Some(166.0),
        Some(88.0),
        8188.0,
        false,
        &[],
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"CPU_THERMAL_THROTTLE"));
    assert!(
        !rule_ids(&findings).contains(&"THERMAL_POWER_THROTTLE"),
        "cool GPU must not be blamed when only CPU is hot"
    );
}

#[test]
fn rule04_cpu_thermal_throttle_negative_below_93c() {
    let samples = make_frame_stream_with_spikes(300, 15, 6.0, &[120, 180, 240], 65.0);
    let signals: Vec<TelemetrySignalWindow> = (0..30)
        .map(|i| TelemetrySignalWindow {
            t_offset_ms: i * 150,
            cpu_temp_c: Some(88.5),
            ..Default::default()
        })
        .collect();
    let spikes = detect_spikes("r4-neg", &samples, &signals);
    let findings = analyze_session_deep(
        "r4-neg",
        false,
        Some("RTX 4060"),
        true,
        200,
        200,
        Some(150.0),
        Some(110.0),
        8188.0,
        false,
        &[],
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"CPU_THERMAL_THROTTLE"));
}

// ============================================================================
// Rule 05: THERMAL_POWER_THROTTLE (GPU) (Positive + Negative)
// ============================================================================

#[test]
fn rule05_gpu_thermal_throttle_positive_at_84c() {
    let buckets = make_buckets(10, 95.0, 86.0, 5000.0);
    let findings = analyze_session_deep(
        "r5-pos",
        false,
        Some("RTX 4060"),
        true,
        144,
        144,
        Some(95.0),
        Some(72.0),
        8192.0,
        false,
        &buckets,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"THERMAL_POWER_THROTTLE"));
}

#[test]
fn rule05_gpu_thermal_throttle_negative_at_75c_no_hw_flag() {
    let buckets = make_buckets(10, 95.0, 75.0, 5000.0);
    let findings = analyze_session_deep(
        "r5-neg",
        false,
        Some("RTX 4060"),
        true,
        144,
        144,
        Some(95.0),
        Some(82.0),
        8192.0,
        false,
        &buckets,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"THERMAL_POWER_THROTTLE"));
}

// ============================================================================
// Rule 06: VRAM_OVERCOMMIT (Positive + Negative)
// ============================================================================

#[test]
fn rule06_vram_overcommit_positive_above_91_pct() {
    let buckets = make_buckets(10, 96.0, 72.0, 7600.0); // 7600 / 8192 = 92.8%
    let findings = analyze_session_deep(
        "r6-pos",
        false,
        Some("RTX 4060"),
        true,
        144,
        144,
        Some(80.0),
        Some(55.0),
        8192.0,
        true,
        &buckets,
        &[],
        &[],
        &healthy_config(),
    );
    let f = findings.iter().find(|f| f.rule_id == "VRAM_OVERCOMMIT");
    assert!(f.is_some());
    assert_eq!(f.unwrap().remedy_key, "finding.vram_overcommit_fg.remedy");
}

#[test]
fn rule06_vram_overcommit_negative_at_70_pct() {
    let buckets = make_buckets(10, 92.0, 70.0, 5734.0); // 70%
    let findings = analyze_session_deep(
        "r6-neg",
        false,
        Some("RTX 4060"),
        true,
        144,
        144,
        Some(100.0),
        Some(88.0),
        8192.0,
        false,
        &buckets,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"VRAM_OVERCOMMIT"));
}

// ============================================================================
// Rule 07: RAM_PRESSURE (Positive + Negative)
// ============================================================================

#[test]
fn rule07_ram_pressure_positive_below_800mb_or_correlated_spikes() {
    let samples = make_frame_stream_with_spikes(300, 15, 8.0, &[120, 190, 250], 70.0);
    let signals = vec![
        TelemetrySignalWindow {
            t_offset_ms: 1800,
            ram_available_mb: 980,
            ..Default::default()
        },
        TelemetrySignalWindow {
            t_offset_ms: 2850,
            ram_available_mb: 920,
            ..Default::default()
        },
        TelemetrySignalWindow {
            t_offset_ms: 3750,
            ram_available_mb: 950,
            ..Default::default()
        },
    ];
    let spikes = detect_spikes("r7-pos", &samples, &signals);
    let findings = analyze_session(
        "r7-pos",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"RAM_PRESSURE"));
}

#[test]
fn rule07_ram_pressure_negative_above_1150mb() {
    let samples = make_frame_stream_with_spikes(300, 15, 8.0, &[120, 190, 250], 70.0);
    let signals = vec![
        TelemetrySignalWindow {
            t_offset_ms: 1800,
            ram_available_mb: 2400,
            ..Default::default()
        },
        TelemetrySignalWindow {
            t_offset_ms: 2850,
            ram_available_mb: 2200,
            ..Default::default()
        },
    ];
    let spikes = detect_spikes("r7-neg", &samples, &signals);
    let findings = analyze_session(
        "r7-neg",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"RAM_PRESSURE"));
}

// ============================================================================
// Rule 08: BG_CPU_SPIKE (Positive + Negative)
// ============================================================================

#[test]
fn rule08_bg_cpu_spike_positive_closable_app_ignores_anticheat() {
    let samples = make_frame_stream_with_spikes(300, 15, 6.0, &[150, 210, 260], 62.0);
    let signals = vec![
        TelemetrySignalWindow {
            t_offset_ms: 2250,
            bg_cpu_proc: Some(("WhatsApp.Root.exe".to_string(), 14.2)),
            ..Default::default()
        },
        TelemetrySignalWindow {
            t_offset_ms: 3150,
            bg_cpu_proc: Some(("WhatsApp.Root.exe".to_string(), 15.8)),
            ..Default::default()
        },
        TelemetrySignalWindow {
            t_offset_ms: 3900,
            bg_cpu_proc: Some(("vgc.exe".to_string(), 18.0)),
            ..Default::default()
        },
    ];
    let spikes = detect_spikes("r8-pos", &samples, &signals);
    let findings = analyze_session_deep(
        "r8-pos",
        false,
        Some("RTX 4060"),
        true,
        200,
        200,
        Some(160.0),
        Some(70.0),
        8188.0,
        false,
        &[],
        &spikes,
        &signals,
        &healthy_config(),
    );
    let bg_procs: Vec<String> = findings
        .iter()
        .filter(|f| f.rule_id == "BG_CPU_SPIKE")
        .filter_map(|f| {
            f.params
                .get("process")
                .and_then(|v| v.as_str())
                .map(String::from)
        })
        .collect();
    assert!(bg_procs.contains(&"WhatsApp.Root.exe".to_string()));
    assert!(!bg_procs.contains(&"vgc.exe".to_string()));
}

#[test]
fn rule08_bg_cpu_spike_negative_below_threshold_and_system_only() {
    let samples = make_frame_stream_with_spikes(300, 15, 6.0, &[150, 210, 260], 62.0);
    let signals = vec![
        TelemetrySignalWindow {
            t_offset_ms: 2250,
            bg_cpu_proc: Some(("discord.exe".to_string(), 3.2)),
            ..Default::default()
        },
        TelemetrySignalWindow {
            t_offset_ms: 3150,
            bg_cpu_proc: Some(("dwm.exe".to_string(), 19.5)),
            ..Default::default()
        },
    ];
    let spikes = detect_spikes("r8-neg", &samples, &signals);
    let findings = analyze_session(
        "r8-neg",
        false,
        Some("dGPU"),
        true,
        200,
        200,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"BG_CPU_SPIKE"));
}

// ============================================================================
// Rule 09: CPU_BOUND_UNCAPPED (Positive + Negative)
// ============================================================================

#[test]
fn rule09_cpu_bound_uncapped_positive() {
    let buckets = make_buckets(20, 38.0, 58.0, 3100.0);
    let signals = vec![TelemetrySignalWindow {
        t_offset_ms: 5000,
        cpu_temp_c: Some(90.0),
        ..Default::default()
    }];
    let findings = analyze_session_deep(
        "r9-pos",
        false,
        Some("RTX 4060"),
        true,
        200,
        200,
        Some(225.0),
        Some(140.0),
        8192.0,
        false,
        &buckets,
        &[],
        &signals,
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"CPU_BOUND_UNCAPPED"));
}

#[test]
fn rule09_cpu_bound_uncapped_negative_when_gpu_bound() {
    let buckets = make_buckets(20, 94.0, 74.0, 5200.0);
    let signals = vec![TelemetrySignalWindow {
        t_offset_ms: 5000,
        cpu_temp_c: Some(90.0),
        ..Default::default()
    }];
    let findings = analyze_session_deep(
        "r9-neg",
        false,
        Some("RTX 4060"),
        true,
        200,
        200,
        Some(130.0),
        Some(105.0),
        8192.0,
        false,
        &buckets,
        &[],
        &signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"CPU_BOUND_UNCAPPED"));
}

// ============================================================================
// Rule 10: SEVERE_FREEZE_SPIKES (Positive + Negative)
// ============================================================================

#[test]
fn rule10_severe_freeze_spikes_positive_two_freezes_or_single_350ms() {
    let samples = make_frame_stream_with_spikes(250, 10, 8.0, &[120, 190], 145.0);
    let spikes = detect_spikes("r10-pos1", &samples, &[]);
    let findings = analyze_session(
        "r10-pos1",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &[],
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"SEVERE_FREEZE_SPIKES"));

    let samples_single = make_frame_stream_with_spikes(250, 10, 8.0, &[140], 410.0);
    let spikes_single = detect_spikes("r10-pos2", &samples_single, &[]);
    let findings_single = analyze_session(
        "r10-pos2",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes_single,
        &[],
        &healthy_config(),
    );
    assert!(rule_ids(&findings_single).contains(&"SEVERE_FREEZE_SPIKES"));
}

#[test]
fn rule10_severe_freeze_spikes_negative_only_minor_hitches() {
    let samples = make_frame_stream_with_spikes(250, 10, 8.0, &[100, 150, 200], 35.0);
    let spikes = detect_spikes("r10-neg", &samples, &[]);
    assert_eq!(spikes.len(), 3);
    let findings = analyze_session(
        "r10-neg",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"SEVERE_FREEZE_SPIKES"));
}

// ============================================================================
// Rule 11: DISK_BOTTLENECK (Positive + Negative)
// ============================================================================

#[test]
fn rule11_disk_bottleneck_positive_correlated() {
    let samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 90.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| {
            let t = i * 200;
            let hit = [3000_i64, 4400, 5800, 6800]
                .iter()
                .any(|&st| (t - st).abs() <= 200);
            TelemetrySignalWindow {
                t_offset_ms: t,
                disk_latency_ms: if hit { 45.0 } else { 2.0 },
                ..Default::default()
            }
        })
        .collect();
    let spikes = detect_spikes("r11-pos", &samples, &signals);
    let findings = analyze_session(
        "r11-pos",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"DISK_BOTTLENECK"));
}

#[test]
fn rule11_disk_bottleneck_negative_below_30ms() {
    let samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 90.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| TelemetrySignalWindow {
            t_offset_ms: i * 200,
            disk_latency_ms: 18.0,
            ..Default::default()
        })
        .collect();
    let spikes = detect_spikes("r11-neg", &samples, &signals);
    let findings = analyze_session(
        "r11-neg",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"DISK_BOTTLENECK"));
}

// ============================================================================
// Rule 12: DPC_DRIVER_LATENCY (Positive + Negative)
// ============================================================================

#[test]
fn rule12_dpc_driver_latency_positive() {
    let samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 85.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| {
            let t = i * 200;
            let hit = [3000_i64, 4400, 5800, 6800]
                .iter()
                .any(|&st| (t - st).abs() <= 200);
            TelemetrySignalWindow {
                t_offset_ms: t,
                dpc_pct: if hit { 3.4 } else { 0.3 },
                ..Default::default()
            }
        })
        .collect();
    let spikes = detect_spikes("r12-pos", &samples, &signals);
    let findings = analyze_session(
        "r12-pos",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"DPC_DRIVER_LATENCY"));
}

#[test]
fn rule12_dpc_driver_latency_negative() {
    let samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 85.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| TelemetrySignalWindow {
            t_offset_ms: i * 200,
            dpc_pct: 1.2,
            interrupt_pct: 1.5,
            ..Default::default()
        })
        .collect();
    let spikes = detect_spikes("r12-neg", &samples, &signals);
    let findings = analyze_session(
        "r12-neg",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"DPC_DRIVER_LATENCY"));
}

// ============================================================================
// Rule 13: SHADER_PSO_COMPILE (Positive + Negative)
// ============================================================================

#[test]
fn rule13_shader_pso_compile_positive() {
    let samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 68.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| {
            let t = i * 200;
            let hit = [3000_i64, 4400, 5800, 6800]
                .iter()
                .any(|&st| (t - st).abs() <= 200);
            TelemetrySignalWindow {
                t_offset_ms: t,
                shader_burst_hint: hit,
                ..Default::default()
            }
        })
        .collect();
    let spikes = detect_spikes("r13-pos", &samples, &signals);
    let findings = analyze_session(
        "r13-pos",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"SHADER_PSO_COMPILE"));
}

#[test]
fn rule13_shader_pso_compile_negative_when_short_spike_or_gpu_throttled() {
    // Sub-45ms hitches must NOT classify as shader PSO compile
    let short_samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 35.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| TelemetrySignalWindow {
            t_offset_ms: i * 200,
            shader_burst_hint: true,
            ..Default::default()
        })
        .collect();
    let spikes = detect_spikes("r13-neg1", &short_samples, &signals);
    let findings = analyze_session(
        "r13-neg1",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings).contains(&"SHADER_PSO_COMPILE"));

    // GPU-throttled spikes must NOT misattribute to shader PSO compile
    let long_samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 68.0);
    let throttled_signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| TelemetrySignalWindow {
            t_offset_ms: i * 200,
            shader_burst_hint: true,
            thermal_or_power_throttle: true,
            ..Default::default()
        })
        .collect();
    let spikes2 = detect_spikes("r13-neg2", &long_samples, &throttled_signals);
    let findings2 = analyze_session(
        "r13-neg2",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes2,
        &throttled_signals,
        &healthy_config(),
    );
    assert!(!rule_ids(&findings2).contains(&"SHADER_PSO_COMPILE"));
}

// ============================================================================
// Rule 14: SYSTEM_CONFIG_AUDIT (Positive + Negative)
// ============================================================================

#[test]
fn rule14_system_config_audit_positive_explicit_false() {
    let mut cfg = healthy_config();
    cfg.hags_enabled = Some(false);
    let findings = analyze_session(
        "r14-pos1",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &[],
        &[],
        &cfg,
    );
    assert!(rule_ids(&findings).contains(&"SYSTEM_CONFIG_AUDIT"));

    let mut cfg2 = healthy_config();
    cfg2.game_mode = Some(false);
    let findings2 = analyze_session(
        "r14-pos2",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &[],
        &[],
        &cfg2,
    );
    assert!(rule_ids(&findings2).contains(&"SYSTEM_CONFIG_AUDIT"));
}

#[test]
fn rule14_system_config_audit_negative_true_or_unknown_none() {
    let mut cfg = healthy_config();
    cfg.hags_enabled = None;
    cfg.game_mode = None;
    let findings = analyze_session(
        "r14-neg",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &[],
        &[],
        &cfg,
    );
    assert!(!rule_ids(&findings).contains(&"SYSTEM_CONFIG_AUDIT"));
}

// ============================================================================
// Rule 15: DISPLAY_REFRESH_SUBOPTIMAL (Positive + Negative)
// ============================================================================

#[test]
fn rule15_display_refresh_suboptimal_positive() {
    let findings = analyze_session(
        "r15-pos",
        false,
        Some("dGPU"),
        true,
        60,
        200,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(rule_ids(&findings).contains(&"DISPLAY_REFRESH_SUBOPTIMAL"));
}

#[test]
fn rule15_display_refresh_suboptimal_negative_within_5hz_or_60hz_panel() {
    let within_gap = analyze_session(
        "r15-neg1",
        false,
        Some("dGPU"),
        true,
        196,
        200,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&within_gap).contains(&"DISPLAY_REFRESH_SUBOPTIMAL"));

    let panel_60 = analyze_session(
        "r15-neg2",
        false,
        Some("dGPU"),
        true,
        60,
        60,
        &[],
        &[],
        &healthy_config(),
    );
    assert!(!rule_ids(&panel_60).contains(&"DISPLAY_REFRESH_SUBOPTIMAL"));
}

// ============================================================================
// Combined Multi-Fault Scenario
// ============================================================================

#[test]
fn multi_fault_session_correlates_bg_cpu_ram_disk_dpc_and_shader_simultaneously() {
    let samples = make_frame_stream_with_spikes(400, 20, 8.3, &[150, 220, 290, 340], 125.0);
    let signals: Vec<TelemetrySignalWindow> = (0..40)
        .map(|i| {
            let t = i * 200;
            let hit = [3000_i64, 4400, 5800, 6800]
                .iter()
                .any(|&st| (t - st).abs() <= 200);
            let mut s = TelemetrySignalWindow {
                t_offset_ms: t,
                ..Default::default()
            };
            if hit {
                s.bg_cpu_proc = Some(("updater.exe".to_string(), 29.0));
                s.disk_latency_ms = 38.0;
                s.ram_available_mb = 900;
                s.dpc_pct = 3.8;
                s.shader_burst_hint = true;
            }
            s
        })
        .collect();
    let spikes = detect_spikes("s-multi", &samples, &signals);
    assert_eq!(spikes.len(), 4);
    let findings = analyze_session(
        "s-multi",
        false,
        Some("dGPU"),
        true,
        144,
        144,
        &spikes,
        &signals,
        &healthy_config(),
    );
    let ids = rule_ids(&findings);
    assert!(ids.contains(&"BG_CPU_SPIKE"));
    assert!(ids.contains(&"RAM_PRESSURE"));
    assert!(ids.contains(&"DISK_BOTTLENECK"));
    assert!(ids.contains(&"DPC_DRIVER_LATENCY"));
    assert!(ids.contains(&"SHADER_PSO_COMPILE"));
    assert!(ids.contains(&"SEVERE_FREEZE_SPIKES"));
}

// ============================================================================
// Rules 16 & 17: Dual-Target Passive Network Separation (Wi-Fi vs ISP)
// ============================================================================

#[test]
fn rule_16_network_wifi_jitter_positive_and_negative() {
    let mut bad_buckets = make_buckets(15, 70.0, 68.0, 3000.0);
    for (i, b) in bad_buckets.iter_mut().enumerate() {
        // Home Wi-Fi / router oscillating wildly: 2 ms -> 42 ms
        b.net_gateway_ms = Some(if i % 3 == 0 { 42.0 } else { 3.0 });
        b.net_external_ms = Some(if i % 3 == 0 { 74.0 } else { 28.0 });
        b.net_loss_pct = Some(0.0);
    }
    let findings = analyze_network_rules("r16-pos", &bad_buckets);
    let ids = rule_ids(&findings);
    assert!(ids.contains(&"NETWORK_WIFI_JITTER"));
    assert!(
        !ids.contains(&"NETWORK_ISP_LAG"),
        "when Wi-Fi/router itself spikes, must blame Wi-Fi not ISP"
    );

    let mut clean_buckets = make_buckets(15, 70.0, 68.0, 3000.0);
    for b in &mut clean_buckets {
        b.net_gateway_ms = Some(1.4);
        b.net_external_ms = Some(22.0);
        b.net_loss_pct = Some(0.0);
    }
    assert!(analyze_network_rules("r16-neg", &clean_buckets).is_empty());
}

#[test]
fn rule_17_network_isp_lag_positive_and_negative() {
    let mut isp_bad = make_buckets(15, 70.0, 68.0, 3000.0);
    for (i, b) in isp_bad.iter_mut().enumerate() {
        // Local router rock-solid at 1.5 ms, external ISP spikes to 145 ms
        b.net_gateway_ms = Some(1.5);
        b.net_external_ms = Some(if i == 3 || i == 7 || i == 11 {
            145.0
        } else {
            24.0
        });
        b.net_loss_pct = Some(0.0);
    }
    let findings = analyze_network_rules("r17-pos", &isp_bad);
    let ids = rule_ids(&findings);
    assert!(ids.contains(&"NETWORK_ISP_LAG"));
    assert!(!ids.contains(&"NETWORK_WIFI_JITTER"));

    // Only a single isolated ping blip (< NET_MIN_BAD_SAMPLES) should not fire
    let mut single_blip = make_buckets(15, 70.0, 68.0, 3000.0);
    for (i, b) in single_blip.iter_mut().enumerate() {
        b.net_gateway_ms = Some(1.5);
        b.net_external_ms = Some(if i == 5 { 130.0 } else { 24.0 });
        b.net_loss_pct = Some(0.0);
    }
    assert!(analyze_network_rules("r17-neg", &single_blip).is_empty());
}

#[test]
fn evaluate_user_bookmarks_classifies_all_five_verdicts() {
    let mut buckets = make_buckets(30, 75.0, 70.0, 3500.0);
    for b in &mut buckets {
        b.net_gateway_ms = Some(1.6);
        b.net_external_ms = Some(25.0);
        b.net_loss_pct = Some(0.0);
    }
    // t=10s: Wi-Fi spike only
    buckets[10].net_gateway_ms = Some(48.0);
    buckets[10].net_external_ms = Some(80.0);
    // t=15s: ISP spike only (local router stays clean)
    buckets[15].net_gateway_ms = Some(1.8);
    buckets[15].net_external_ms = Some(150.0);
    // t=20s: Both hardware spike + Wi-Fi spike
    buckets[20].net_gateway_ms = Some(52.0);
    buckets[20].net_external_ms = Some(90.0);

    let spikes = vec![
        crate::models::SpikeEvent {
            id: 1,
            session_id: "s-bm".to_string(),
            t_offset_ms: 5_200, // near t=5s bookmark -> fps_hardware
            frame_time_ms: 112.0,
            baseline_ms: 8.0,
            severity: "freeze".to_string(),
            cause_tags: vec!["vram_spill".to_string()],
            evidence: serde_json::json!({}),
        },
        crate::models::SpikeEvent {
            id: 2,
            session_id: "s-bm".to_string(),
            t_offset_ms: 20_300, // near t=20s bookmark -> both
            frame_time_ms: 95.0,
            baseline_ms: 8.0,
            severity: "major".to_string(),
            cause_tags: vec!["cpu_spike".to_string()],
            evidence: serde_json::json!({}),
        },
    ];

    let marks = evaluate_user_bookmarks(
        "s-bm",
        &[5_000, 10_000, 15_000, 20_000, 26_000],
        &buckets,
        &spikes,
    );
    assert_eq!(marks.len(), 5);
    assert_eq!(marks[0].verdict, "fps_hardware");
    assert_eq!(marks[1].verdict, "wifi_router");
    assert_eq!(marks[2].verdict, "isp_internet");
    assert_eq!(marks[3].verdict, "both");
    assert_eq!(marks[4].verdict, "clean");
}
