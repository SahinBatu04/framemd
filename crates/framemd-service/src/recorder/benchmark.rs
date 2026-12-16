use super::capture::round2;
use chrono::Utc;
use framemd_core::{
    ConfigSnapshot, Finding, FrameBucket, FrameMdDb, SessionReport, SessionSummary, SpikeEvent,
};
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

/// Builds an in-memory 12,000-point stress-test dataset for chart smoothness verification.
pub fn build_in_memory_stress_preview(points: usize) -> SessionReport {
    let count = points.clamp(1_000, 30_000);
    let sid = "stress-preview-12k".to_string();
    let mut buckets = Vec::with_capacity(count);
    let mut spikes = Vec::new();
    let mut spike_id_seq = 1_i64;

    for i in 0..count {
        let t_ms = (i as i64) * 300;
        let wave = ((i as f64) * 0.045).sin() * 1.4 + ((i as f64) * 0.17).cos() * 0.6;
        let is_vram_spike = i == 1840 || i == 4210 || i == 7650 || i == 10420;
        let is_bg_spike = i == 2950 || i == 6110 || i == 9300;
        let base_ft = 8.4 + wave;
        let max_ft = if is_vram_spike {
            68.0 + (i % 19) as f64
        } else if is_bg_spike {
            46.0 + (i % 11) as f64
        } else {
            base_ft + 2.2
        };

        buckets.push(FrameBucket {
            session_id: sid.clone(),
            t_offset_ms: t_ms,
            ft_median_ms: round2(base_ft),
            ft_p99_ms: round2(base_ft + 1.8),
            ft_max_ms: round2(max_ft),
            gpu_busy_ms: Some(round2(base_ft * 0.72)),
            cpu_util_pct: Some(if is_bg_spike { 88.0 } else { 36.0 }),
            gpu_util_pct: Some(84.0),
            vram_ded_mb: Some(if is_vram_spike { 7940.0 } else { 5420.0 }),
            vram_shared_mb: Some(if is_vram_spike { 920.0 } else { 85.0 }),
            gpu_temp_c: Some(71.0),
            perf_limit_pct: Some(0.0),
            net_gateway_ms: Some(1.6),
            net_external_ms: Some(24.0),
            net_loss_pct: Some(0.0),
        });

        if is_vram_spike || is_bg_spike {
            spikes.push(SpikeEvent {
                id: spike_id_seq,
                session_id: sid.clone(),
                t_offset_ms: t_ms,
                frame_time_ms: round2(max_ft),
                baseline_ms: round2(base_ft),
                severity: if max_ft > 65.0 { "major" } else { "minor" }.to_string(),
                cause_tags: vec![if is_vram_spike {
                    "vram_spill".to_string()
                } else {
                    "bg_cpu:updater.exe".to_string()
                }],
                evidence: json!({
                    "stress_preview": true,
                    "vram_spill_mb": if is_vram_spike { 920.0 } else { 85.0 },
                }),
            });
            spike_id_seq += 1;
        }
    }

    let vram_ids: Vec<i64> = spikes
        .iter()
        .filter(|s| s.cause_tags.iter().any(|t| t == "vram_spill"))
        .map(|s| s.id)
        .collect();
    let bg_ids: Vec<i64> = spikes
        .iter()
        .filter(|s| s.cause_tags.iter().any(|t| t.starts_with("bg_cpu:")))
        .map(|s| s.id)
        .collect();

    let findings = vec![
        Finding {
            id: 1,
            session_id: sid.clone(),
            rule_id: "VRAM_OVERCOMMIT".to_string(),
            category: "hardware".to_string(),
            severity: "warning".to_string(),
            confidence: "high".to_string(),
            affected_spikes: vram_ids.len() as i64,
            lift_score: Some(6.4),
            title_key: "finding.vram_overcommit.title".to_string(),
            params: json!({ "count": vram_ids.len() }),
            remedy_key: "finding.vram_overcommit.remedy".to_string(),
            spike_ids: vram_ids,
        },
        Finding {
            id: 2,
            session_id: sid.clone(),
            rule_id: "BG_CPU_SPIKE".to_string(),
            category: "background".to_string(),
            severity: "warning".to_string(),
            confidence: "high".to_string(),
            affected_spikes: bg_ids.len() as i64,
            lift_score: Some(4.8),
            title_key: "finding.bg_cpu_spike.title".to_string(),
            params: json!({ "count": bg_ids.len(), "process": "updater.exe" }),
            remedy_key: "finding.bg_cpu_spike.remedy".to_string(),
            spike_ids: bg_ids,
        },
    ];

    SessionReport {
        session: SessionSummary {
            id: sid.clone(),
            exe_name: "stress-benchmark-12k".to_string(),
            game_title: Some("12,000-Point Chart Stress Benchmark".to_string()),
            started_at: Utc::now().timestamp_millis(),
            ended_at: Some(Utc::now().timestamp_millis()),
            duration_ms: Some((count as i64) * 300),
            gpu_name: Some("Discrete GPU".to_string()),
            is_igpu_warning: false,
            avg_fps: Some(119.0),
            p99_fps: Some(92.4),
            p999_fps: Some(14.7),
            stutter_count: spikes.len() as i64,
            self_cpu_pct: Some(0.31),
            self_ram_mb: Some(26.4),
        },
        frame_buckets: buckets,
        spike_events: spikes,
        findings,
        config_snapshot: Some(ConfigSnapshot {
            session_id: sid,
            power_source: "ac".to_string(),
            power_mode: Some("best_performance".to_string()),
            hags_enabled: Some(true),
            game_mode: Some(true),
            vrr_enabled: Some(true),
            overlays: vec![],
            gpu_list: vec![],
        }),
        bottleneck: None,
        bookmarks: vec![],
        network_summary: None,
    }
}

pub fn run_10k_benchmark(db_override: Option<PathBuf>) -> Result<serde_json::Value, String> {
    let temp_path =
        db_override.unwrap_or_else(|| std::env::temp_dir().join("framemd_12k_benchmark.db"));
    let mut report = build_in_memory_stress_preview(12_000);
    let config = report
        .config_snapshot
        .take()
        .ok_or_else(|| "Benchmark config snapshot missing".to_string())?;

    let t0 = Instant::now();
    let mut db = FrameMdDb::open(&temp_path).map_err(|e| e.to_string())?;
    db.save_full_session(
        &report.session,
        &report.frame_buckets,
        &mut report.spike_events,
        &mut report.findings,
        &config,
    )
    .map_err(|e| e.to_string())?;
    let write_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let loaded = db
        .get_session_report(&report.session.id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Benchmark session missing".to_string())?;
    let read_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let _ = std::fs::remove_file(&temp_path);
    Ok(json!({
        "points": loaded.frame_buckets.len(),
        "spikes": loaded.spike_events.len(),
        "write_ms": round2(write_ms),
        "read_ms": round2(read_ms),
    }))
}
