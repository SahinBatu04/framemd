use crate::models::{Finding, FrameBucket, SessionReport, SessionSummary};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricDelta {
    pub key: String,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub delta: Option<f64>,
    pub delta_pct: Option<f64>,
    /// `Some(true)` = improvement, `Some(false)` = regression, `None` = neutral/unavailable.
    pub improved: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FindingDiffItem {
    pub rule_id: String,
    pub severity: String,
    pub title_key: String,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlaySamplePoint {
    pub progress_pct: f64,
    pub before_fps: Option<f64>,
    pub after_fps: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionComparison {
    pub before: SessionSummary,
    pub after: SessionSummary,
    pub same_game: bool,
    pub before_score: i32,
    pub after_score: i32,
    pub score_delta: i32,
    /// `"improved"` | `"regressed"` | `"mixed"` | `"neutral"`
    pub verdict: String,
    pub metrics: Vec<MetricDelta>,
    pub resolved_findings: Vec<FindingDiffItem>,
    pub new_findings: Vec<FindingDiffItem>,
    pub persisting_findings: Vec<FindingDiffItem>,
    pub overlay_points: Vec<OverlaySamplePoint>,
}

/// Computes the canonical 12–100 smoothness score for a `SessionReport`.
pub fn compute_session_smoothness_score(rep: &SessionReport) -> i32 {
    let mut score = 100i32;
    let avg = rep.session.avg_fps.unwrap_or(60.0);
    let low = rep.session.p99_fps.unwrap_or(avg);
    if avg < 30.0 {
        score -= 35;
    } else if avg < 55.0 {
        score -= 18;
    }
    if avg > 0.0 && low / avg < 0.5 {
        score -= 18;
    } else if avg > 0.0 && low / avg < 0.75 {
        score -= 8;
    }
    score -= (rep.session.stutter_count * 4).min(30) as i32;
    if rep.session.is_igpu_warning {
        score -= 40;
    }
    if rep.findings.iter().any(|f| f.severity == "critical") {
        score -= 20;
    }
    if rep.findings.iter().any(|f| f.severity == "warning") {
        score -= 6;
    }
    score.clamp(12, 100)
}

/// Compares a baseline ("Before") session against a candidate ("After") session across FPS,
/// percentiles, stutters, freezes, thermals, VRAM, RAM, findings diff, and normalized FPS curves.
pub fn compare_session_reports(before: &SessionReport, after: &SessionReport) -> SessionComparison {
    let same_game = before
        .session
        .exe_name
        .eq_ignore_ascii_case(&after.session.exe_name);
    let before_score = compute_session_smoothness_score(before);
    let after_score = compute_session_smoothness_score(after);
    let score_delta = after_score - before_score;

    let b_bn = before.bottleneck.as_ref();
    let a_bn = after.bottleneck.as_ref();

    let b_freezes = b_bn.map(|b| b.freeze_count as f64).unwrap_or_else(|| {
        before
            .spike_events
            .iter()
            .filter(|s| s.severity == "freeze")
            .count() as f64
    });
    let a_freezes = a_bn.map(|b| b.freeze_count as f64).unwrap_or_else(|| {
        after
            .spike_events
            .iter()
            .filter(|s| s.severity == "freeze")
            .count() as f64
    });

    let b_max_freeze = b_bn.map(|b| b.max_freeze_ms).unwrap_or_else(|| {
        before
            .spike_events
            .iter()
            .map(|s| s.frame_time_ms)
            .fold(0.0_f64, f64::max)
    });
    let a_max_freeze = a_bn.map(|b| b.max_freeze_ms).unwrap_or_else(|| {
        after
            .spike_events
            .iter()
            .map(|s| s.frame_time_ms)
            .fold(0.0_f64, f64::max)
    });

    let metrics = vec![
        build_delta(
            "avg_fps",
            before.session.avg_fps,
            after.session.avg_fps,
            true,
            1.5,
        ),
        build_delta(
            "p99_fps",
            before.session.p99_fps,
            after.session.p99_fps,
            true,
            1.5,
        ),
        build_delta(
            "p999_fps",
            before.session.p999_fps,
            after.session.p999_fps,
            true,
            1.5,
        ),
        build_delta(
            "stutter_count",
            Some(before.session.stutter_count as f64),
            Some(after.session.stutter_count as f64),
            false,
            1.0,
        ),
        build_delta("freeze_count", Some(b_freezes), Some(a_freezes), false, 1.0),
        build_delta(
            "max_freeze_ms",
            if b_max_freeze > 0.0 {
                Some(b_max_freeze)
            } else {
                None
            },
            if a_max_freeze > 0.0 {
                Some(a_max_freeze)
            } else {
                None
            },
            false,
            15.0,
        ),
        build_delta(
            "cpu_temp_peak_c",
            b_bn.and_then(|b| b.cpu_temp_peak_c),
            a_bn.and_then(|a| a.cpu_temp_peak_c),
            false,
            2.0,
        ),
        build_delta(
            "gpu_temp_peak_c",
            b_bn.and_then(|b| b.gpu_temp_peak_c),
            a_bn.and_then(|a| a.gpu_temp_peak_c),
            false,
            2.0,
        ),
        build_delta(
            "vram_peak_pct",
            b_bn.and_then(|b| b.vram_peak_pct),
            a_bn.and_then(|a| a.vram_peak_pct),
            false,
            3.0,
        ),
        build_delta(
            "min_free_ram_mb",
            b_bn.and_then(|b| b.min_free_ram_mb).map(|v| v as f64),
            a_bn.and_then(|a| a.min_free_ram_mb).map(|v| v as f64),
            true,
            200.0,
        ),
    ];

    let (resolved_findings, new_findings, persisting_findings) =
        diff_findings(&before.findings, &after.findings);

    let verdict = classify_verdict(score_delta, &metrics, &resolved_findings, &new_findings);
    let overlay_points = build_normalized_overlay(&before.frame_buckets, &after.frame_buckets, 80);

    SessionComparison {
        before: before.session.clone(),
        after: after.session.clone(),
        same_game,
        before_score,
        after_score,
        score_delta,
        verdict: verdict.to_string(),
        metrics,
        resolved_findings,
        new_findings,
        persisting_findings,
        overlay_points,
    }
}

fn build_delta(
    key: &str,
    before: Option<f64>,
    after: Option<f64>,
    higher_is_better: bool,
    neutral_band: f64,
) -> MetricDelta {
    match (before, after) {
        (Some(b), Some(a)) => {
            let delta = round2(a - b);
            let delta_pct = if b.abs() > 0.01 {
                Some(round1(((a - b) / b.abs()) * 100.0))
            } else {
                None
            };
            let improved = if (a - b).abs() < neutral_band {
                None
            } else if higher_is_better {
                Some(a > b)
            } else {
                Some(a < b)
            };
            MetricDelta {
                key: key.to_string(),
                before: Some(round2(b)),
                after: Some(round2(a)),
                delta: Some(delta),
                delta_pct,
                improved,
            }
        }
        _ => MetricDelta {
            key: key.to_string(),
            before: before.map(round2),
            after: after.map(round2),
            delta: None,
            delta_pct: None,
            improved: None,
        },
    }
}

fn diff_findings(
    before: &[Finding],
    after: &[Finding],
) -> (
    Vec<FindingDiffItem>,
    Vec<FindingDiffItem>,
    Vec<FindingDiffItem>,
) {
    let before_keys: HashSet<String> = before.iter().map(finding_identity).collect();
    let after_keys: HashSet<String> = after.iter().map(finding_identity).collect();

    let resolved = before
        .iter()
        .filter(|f| !after_keys.contains(&finding_identity(f)))
        .map(to_diff_item)
        .collect();
    let new_items = after
        .iter()
        .filter(|f| !before_keys.contains(&finding_identity(f)))
        .map(to_diff_item)
        .collect();
    let persisting = after
        .iter()
        .filter(|f| before_keys.contains(&finding_identity(f)))
        .map(to_diff_item)
        .collect();

    (resolved, new_items, persisting)
}

fn finding_identity(f: &Finding) -> String {
    if f.rule_id == "BG_CPU_SPIKE" {
        let proc_n = f
            .params
            .get("process")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_lowercase();
        format!("{}:{proc_n}", f.rule_id)
    } else {
        f.rule_id.clone()
    }
}

fn to_diff_item(f: &Finding) -> FindingDiffItem {
    FindingDiffItem {
        rule_id: f.rule_id.clone(),
        severity: f.severity.clone(),
        title_key: f.title_key.clone(),
        params: f.params.clone(),
    }
}

fn classify_verdict(
    score_delta: i32,
    metrics: &[MetricDelta],
    resolved: &[FindingDiffItem],
    new_items: &[FindingDiffItem],
) -> &'static str {
    let core_keys = ["avg_fps", "p99_fps", "stutter_count", "freeze_count"];
    let mut wins = 0i32;
    let mut losses = 0i32;

    for m in metrics {
        if core_keys.contains(&m.key.as_str()) {
            match m.improved {
                Some(true) => wins += 1,
                Some(false) => losses += 1,
                None => {}
            }
        }
    }
    if score_delta >= 4 {
        wins += 1;
    } else if score_delta <= -4 {
        losses += 1;
    }
    if resolved.len() > new_items.len() {
        wins += 1;
    } else if new_items.len() > resolved.len() {
        losses += 1;
    }

    match (wins, losses) {
        (w, 0) if w > 0 => "improved",
        (0, l) if l > 0 => "regressed",
        (w, l) if w >= l + 2 => "improved",
        (w, l) if l >= w + 2 => "regressed",
        (w, l) if w > 0 && l > 0 => "mixed",
        _ => "neutral",
    }
}

fn build_normalized_overlay(
    before: &[FrameBucket],
    after: &[FrameBucket],
    samples: usize,
) -> Vec<OverlaySamplePoint> {
    if before.is_empty() && after.is_empty() {
        return Vec::new();
    }
    let count = samples.clamp(10, 120);
    (0..count)
        .map(|i| {
            let frac = if count <= 1 {
                0.0
            } else {
                (i as f64) / ((count - 1) as f64)
            };
            OverlaySamplePoint {
                progress_pct: round1(frac * 100.0),
                before_fps: sample_bucket_fps(before, frac),
                after_fps: sample_bucket_fps(after, frac),
            }
        })
        .collect()
}

fn sample_bucket_fps(buckets: &[FrameBucket], frac: f64) -> Option<f64> {
    if buckets.is_empty() {
        return None;
    }
    let idx = (((buckets.len() - 1) as f64) * frac.clamp(0.0, 1.0)).round() as usize;
    let ft = buckets.get(idx)?.ft_median_ms;
    if ft > 0.1 && ft.is_finite() {
        Some(round1(1000.0 / ft))
    } else {
        None
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BottleneckProfile, SpikeEvent};
    use serde_json::json;

    #[allow(clippy::too_many_arguments)]
    fn sample_report(
        id: &str,
        exe: &str,
        avg_fps: f64,
        p99_fps: f64,
        stutters: i64,
        bucket_count: usize,
        findings: Vec<Finding>,
        cpu_temp: f64,
        vram_pct: f64,
    ) -> SessionReport {
        let med_ft = 1000.0 / avg_fps.max(1.0);
        let buckets = (0..bucket_count)
            .map(|i| FrameBucket {
                session_id: id.to_string(),
                t_offset_ms: (i as i64) * 1000,
                ft_median_ms: med_ft,
                ft_p99_ms: med_ft * 1.2,
                ft_max_ms: med_ft * 1.5,
                gpu_busy_ms: Some(med_ft * 0.8),
                cpu_util_pct: Some(50.0),
                gpu_util_pct: Some(90.0),
                vram_ded_mb: Some(8192.0 * vram_pct / 100.0),
                vram_shared_mb: Some(0.0),
                gpu_temp_c: Some(72.0),
                perf_limit_pct: Some(0.0),
                net_gateway_ms: None,
                net_external_ms: None,
                net_loss_pct: None,
            })
            .collect();
        let spikes = (0..stutters)
            .map(|i| SpikeEvent {
                id: i + 1,
                session_id: id.to_string(),
                t_offset_ms: i * 1000,
                frame_time_ms: 130.0,
                baseline_ms: med_ft,
                severity: "freeze".to_string(),
                cause_tags: vec![],
                evidence: json!({}),
            })
            .collect();
        SessionReport {
            session: SessionSummary {
                id: id.to_string(),
                exe_name: exe.to_string(),
                game_title: Some("Sample Game".to_string()),
                started_at: 1000,
                ended_at: Some(61_000),
                duration_ms: Some(60_000),
                gpu_name: Some("RTX 4060".to_string()),
                is_igpu_warning: false,
                avg_fps: Some(avg_fps),
                p99_fps: Some(p99_fps),
                p999_fps: Some(p99_fps * 0.75),
                stutter_count: stutters,
                self_cpu_pct: Some(0.3),
                self_ram_mb: Some(25.0),
            },
            frame_buckets: buckets,
            spike_events: spikes,
            findings,
            config_snapshot: None,
            bottleneck: Some(BottleneckProfile {
                bound_type: "gpu_bound".to_string(),
                cpu_util_avg: 50.0,
                cpu_util_peak: 70.0,
                cpu_temp_peak_c: Some(cpu_temp),
                gpu_util_avg: 90.0,
                gpu_util_peak: 98.0,
                gpu_temp_peak_c: Some(72.0),
                gpu_busy_ms_avg: Some(med_ft * 0.8),
                vram_peak_mb: Some(8192.0 * vram_pct / 100.0),
                vram_total_mb: 8192.0,
                vram_peak_pct: Some(vram_pct),
                min_free_ram_mb: Some(3200),
                pacing_consistency_pct: (p99_fps / avg_fps) * 100.0,
                frame_gen_detected: false,
                freeze_count: stutters as usize,
                max_freeze_ms: if stutters > 0 { 130.0 } else { 0.0 },
                top_background_apps: vec![],
            }),
            bookmarks: vec![],
            network_summary: None,
        }
    }

    fn make_finding(rule_id: &str, sev: &str) -> Finding {
        Finding {
            id: 1,
            session_id: "s".to_string(),
            rule_id: rule_id.to_string(),
            category: "hardware".to_string(),
            severity: sev.to_string(),
            confidence: "high".to_string(),
            affected_spikes: 4,
            lift_score: None,
            title_key: format!("finding.{rule_id}.title"),
            params: json!({}),
            remedy_key: format!("finding.{rule_id}.remedy"),
            spike_ids: vec![],
        }
    }

    #[test]
    fn comparison_detects_clear_improvement_and_resolved_findings() {
        let before = sample_report(
            "s-before",
            "game.exe",
            95.0,
            48.0,
            8,
            60,
            vec![make_finding("VRAM_OVERCOMMIT", "critical")],
            95.0,
            94.0,
        );
        let after = sample_report(
            "s-after",
            "game.exe",
            122.0,
            96.0,
            1,
            120,
            vec![],
            84.0,
            76.0,
        );
        let cmp = compare_session_reports(&before, &after);
        assert!(cmp.same_game);
        assert_eq!(cmp.verdict, "improved");
        assert!(cmp.score_delta > 20);
        assert_eq!(cmp.resolved_findings.len(), 1);
        assert_eq!(cmp.resolved_findings[0].rule_id, "VRAM_OVERCOMMIT");
        assert!(cmp.new_findings.is_empty());
        assert_eq!(cmp.overlay_points.len(), 80);

        let avg = cmp.metrics.iter().find(|m| m.key == "avg_fps").unwrap();
        assert_eq!(avg.delta, Some(27.0));
        assert_eq!(avg.improved, Some(true));
    }

    #[test]
    fn comparison_detects_regression_and_new_findings() {
        let before = sample_report("b", "game.exe", 140.0, 115.0, 0, 50, vec![], 78.0, 68.0);
        let after = sample_report(
            "a",
            "game.exe",
            92.0,
            44.0,
            7,
            50,
            vec![make_finding("CPU_THERMAL_THROTTLE", "critical")],
            98.0,
            70.0,
        );
        let cmp = compare_session_reports(&before, &after);
        assert_eq!(cmp.verdict, "regressed");
        assert!(cmp.score_delta < -20);
        assert_eq!(cmp.new_findings.len(), 1);
        assert_eq!(cmp.new_findings[0].rule_id, "CPU_THERMAL_THROTTLE");
    }

    #[test]
    fn comparison_handles_identical_sessions_as_neutral() {
        let s1 = sample_report("s1", "game.exe", 120.0, 95.0, 1, 40, vec![], 80.0, 72.0);
        let s2 = sample_report("s2", "game.exe", 120.5, 95.2, 1, 40, vec![], 80.5, 72.5);
        let cmp = compare_session_reports(&s1, &s2);
        assert_eq!(cmp.verdict, "neutral");
        assert_eq!(cmp.score_delta, 0);
    }
}
