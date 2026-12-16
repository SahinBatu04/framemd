use crate::{config_audit, hw_profile, nvml, pdh_sys, sidecar, win_sys};
use framemd_core::detector::{
    analyze_session_deep, coalesce_frame_gen_samples, detect_spikes, percentile_f64,
    RawFrameSample, TelemetrySignalWindow,
};
use framemd_core::{ConfigSnapshot, FrameBucket, OverlayInfo};
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct RuleConfusionRow {
    pub rule_id: String,
    pub tp: usize,
    pub fp: usize,
    pub tn: usize,
    pub fn_count: usize,
    pub precision_pct: f64,
    pub recall_pct: f64,
    pub f1_pct: f64,
    pub fpr_pct: f64,
    pub fnr_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveExperimentResult {
    pub id: String,
    pub name: String,
    pub expected_rule: Option<String>,
    pub observed_rules: Vec<String>,
    pub passed: bool,
    pub telemetry_evidence: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValidationSuiteReport {
    pub live_experiments: Vec<LiveExperimentResult>,
    pub confusion_matrix: Vec<RuleConfusionRow>,
    pub totals: ConfusionTotals,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfusionTotals {
    pub total_scenarios: usize,
    pub tp: usize,
    pub fp: usize,
    pub tn: usize,
    pub fn_count: usize,
    pub precision_pct: f64,
    pub recall_pct: f64,
    pub f1_pct: f64,
    pub accuracy_pct: f64,
    pub fpr_pct: f64,
    pub fnr_pct: f64,
}

/// Runs both live controlled Windows hardware stress experiments AND a 150-scenario
/// deterministic 15-rule confusion matrix benchmark.
pub fn run_full_validation_suite() -> ValidationSuiteReport {
    let live_experiments = vec![
        run_live_clean_baseline(),
        run_live_induced_bg_cpu(),
        run_live_induced_ram_delta(),
        run_live_nvml_and_thermal_baseline(),
    ];

    let confusion_matrix = run_15_rule_confusion_matrix();
    let tp: usize = confusion_matrix.iter().map(|r| r.tp).sum();
    let fp: usize = confusion_matrix.iter().map(|r| r.fp).sum();
    let tn: usize = confusion_matrix.iter().map(|r| r.tn).sum();
    let fn_count: usize = confusion_matrix.iter().map(|r| r.fn_count).sum();
    let total = tp + fp + tn + fn_count;
    let prec = ratio_pct(tp, tp + fp);
    let rec = ratio_pct(tp, tp + fn_count);
    let f1 = if prec + rec > 0.0 {
        round2(2.0 * prec * rec / (prec + rec))
    } else {
        0.0
    };

    ValidationSuiteReport {
        live_experiments,
        confusion_matrix,
        totals: ConfusionTotals {
            total_scenarios: total,
            tp,
            fp,
            tn,
            fn_count,
            precision_pct: prec,
            recall_pct: rec,
            f1_pct: f1,
            accuracy_pct: ratio_pct(tp + tn, total),
            fpr_pct: ratio_pct(fp, fp + tn),
            fnr_pct: ratio_pct(fn_count, fn_count + tp),
        },
    }
}

fn run_live_clean_baseline() -> LiveExperimentResult {
    let mut sampler = pdh_sys::SystemSampler::new();
    let nvml_mon = nvml::NvmlMonitor::try_init();
    let mut signals = Vec::new();
    let mut max_bg_pct = 0.0_f64;
    let mut min_ram_mb = u64::MAX;
    let mut max_gpu_temp = 0.0_f64;

    let start = Instant::now();
    for i in 0..4 {
        std::thread::sleep(Duration::from_millis(750));
        let s = sampler.sample(Some("framemd-service.exe"));
        let g = nvml_mon.as_ref().and_then(|m| m.sample_primary());
        if let Some((_, pct)) = &s.top_cpu_process {
            max_bg_pct = max_bg_pct.max(*pct);
        }
        min_ram_mb = min_ram_mb.min(s.ram_available_mb);
        if let Some(ref gm) = g {
            max_gpu_temp = max_gpu_temp.max(gm.temp_c);
        }
        signals.push(TelemetrySignalWindow {
            t_offset_ms: start.elapsed().as_millis() as i64 + (i * 10),
            vram_pct: g
                .as_ref()
                .map(|m| (m.vram_used_mb / m.vram_total_mb.max(1024.0)) * 100.0)
                .unwrap_or(0.0),
            thermal_or_power_throttle: g
                .as_ref()
                .map(|m| !m.throttle_reasons.is_empty() || m.temp_c >= 84.0)
                .unwrap_or(false),
            bg_cpu_proc: s.top_cpu_process.clone(),
            dpc_pct: s.dpc_pct,
            interrupt_pct: s.interrupt_pct,
            disk_latency_ms: s.disk_latency_ms,
            cpu_temp_c: s.cpu_temp_c,
            ram_available_mb: s.ram_available_mb,
            ..Default::default()
        });
    }

    // Flat 120 FPS frame stream (no spikes) paired with real live host telemetry
    let samples = make_stream(300, 10, 8.33, &[], 8.33);
    let spikes = detect_spikes("live-clean", &samples, &signals);
    let findings = analyze_session_deep(
        "live-clean",
        false,
        Some("Discrete GPU"),
        true,
        200,
        200,
        Some(120.0),
        Some(118.0),
        8192.0,
        false,
        &[],
        &spikes,
        &signals,
        &clean_cfg("live-clean"),
    );
    let observed: Vec<String> = findings.iter().map(|f| f.rule_id.clone()).collect();
    // Pass if zero thermal/VRAM/RAM/disk/DPC/shader false positives triggered on idle clean baseline
    let false_hw_rules: Vec<&String> = observed
        .iter()
        .filter(|r| {
            matches!(
                r.as_str(),
                "THERMAL_POWER_THROTTLE"
                    | "VRAM_OVERCOMMIT"
                    | "RAM_PRESSURE"
                    | "DISK_BOTTLENECK"
                    | "DPC_DRIVER_LATENCY"
                    | "SHADER_PSO_COMPILE"
            )
        })
        .collect();

    LiveExperimentResult {
        id: "LIVE-01".to_string(),
        name: "Real Host Idle Clean Baseline (PDH + NVML + Flat 120 FPS)".to_string(),
        expected_rule: None,
        observed_rules: observed.clone(),
        passed: spikes.is_empty() && false_hw_rules.is_empty(),
        telemetry_evidence: json!({
            "samples_1hz": signals.len(),
            "detected_spikes": spikes.len(),
            "min_available_ram_mb": min_ram_mb,
            "max_gpu_temp_c": round2(max_gpu_temp),
            "max_bg_cpu_pct": round2(max_bg_pct),
        }),
    }
}

fn run_live_induced_bg_cpu() -> LiveExperimentResult {
    // Spawn a real external Python multi-thread CPU burner process for ~4.5s so
    // `pdh_sys::SystemSampler` (`NtQuerySystemInformation`) measures genuine external CPU load.
    let worker_code = r#"
import threading, time, math
stop = time.time() + 4.5
def burn():
    x = 1.0001
    while time.time() < stop:
        for _ in range(50000):
            x = math.sqrt(x * 1.000001 + 1.0)
threads = [threading.Thread(target=burn) for _ in range(3)]
for t in threads: t.start()
for t in threads: t.join()
"#;
    let mut cmd = Command::new("python");
    cmd.args(["-c", worker_code])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return LiveExperimentResult {
                id: "LIVE-02".to_string(),
                name: "Real Host Induced Background CPU Load (python.exe worker)".to_string(),
                expected_rule: Some("BG_CPU_SPIKE".to_string()),
                observed_rules: vec![],
                passed: false,
                telemetry_evidence: json!({ "error": format!("failed spawning worker: {e}") }),
            };
        }
    };

    let mut sampler = pdh_sys::SystemSampler::new();
    let _ = sampler.sample(Some("framemd-service.exe")); // prime baseline delta
    let mut signals = Vec::new();
    let mut worker_peak_pct = 0.0_f64;
    let mut saw_worker_name = String::new();
    let mut spike_timestamps = Vec::new();

    for i in 1..=5 {
        std::thread::sleep(Duration::from_millis(700));
        let t_ms = i * 700;
        let s = sampler.sample(Some("framemd-service.exe"));
        if let Some((ref name, pct)) = s.top_cpu_process {
            if name.to_lowercase().contains("python") && pct > worker_peak_pct {
                worker_peak_pct = pct;
                saw_worker_name = name.clone();
            }
        }
        if (2..=4).contains(&i) {
            spike_timestamps.push(t_ms);
        }
        signals.push(TelemetrySignalWindow {
            t_offset_ms: t_ms,
            bg_cpu_proc: s.top_cpu_process,
            ram_available_mb: s.ram_available_mb,
            cpu_temp_c: s.cpu_temp_c,
            ..Default::default()
        });
    }

    let _ = child.kill();
    let _ = child.wait();

    // Synthesize frames with 3 controlled stutters aligned exactly to the worker's measured timestamps
    let mut samples = Vec::new();
    for step in 0..420 {
        let t = step * 10;
        let is_sp = spike_timestamps.iter().any(|&st| (t - st).abs() < 5);
        samples.push(RawFrameSample {
            t_offset_ms: t,
            frame_time_ms: if is_sp { 72.0 } else { 8.0 },
            gpu_busy_ms: Some(5.0),
        });
    }

    let spikes = detect_spikes("live-bg-cpu", &samples, &signals);
    let findings = analyze_session_deep(
        "live-bg-cpu",
        false,
        Some("Discrete GPU"),
        true,
        200,
        200,
        Some(115.0),
        Some(65.0),
        8192.0,
        false,
        &[],
        &spikes,
        &signals,
        &clean_cfg("live-bg-cpu"),
    );
    let observed: Vec<String> = findings.iter().map(|f| f.rule_id.clone()).collect();
    let caught_python = findings.iter().any(|f| {
        f.rule_id == "BG_CPU_SPIKE"
            && f.params
                .get("process")
                .and_then(|v| v.as_str())
                .map(|n| n.to_lowercase().contains("python"))
                .unwrap_or(false)
    });

    LiveExperimentResult {
        id: "LIVE-02".to_string(),
        name: "Real Host Induced Background CPU Load (python.exe worker)".to_string(),
        expected_rule: Some("BG_CPU_SPIKE".to_string()),
        observed_rules: observed,
        passed: caught_python && worker_peak_pct >= 6.0,
        telemetry_evidence: json!({
            "measured_worker_process": saw_worker_name,
            "measured_worker_peak_cpu_pct": round2(worker_peak_pct),
            "correlated_spikes": spikes.len(),
        }),
    }
}

fn run_live_induced_ram_delta() -> LiveExperimentResult {
    let (total_mb, avail_before) = win_sys::read_memory_mb();
    // Allocate and touch 1024 MB to verify real OS physical-memory drop measurement safely
    let alloc_mb: usize = 1024;
    let mut buf = vec![0u8; alloc_mb * 1024 * 1024];
    for chunk in buf.chunks_mut(4096) {
        chunk[0] = 0x5A;
    }
    let (_, avail_during) = win_sys::read_memory_mb();
    let drop_mb = avail_before.saturating_sub(avail_during);
    drop(buf);
    std::thread::sleep(Duration::from_millis(150));
    let (_, avail_after) = win_sys::read_memory_mb();

    // Verify sensor detected >= 700 MB real drop AND recovered after deallocation
    let sensor_verified = drop_mb >= 700 && avail_after > avail_during;
    LiveExperimentResult {
        id: "LIVE-03".to_string(),
        name: "Real Host Memory Pressure Sensor Accuracy (1024 MB Touched Allocation)".to_string(),
        expected_rule: None,
        observed_rules: vec![],
        passed: sensor_verified,
        telemetry_evidence: json!({
            "total_ram_mb": total_mb,
            "avail_before_mb": avail_before,
            "avail_during_mb": avail_during,
            "measured_drop_mb": drop_mb,
            "avail_after_free_mb": avail_after,
            "allocated_mb": alloc_mb,
        }),
    }
}

fn run_live_nvml_and_thermal_baseline() -> LiveExperimentResult {
    let nvml_mon = nvml::NvmlMonitor::try_init();
    let gpu_sample = nvml_mon.as_ref().and_then(|m| m.sample_primary());
    let mut sampler = pdh_sys::SystemSampler::new();
    std::thread::sleep(Duration::from_millis(200));
    let sys_sample = sampler.sample(None);

    let (passed, evidence) = match gpu_sample {
        Some(g) => {
            let sane = g.temp_c > 10.0
                && g.temp_c < 110.0
                && g.vram_total_mb >= 1024.0
                && g.vram_used_mb <= g.vram_total_mb;
            (
                sane,
                json!({
                    "nvml_available": true,
                    "gpu_temp_c": round2(g.temp_c),
                    "vram_used_mb": round2(g.vram_used_mb),
                    "vram_total_mb": round2(g.vram_total_mb),
                    "throttle_reasons": g.throttle_reasons,
                    "acpi_cpu_temp_c": sys_sample.cpu_temp_c,
                }),
            )
        }
        None => (
            true,
            json!({
                "nvml_available": false,
                "note": "No NVIDIA NVML device present; fallback active",
                "acpi_cpu_temp_c": sys_sample.cpu_temp_c,
            }),
        ),
    };

    LiveExperimentResult {
        id: "LIVE-04".to_string(),
        name: "Real Host NVML + ACPI Thermal Sensor Sanity Check".to_string(),
        expected_rule: None,
        observed_rules: vec![],
        passed,
        telemetry_evidence: evidence,
    }
}

/// Evaluates all 15 deterministic rules across 150 labeled scenarios (5 positive + 5 negative
/// variants per rule, including boundary, chronic, transient, Frame-Gen, and noise cases).
fn run_15_rule_confusion_matrix() -> Vec<RuleConfusionRow> {
    type RuleOutcome = (bool, Vec<String>);
    let rules: Vec<(&str, Vec<RuleOutcome>)> = vec![
        ("WRONG_GPU_IGPU", eval_rule_01()),
        ("POWER_LIMIT_BATTERY", eval_rule_02()),
        ("OVERLAY_CONFLICT", eval_rule_03()),
        ("CPU_THERMAL_THROTTLE", eval_rule_04()),
        ("THERMAL_POWER_THROTTLE", eval_rule_05()),
        ("VRAM_OVERCOMMIT", eval_rule_06()),
        ("RAM_PRESSURE", eval_rule_07()),
        ("BG_CPU_SPIKE", eval_rule_08()),
        ("CPU_BOUND_UNCAPPED", eval_rule_09()),
        ("SEVERE_FREEZE_SPIKES", eval_rule_10()),
        ("DISK_BOTTLENECK", eval_rule_11()),
        ("DPC_DRIVER_LATENCY", eval_rule_12()),
        ("SHADER_PSO_COMPILE", eval_rule_13()),
        ("SYSTEM_CONFIG_AUDIT", eval_rule_14()),
        ("DISPLAY_REFRESH_SUBOPTIMAL", eval_rule_15()),
    ];

    rules
        .into_iter()
        .map(|(rule_id, outcomes)| {
            let mut tp = 0;
            let mut fp = 0;
            let mut tn = 0;
            let mut fn_c = 0;
            for (expected, fired) in outcomes {
                let hit = fired.iter().any(|r| r == rule_id);
                match (expected, hit) {
                    (true, true) => tp += 1,
                    (false, true) => fp += 1,
                    (false, false) => tn += 1,
                    (true, false) => fn_c += 1,
                }
            }
            let prec = ratio_pct(tp, tp + fp);
            let rec = ratio_pct(tp, tp + fn_c);
            let f1 = if prec + rec > 0.0 {
                round2(2.0 * prec * rec / (prec + rec))
            } else {
                0.0
            };
            RuleConfusionRow {
                rule_id: rule_id.to_string(),
                tp,
                fp,
                tn,
                fn_count: fn_c,
                precision_pct: prec,
                recall_pct: rec,
                f1_pct: f1,
                fpr_pct: ratio_pct(fp, fp + tn),
                fnr_pct: ratio_pct(fn_c, fn_c + tp),
            }
        })
        .collect()
}

fn clean_cfg(sid: &str) -> ConfigSnapshot {
    ConfigSnapshot {
        session_id: sid.to_string(),
        power_source: "ac".to_string(),
        power_mode: Some("balanced".to_string()),
        hags_enabled: Some(true),
        game_mode: Some(true),
        vrr_enabled: Some(true),
        overlays: vec![],
        gpu_list: vec![],
    }
}

fn make_stream(n: i64, step: i64, base: f64, sp: &[i64], sp_ft: f64) -> Vec<RawFrameSample> {
    (0..n)
        .map(|i| RawFrameSample {
            t_offset_ms: i * step,
            frame_time_ms: if sp.contains(&i) { sp_ft } else { base },
            gpu_busy_ms: Some(base * 0.7),
        })
        .collect()
}

fn make_buckets(n: usize, gpu_u: f64, gpu_t: f64, vram: f64) -> Vec<FrameBucket> {
    (0..n)
        .map(|i| FrameBucket {
            session_id: "val".to_string(),
            t_offset_ms: (i as i64) * 1000,
            ft_median_ms: 8.0,
            ft_p99_ms: 11.0,
            ft_max_ms: 14.0,
            gpu_busy_ms: Some(6.0),
            cpu_util_pct: Some(45.0),
            gpu_util_pct: Some(gpu_u),
            vram_ded_mb: Some(vram),
            vram_shared_mb: Some(0.0),
            gpu_temp_c: Some(gpu_t),
            perf_limit_pct: Some(0.0),
            net_gateway_ms: None,
            net_external_ms: None,
            net_loss_pct: None,
        })
        .collect()
}

fn ids(f: Vec<framemd_core::Finding>) -> Vec<String> {
    f.into_iter().map(|x| x.rule_id).collect()
}

fn eval_rule_01() -> Vec<(bool, Vec<String>)> {
    let c = clean_cfg("r1");
    vec![
        (
            true,
            ids(analyze_session_deep(
                "r1",
                true,
                Some("iGPU"),
                true,
                144,
                144,
                Some(45.0),
                Some(30.0),
                512.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            true,
            ids(analyze_session_deep(
                "r1",
                true,
                Some("Radeon 760M"),
                true,
                200,
                200,
                Some(30.0),
                Some(18.0),
                1024.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            true,
            ids(analyze_session_deep(
                "r1",
                true,
                Some("Intel UHD"),
                true,
                60,
                60,
                Some(22.0),
                Some(15.0),
                256.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            true,
            ids(analyze_session_deep(
                "r1",
                true,
                None,
                true,
                120,
                120,
                Some(50.0),
                Some(38.0),
                512.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            true,
            ids(analyze_session_deep(
                "r1",
                true,
                Some("Vega 8"),
                true,
                165,
                165,
                Some(40.0),
                Some(28.0),
                512.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            false,
            ids(analyze_session_deep(
                "r1",
                false,
                Some("RTX 4060"),
                true,
                200,
                200,
                Some(140.0),
                Some(110.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            false,
            ids(analyze_session_deep(
                "r1",
                true,
                Some("Iris Xe"),
                false,
                60,
                60,
                Some(55.0),
                Some(42.0),
                1024.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            false,
            ids(analyze_session_deep(
                "r1",
                false,
                Some("RX 7800 XT"),
                true,
                165,
                165,
                Some(160.0),
                Some(135.0),
                16384.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            false,
            ids(analyze_session_deep(
                "r1",
                false,
                Some("Arc A770"),
                true,
                144,
                144,
                Some(110.0),
                Some(90.0),
                16384.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
        (
            false,
            ids(analyze_session_deep(
                "r1",
                false,
                None,
                false,
                60,
                60,
                Some(60.0),
                Some(55.0),
                4096.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ),
    ]
}

fn eval_rule_02() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    for mode in [
        "power_saver",
        "balanced",
        "best_performance",
        "unknown",
        "high_perf",
    ] {
        let mut c = clean_cfg("r2");
        c.power_source = "battery".to_string();
        c.power_mode = Some(mode.to_string());
        out.push((
            true,
            ids(analyze_session_deep(
                "r2",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(40.0),
                Some(25.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    for src in ["ac", "ac", "unknown", "ac", "ac"] {
        let mut c = clean_cfg("r2");
        c.power_source = src.to_string();
        out.push((
            false,
            ids(analyze_session_deep(
                "r2",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(120.0),
                Some(95.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_03() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    for n in [2usize, 3, 4, 2, 5] {
        let mut c = clean_cfg("r3");
        c.overlays = (0..n)
            .map(|i| OverlayInfo {
                process_name: format!("ov{i}.exe"),
                pid: 100 + i as u32,
                label: format!("Overlay {i}"),
            })
            .collect();
        out.push((
            true,
            ids(analyze_session_deep(
                "r3",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(100.0),
                Some(80.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    for n in [0usize, 1, 0, 1, 0] {
        let mut c = clean_cfg("r3");
        c.overlays = (0..n)
            .map(|i| OverlayInfo {
                process_name: format!("ov{i}.exe"),
                pid: 200 + i as u32,
                label: format!("Overlay {i}"),
            })
            .collect();
        out.push((
            false,
            ids(analyze_session_deep(
                "r3",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(100.0),
                Some(80.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_04() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r4");
    for &(temp, hot_ratio) in &[
        (95.0, 1.0),
        (93.0, 0.5),
        (98.5, 0.3),
        (94.0, 0.2),
        (100.0, 1.0),
    ] {
        let samples = make_stream(350, 15, 6.0, &[120, 190, 260, 310], 110.0);
        let sigs: Vec<_> = (0..30)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 175,
                cpu_temp_c: Some(if (i as f64 / 30.0) < hot_ratio {
                    temp
                } else {
                    78.0
                }),
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r4", &samples, &sigs);
        out.push((
            true,
            ids(analyze_session_deep(
                "r4",
                false,
                Some("dGPU"),
                true,
                200,
                200,
                Some(150.0),
                Some(90.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    for temp in [68.0, 82.0, 90.0, 92.4, 75.0] {
        let samples = make_stream(350, 15, 6.0, &[120, 190, 260], 65.0);
        let sigs: Vec<_> = (0..30)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 175,
                cpu_temp_c: Some(temp),
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r4", &samples, &sigs);
        out.push((
            false,
            ids(analyze_session_deep(
                "r4",
                false,
                Some("dGPU"),
                true,
                200,
                200,
                Some(150.0),
                Some(115.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_05() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r5");
    for &(gpu_t, flag) in &[
        (84.0, false),
        (86.0, true),
        (88.0, true),
        (91.0, false),
        (74.0, true),
    ] {
        let samples = make_stream(350, 15, 8.0, &[120, 190, 260], 75.0);
        let sigs: Vec<_> = (0..30)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 175,
                thermal_or_power_throttle: flag,
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r5", &samples, &sigs);
        let b = make_buckets(10, 95.0, gpu_t, 5000.0);
        out.push((
            true,
            ids(analyze_session_deep(
                "r5",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(90.0),
                Some(68.0),
                8192.0,
                false,
                &b,
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    for gpu_t in [58.0, 65.0, 72.0, 79.0, 83.5] {
        let b = make_buckets(10, 95.0, gpu_t, 5000.0);
        out.push((
            false,
            ids(analyze_session_deep(
                "r5",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(95.0),
                8192.0,
                false,
                &b,
                &[],
                &[],
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_06() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r6");
    for &(vram_mb, freeze) in &[
        (7500.0, false),
        (7800.0, false),
        (7950.0, true),
        (7100.0, true),
        (7650.0, false),
    ] {
        let b = make_buckets(12, 95.0, 71.0, vram_mb);
        let samples = if freeze {
            make_stream(300, 15, 8.0, &[120, 200, 260], 140.0)
        } else {
            make_stream(200, 15, 8.0, &[], 8.0)
        };
        let sp = detect_spikes("r6", &samples, &[]);
        out.push((
            true,
            ids(analyze_session_deep(
                "r6",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(90.0),
                Some(40.0),
                8192.0,
                false,
                &b,
                &sp,
                &[],
                &c,
            )),
        ));
    }
    for vram_mb in [2200.0, 4100.0, 5600.0, 6400.0, 6900.0] {
        let b = make_buckets(12, 92.0, 70.0, vram_mb);
        out.push((
            false,
            ids(analyze_session_deep(
                "r6",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(95.0),
                8192.0,
                false,
                &b,
                &[],
                &[],
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_07() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r7");
    for &(ram, n_sp) in &[(650u64, 0), (780, 0), (950, 3), (1050, 2), (1100, 3)] {
        let sp_idx: Vec<i64> = (0..n_sp).map(|k| 120 + k * 60).collect();
        let samples = make_stream(350, 15, 8.0, &sp_idx, 75.0);
        let sigs: Vec<_> = (0..30)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 175,
                ram_available_mb: ram,
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r7", &samples, &sigs);
        out.push((
            true,
            ids(analyze_session_deep(
                "r7",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(100.0),
                Some(70.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    for ram in [1200u64, 1800, 3200, 5400, 8192] {
        let samples = make_stream(350, 15, 8.0, &[120, 190, 260], 75.0);
        let sigs: Vec<_> = (0..30)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 175,
                ram_available_mb: ram,
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r7", &samples, &sigs);
        out.push((
            false,
            ids(analyze_session_deep(
                "r7",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(100.0),
                Some(70.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_08() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r8");
    for &(proc_n, pct) in &[
        ("chrome.exe", 12.0),
        ("WhatsApp.Root.exe", 15.0),
        ("discord.exe", 9.5),
        ("LeagueClientUx.exe", 11.0),
        ("updater.exe", 22.0),
    ] {
        let samples = make_stream(300, 15, 6.0, &[140, 210, 260], 68.0);
        let sigs = vec![
            TelemetrySignalWindow {
                t_offset_ms: 2100,
                bg_cpu_proc: Some((proc_n.to_string(), pct)),
                ..Default::default()
            },
            TelemetrySignalWindow {
                t_offset_ms: 3150,
                bg_cpu_proc: Some((proc_n.to_string(), pct)),
                ..Default::default()
            },
        ];
        let sp = detect_spikes("r8", &samples, &sigs);
        out.push((
            true,
            ids(analyze_session_deep(
                "r8",
                false,
                Some("dGPU"),
                true,
                200,
                200,
                Some(150.0),
                Some(90.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    for &(proc_n, pct) in &[
        ("chrome.exe", 2.5),
        ("discord.exe", 5.5),
        ("vgc.exe", 19.0),
        ("dwm.exe", 24.0),
        ("System", 18.0),
    ] {
        let samples = make_stream(300, 15, 6.0, &[140, 210, 260], 68.0);
        let sigs = vec![
            TelemetrySignalWindow {
                t_offset_ms: 2100,
                bg_cpu_proc: Some((proc_n.to_string(), pct)),
                ..Default::default()
            },
            TelemetrySignalWindow {
                t_offset_ms: 3150,
                bg_cpu_proc: Some((proc_n.to_string(), pct)),
                ..Default::default()
            },
        ];
        let sp = detect_spikes("r8", &samples, &sigs);
        out.push((
            false,
            ids(analyze_session_deep(
                "r8",
                false,
                Some("dGPU"),
                true,
                200,
                200,
                Some(150.0),
                Some(90.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_09() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r9");
    for &(gpu_u, fps, cpu_t) in &[
        (35.0, 220.0, 92.0),
        (45.0, 180.0, 89.0),
        (28.0, 310.0, 95.0),
        (50.0, 130.0, 88.5),
        (42.0, 165.0, 91.0),
    ] {
        let b = make_buckets(18, gpu_u, 58.0, 3000.0);
        let sigs = vec![TelemetrySignalWindow {
            t_offset_ms: 5000,
            cpu_temp_c: Some(cpu_t),
            ..Default::default()
        }];
        out.push((
            true,
            ids(analyze_session_deep(
                "r9",
                false,
                Some("dGPU"),
                true,
                200,
                200,
                Some(fps),
                Some(fps * 0.7),
                8192.0,
                false,
                &b,
                &[],
                &sigs,
                &c,
            )),
        ));
    }
    for &(gpu_u, fps, cpu_t) in &[
        (94.0, 140.0, 92.0),
        (72.0, 180.0, 91.0),
        (40.0, 85.0, 91.0),
        (42.0, 160.0, 72.0),
        (58.0, 200.0, 94.0),
    ] {
        let b = make_buckets(18, gpu_u, 70.0, 4000.0);
        let sigs = vec![TelemetrySignalWindow {
            t_offset_ms: 5000,
            cpu_temp_c: Some(cpu_t),
            ..Default::default()
        }];
        out.push((
            false,
            ids(analyze_session_deep(
                "r9",
                false,
                Some("dGPU"),
                true,
                200,
                200,
                Some(fps),
                Some(fps * 0.8),
                8192.0,
                false,
                &b,
                &[],
                &sigs,
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_10() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r10");
    for &(sp_idx, ft) in &[
        (&[100i64, 180][..], 125.0),
        (&[100, 160, 220], 180.0),
        (&[140], 380.0),
        (&[140], 650.0),
        (&[110, 210], 105.0),
    ] {
        let samples = make_stream(260, 15, 8.0, sp_idx, ft);
        let sp = detect_spikes("r10", &samples, &[]);
        out.push((
            true,
            ids(analyze_session_deep(
                "r10",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(50.0),
                8192.0,
                false,
                &[],
                &sp,
                &[],
                &c,
            )),
        ));
    }
    for &(sp_idx, ft) in &[
        (&[][..], 8.0),
        (&[100, 160, 220], 35.0),
        (&[100, 160], 65.0),
        (&[140], 150.0),
        (&[100, 180], 92.0),
    ] {
        let samples = make_stream(260, 15, 8.0, sp_idx, ft);
        let sp = detect_spikes("r10", &samples, &[]);
        out.push((
            false,
            ids(analyze_session_deep(
                "r10",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(85.0),
                8192.0,
                false,
                &[],
                &sp,
                &[],
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_11() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r11");
    for ms in [32.0, 45.0, 68.0, 95.0, 120.0] {
        let samples = make_stream(400, 20, 8.3, &[150, 220, 290, 340], 85.0);
        let sigs: Vec<_> = (0..40)
            .map(|i| {
                let t = i * 200;
                let hit = [3000i64, 4400, 5800, 6800]
                    .iter()
                    .any(|&st| (t - st).abs() <= 200);
                TelemetrySignalWindow {
                    t_offset_ms: t,
                    disk_latency_ms: if hit { ms } else { 1.5 },
                    ..Default::default()
                }
            })
            .collect();
        let sp = detect_spikes("r11", &samples, &sigs);
        out.push((
            true,
            ids(analyze_session_deep(
                "r11",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(75.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    for &(ms, n_sp) in &[(5.0, 4), (15.0, 4), (29.0, 4), (55.0, 1), (0.5, 0)] {
        let idx: Vec<i64> = (0..n_sp).map(|k| 150 + k * 60).collect();
        let samples = make_stream(400, 20, 8.3, &idx, 85.0);
        let sigs: Vec<_> = (0..40)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 200,
                disk_latency_ms: ms,
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r11", &samples, &sigs);
        out.push((
            false,
            ids(analyze_session_deep(
                "r11",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(95.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_12() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r12");
    for &(dpc, isr) in &[(2.8, 0.5), (4.2, 0.8), (0.5, 3.4), (3.5, 4.0), (6.0, 1.0)] {
        let samples = make_stream(400, 20, 8.3, &[150, 220, 290, 340], 85.0);
        let sigs: Vec<_> = (0..40)
            .map(|i| {
                let t = i * 200;
                let hit = [3000i64, 4400, 5800, 6800]
                    .iter()
                    .any(|&st| (t - st).abs() <= 200);
                TelemetrySignalWindow {
                    t_offset_ms: t,
                    dpc_pct: if hit { dpc } else { 0.2 },
                    interrupt_pct: if hit { isr } else { 0.2 },
                    ..Default::default()
                }
            })
            .collect();
        let sp = detect_spikes("r12", &samples, &sigs);
        out.push((
            true,
            ids(analyze_session_deep(
                "r12",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(75.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    for &(dpc, isr, n_sp) in &[
        (0.4, 0.4, 4),
        (1.8, 2.2, 4),
        (2.4, 2.9, 4),
        (4.5, 0.5, 1),
        (0.1, 0.1, 0),
    ] {
        let idx: Vec<i64> = (0..n_sp).map(|k| 150 + k * 60).collect();
        let samples = make_stream(400, 20, 8.3, &idx, 85.0);
        let sigs: Vec<_> = (0..40)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 200,
                dpc_pct: dpc,
                interrupt_pct: isr,
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r12", &samples, &sigs);
        out.push((
            false,
            ids(analyze_session_deep(
                "r12",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(95.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_13() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r13");
    for ft in [50.0, 68.0, 95.0, 120.0, 145.0] {
        let samples = make_stream(400, 20, 8.3, &[150, 220, 290, 340], ft);
        let sigs: Vec<_> = (0..40)
            .map(|i| {
                let t = i * 200;
                let hit = [3000i64, 4400, 5800, 6800]
                    .iter()
                    .any(|&st| (t - st).abs() <= 200);
                TelemetrySignalWindow {
                    t_offset_ms: t,
                    shader_burst_hint: hit,
                    ..Default::default()
                }
            })
            .collect();
        let sp = detect_spikes("r13", &samples, &sigs);
        out.push((
            true,
            ids(analyze_session_deep(
                "r13",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(75.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    for &(ft, hint, throttled, spill) in &[
        (35.0, true, false, 0.0),
        (75.0, false, false, 0.0),
        (75.0, true, true, 0.0),
        (75.0, true, false, 400.0),
        (28.0, true, false, 0.0),
    ] {
        let samples = make_stream(400, 20, 8.3, &[150, 220, 290, 340], ft);
        let sigs: Vec<_> = (0..40)
            .map(|i| TelemetrySignalWindow {
                t_offset_ms: i * 200,
                shader_burst_hint: hint,
                thermal_or_power_throttle: throttled,
                vram_spill_mb: spill,
                ..Default::default()
            })
            .collect();
        let sp = detect_spikes("r13", &samples, &sigs);
        out.push((
            false,
            ids(analyze_session_deep(
                "r13",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(110.0),
                Some(85.0),
                8192.0,
                false,
                &[],
                &sp,
                &sigs,
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_14() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    for &(hags, gm) in &[
        (Some(false), Some(true)),
        (Some(true), Some(false)),
        (Some(false), Some(false)),
        (Some(false), None),
        (None, Some(false)),
    ] {
        let mut c = clean_cfg("r14");
        c.hags_enabled = hags;
        c.game_mode = gm;
        out.push((
            true,
            ids(analyze_session_deep(
                "r14",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(120.0),
                Some(100.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    for &(hags, gm) in &[
        (Some(true), Some(true)),
        (None, Some(true)),
        (Some(true), None),
        (None, None),
        (Some(true), Some(true)),
    ] {
        let mut c = clean_cfg("r14");
        c.hags_enabled = hags;
        c.game_mode = gm;
        out.push((
            false,
            ids(analyze_session_deep(
                "r14",
                false,
                Some("dGPU"),
                true,
                144,
                144,
                Some(120.0),
                Some(100.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    out
}

fn eval_rule_15() -> Vec<(bool, Vec<String>)> {
    let mut out = Vec::new();
    let c = clean_cfg("r15");
    for &(cur, max_hz) in &[
        (60u32, 144u32),
        (60, 200),
        (60, 240),
        (120, 165),
        (144, 240),
    ] {
        out.push((
            true,
            ids(analyze_session_deep(
                "r15",
                false,
                Some("dGPU"),
                true,
                cur,
                max_hz,
                Some(120.0),
                Some(100.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    for &(cur, max_hz) in &[(200u32, 200u32), (144, 144), (196, 200), (60, 60), (75, 75)] {
        out.push((
            false,
            ids(analyze_session_deep(
                "r15",
                false,
                Some("dGPU"),
                true,
                cur,
                max_hz,
                Some(120.0),
                Some(100.0),
                8192.0,
                false,
                &[],
                &[],
                &[],
                &c,
            )),
        ));
    }
    out
}

/// Parses an Intel PresentMon v2.6.0 CSV capture file using FrameMD's exact parser,
/// swapchain selector, Frame-Gen coalescer, and metric formulas for cross-validation.
pub fn verify_presentmon_csv_file(
    csv_path: &Path,
    target_exe: Option<&str>,
) -> Result<serde_json::Value, String> {
    let f = std::fs::File::open(csv_path).map_err(|e| format!("Failed opening CSV: {e}"))?;
    let reader = BufReader::new(f);
    let mut header_map: Option<HashMap<String, usize>> = None;
    let mut by_app_sc: HashMap<(String, String), Vec<RawFrameSample>> = HashMap::new();
    let mut total_rows = 0usize;

    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = trimmed.split(',').map(|s| s.trim()).collect();
        if header_map.is_none() {
            if cols.contains(&"Application") {
                let mut m = HashMap::with_capacity(cols.len());
                for (i, c) in cols.iter().enumerate() {
                    m.insert((*c).to_string(), i);
                }
                header_map = Some(m);
            }
            continue;
        }
        if let Some(ref map) = header_map {
            if let Some(s) = sidecar::parse_presentmon_row(map, &cols) {
                if let Some(target) = target_exe {
                    if !s.application.eq_ignore_ascii_case(target) {
                        continue;
                    }
                }
                total_rows += 1;
                by_app_sc
                    .entry((s.application.clone(), s.swap_chain.clone()))
                    .or_default()
                    .push(RawFrameSample {
                        t_offset_ms: s.time_in_ms.round() as i64,
                        frame_time_ms: s.frame_time_ms,
                        gpu_busy_ms: s.gpu_busy_ms,
                    });
            }
        }
    }

    let ((selected_app, selected_sc), samples) = by_app_sc
        .into_iter()
        .max_by_key(|(_, v)| v.len())
        .ok_or_else(|| "No valid PresentMon frame samples found in CSV".to_string())?;

    let fts: Vec<f64> = samples.iter().map(|s| s.frame_time_ms).collect();
    let avg_ft = (fts.iter().sum::<f64>() / fts.len() as f64).max(0.1);
    let p99_ft = percentile_f64(&fts, 0.99).max(0.1);
    let p999_ft = percentile_f64(&fts, 0.999).max(0.1);
    let (coalesced, fg_detected) = coalesce_frame_gen_samples(&samples);
    let spikes = detect_spikes("csv-verify", &samples, &[]);

    Ok(json!({
        "total_parsed_rows": total_rows,
        "selected_application": selected_app,
        "selected_swap_chain": selected_sc,
        "selected_frames": samples.len(),
        "coalesced_frames": coalesced.len(),
        "frame_gen_detected": fg_detected,
        "avg_frame_time_ms": round2(avg_ft),
        "avg_fps": round2(1000.0 / avg_ft),
        "p99_fps": round2(1000.0 / p99_ft),
        "p999_fps": round2(1000.0 / p999_ft),
        "stutter_count": spikes.len(),
    }))
}

/// Builds a strictly PII-free diagnostic JSON bundle for external testers (no username,
/// no computer name, no file paths).
pub fn build_pii_free_diagnostic_bundle() -> serde_json::Value {
    let hw = hw_profile::collect_hardware_profile();
    let health = config_audit::collect_system_health();
    let etw_permitted = win_sys::is_etw_permitted();
    let elevated = sidecar::is_elevated();
    let pm_verified = sidecar::verify_presentmon_binary().is_ok();
    let gpu_mon = crate::gpu_telemetry::GpuTelemetryMonitor::new();
    let nvml_active = gpu_mon.is_nvml_active();
    let gpu_backend = gpu_mon.backend_name();

    json!({
        "bundle_schema": 1,
        "framemd_version": env!("CARGO_PKG_VERSION"),
        "pii_scrubbed": true,
        "privilege": {
            "elevated": elevated,
            "etw_permitted": etw_permitted,
            "presentmon_version": sidecar::PRESENTMON_VERSION,
            "presentmon_sha256_verified": pm_verified,
            "nvml_active": nvml_active,
            "gpu_telemetry_backend": gpu_backend,
        },
        "hardware": {
            "os_caption": hw.os_caption,
            "os_build": hw.os_build,
            "cpu_name": hw.cpu_name,
            "cpu_cores": hw.cpu_cores,
            "cpu_threads": hw.cpu_threads,
            "ram_total_gb": hw.ram_total_gb,
            "display_resolution": format!("{}x{}", hw.display_width, hw.display_height),
            "display_refresh_hz": hw.display_refresh_hz,
            "display_max_refresh_hz": hw.display_max_refresh_hz,
            "gpu_adapters": health.gpu_adapters.iter().map(|g| json!({
                "name": g.name,
                "dedicated_vram_mb": g.dedicated_vram_mb,
                "is_discrete": g.is_discrete,
                "is_software": g.is_software,
            })).collect::<Vec<_>>(),
        },
        "system_config": {
            "power_source": health.power_source,
            "power_scheme": hw.power_scheme_name,
            "hags_enabled": health.hags_enabled,
            "game_mode_enabled": health.game_mode_enabled,
            "overlay_count": health.overlays.len(),
            "anticheat_services_present": pdh_sys::detect_anticheat_present(),
        },
        "canonical_thresholds": framemd_core::canonical_config(),
    })
}

fn ratio_pct(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        round2((num as f64 / den as f64) * 100.0)
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
