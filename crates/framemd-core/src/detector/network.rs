use super::spikes::median_f64;
use crate::models::{Finding, FrameBucket, NetworkSummary, SpikeEvent, UserBookmark};
use crate::thresholds::{
    BOOKMARK_ANALYSIS_WINDOW_MS, NET_ISP_EXTERNAL_ABS_MS, NET_ISP_EXTERNAL_DELTA_MS,
    NET_ISP_GATEWAY_CLEAN_MAX_MS, NET_MIN_BAD_SAMPLES, NET_PACKET_LOSS_WARN_PCT,
    NET_WIFI_GATEWAY_SPIKE_MS, NET_WIFI_JITTER_WARN_MS,
};
use serde_json::json;

/// Summarizes passive dual-target ICMP network samples stored on `frame_buckets`.
pub fn build_network_summary(buckets: &[FrameBucket], probe_host: &str) -> Option<NetworkSummary> {
    let gw_vals: Vec<f64> = buckets
        .iter()
        .filter_map(|b| b.net_gateway_ms)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    let ext_vals: Vec<f64> = buckets
        .iter()
        .filter_map(|b| b.net_external_ms)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    let loss_vals: Vec<f64> = buckets
        .iter()
        .filter_map(|b| b.net_loss_pct)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();

    let samples_count = gw_vals.len().max(ext_vals.len()).max(loss_vals.len());
    if samples_count == 0 {
        return None;
    }

    let packet_loss_pct = if loss_vals.is_empty() {
        0.0
    } else {
        round1(loss_vals.iter().sum::<f64>() / loss_vals.len() as f64)
    };

    Some(NetworkSummary {
        probe_host: probe_host.to_string(),
        gateway_avg_ms: mean_opt(&gw_vals),
        gateway_peak_ms: max_opt(&gw_vals),
        gateway_jitter_ms: jitter_opt(&gw_vals),
        external_avg_ms: mean_opt(&ext_vals),
        external_peak_ms: max_opt(&ext_vals),
        external_jitter_ms: jitter_opt(&ext_vals),
        packet_loss_pct,
        samples_count,
    })
}

/// Evaluates Rules 16 (`NETWORK_WIFI_JITTER`) and 17 (`NETWORK_ISP_LAG`) cleanly from
/// dual-target passive ICMP samples inside `frame_buckets`.
pub fn analyze_network_rules(session_id: &str, buckets: &[FrameBucket]) -> Vec<Finding> {
    let mut findings = Vec::new();
    let Some(summary) = build_network_summary(buckets, "1.1.1.1") else {
        return findings;
    };

    let gw_vals: Vec<f64> = buckets
        .iter()
        .filter_map(|b| b.net_gateway_ms)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    let ext_vals: Vec<f64> = buckets
        .iter()
        .filter_map(|b| b.net_external_ms)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();

    let gw_spike_count = gw_vals
        .iter()
        .filter(|&&ms| ms >= NET_WIFI_GATEWAY_SPIKE_MS)
        .count();
    let gw_jitter = summary.gateway_jitter_ms.unwrap_or(0.0);
    let gw_peak = summary.gateway_peak_ms.unwrap_or(0.0);
    let gw_avg = summary.gateway_avg_ms.unwrap_or(0.0);

    // Rule 16: NETWORK_WIFI_JITTER (home Wi-Fi / local router latency or jitter)
    let wifi_bad = gw_spike_count >= NET_MIN_BAD_SAMPLES
        || gw_jitter >= NET_WIFI_JITTER_WARN_MS
        || (summary.packet_loss_pct >= NET_PACKET_LOSS_WARN_PCT
            && gw_peak >= NET_ISP_GATEWAY_CLEAN_MAX_MS);

    if wifi_bad {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "NETWORK_WIFI_JITTER".to_string(),
            category: "network".to_string(),
            severity: if gw_peak >= 45.0 || summary.packet_loss_pct >= 5.0 {
                "critical"
            } else {
                "warning"
            }
            .to_string(),
            confidence: "high".to_string(),
            affected_spikes: gw_spike_count as i64,
            lift_score: None,
            title_key: "finding.network_wifi.title".to_string(),
            params: json!({
                "gw_avg_ms": format!("{gw_avg:.1}"),
                "gw_peak_ms": format!("{gw_peak:.1}"),
                "gw_jitter_ms": format!("{gw_jitter:.1}"),
                "loss_pct": format!("{:.1}", summary.packet_loss_pct),
            }),
            remedy_key: "finding.network_wifi.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    // Rule 17: NETWORK_ISP_LAG (local gateway clean while external host spikes or drops packets)
    let ext_med = if ext_vals.is_empty() {
        0.0
    } else {
        median_f64(&ext_vals)
    };
    let ext_spike_thresh = (ext_med + NET_ISP_EXTERNAL_DELTA_MS).min(NET_ISP_EXTERNAL_ABS_MS);
    let isp_spike_count = buckets
        .iter()
        .filter(|b| {
            let gw_clean = b
                .net_gateway_ms
                .map(|g| g < NET_ISP_GATEWAY_CLEAN_MAX_MS)
                .unwrap_or(true);
            let ext_bad = b
                .net_external_ms
                .map(|e| e >= ext_spike_thresh && e >= ext_med + 25.0)
                .unwrap_or(false);
            gw_clean && ext_bad
        })
        .count();

    let ext_peak = summary.external_peak_ms.unwrap_or(0.0);
    let ext_avg = summary.external_avg_ms.unwrap_or(0.0);
    let gw_mostly_clean = gw_vals.is_empty() || gw_avg < NET_ISP_GATEWAY_CLEAN_MAX_MS;

    if !wifi_bad
        && gw_mostly_clean
        && (isp_spike_count >= NET_MIN_BAD_SAMPLES
            || summary.packet_loss_pct >= NET_PACKET_LOSS_WARN_PCT)
    {
        findings.push(Finding {
            id: 0,
            session_id: session_id.to_string(),
            rule_id: "NETWORK_ISP_LAG".to_string(),
            category: "network".to_string(),
            severity: if ext_peak >= 160.0 || summary.packet_loss_pct >= 5.0 {
                "critical"
            } else {
                "warning"
            }
            .to_string(),
            confidence: "high".to_string(),
            affected_spikes: isp_spike_count as i64,
            lift_score: None,
            title_key: "finding.network_isp.title".to_string(),
            params: json!({
                "gw_avg_ms": format!("{gw_avg:.1}"),
                "ext_avg_ms": format!("{ext_avg:.1}"),
                "ext_peak_ms": format!("{ext_peak:.1}"),
                "loss_pct": format!("{:.1}", summary.packet_loss_pct),
            }),
            remedy_key: "finding.network_isp.remedy".to_string(),
            spike_ids: vec![],
        });
    }

    findings
}

/// Diagnoses each user-placed in-game `Alt+F11` bookmark (`t_offset_ms`) by inspecting the
/// `±1500 ms` telemetry window around the mark and classifying whether the hitch was:
/// - `fps_hardware` (frame-time spike / hardware bottleneck while ping was clean)
/// - `wifi_router` (local Wi-Fi/router ping spike while FPS stayed smooth)
/// - `isp_internet` (external ISP ping spike while local Wi-Fi & FPS stayed smooth)
/// - `both` (both frame spike and network spike coincided)
/// - `clean` (no measurable FPS or ping anomaly in window)
pub fn evaluate_user_bookmarks(
    session_id: &str,
    bookmark_offsets_ms: &[i64],
    buckets: &[FrameBucket],
    spikes: &[SpikeEvent],
) -> Vec<UserBookmark> {
    let ext_vals: Vec<f64> = buckets.iter().filter_map(|b| b.net_external_ms).collect();
    let ext_baseline = if ext_vals.is_empty() {
        25.0
    } else {
        median_f64(&ext_vals)
    };

    bookmark_offsets_ms
        .iter()
        .enumerate()
        .map(|(idx, &t_ms)| {
            let nearby_spikes: Vec<&SpikeEvent> = spikes
                .iter()
                .filter(|s| (s.t_offset_ms - t_ms).abs() <= BOOKMARK_ANALYSIS_WINDOW_MS)
                .collect();
            let nearby_buckets: Vec<&FrameBucket> = buckets
                .iter()
                .filter(|b| (b.t_offset_ms - t_ms).abs() <= BOOKMARK_ANALYSIS_WINDOW_MS)
                .collect();

            let worst_ft = nearby_spikes
                .iter()
                .map(|s| s.frame_time_ms)
                .fold(0.0_f64, f64::max);
            let bucket_med_ft = nearby_buckets
                .iter()
                .map(|b| b.ft_median_ms)
                .filter(|&v| v > 0.1)
                .collect::<Vec<_>>();
            let fps_at_mark = if bucket_med_ft.is_empty() {
                None
            } else {
                let m = median_f64(&bucket_med_ft).max(0.1);
                Some(round1(1000.0 / m))
            };

            let worst_gw = nearby_buckets
                .iter()
                .filter_map(|b| b.net_gateway_ms)
                .fold(None::<f64>, |acc, v| Some(acc.map(|p| p.max(v)).unwrap_or(v)));
            let worst_ext = nearby_buckets
                .iter()
                .filter_map(|b| b.net_external_ms)
                .fold(None::<f64>, |acc, v| Some(acc.map(|p| p.max(v)).unwrap_or(v)));
            let any_loss = nearby_buckets
                .iter()
                .filter_map(|b| b.net_loss_pct)
                .any(|l| l >= 50.0);

            let fps_issue = !nearby_spikes.is_empty();
            let wifi_issue = worst_gw
                .map(|g| g >= NET_WIFI_GATEWAY_SPIKE_MS)
                .unwrap_or(false);
            let isp_issue = !wifi_issue
                && (any_loss
                    || worst_ext
                        .map(|e| {
                            e >= (ext_baseline + NET_ISP_EXTERNAL_DELTA_MS)
                                .min(NET_ISP_EXTERNAL_ABS_MS)
                                && e >= ext_baseline + 25.0
                        })
                        .unwrap_or(false));

            let (verdict, summary_key) = match (fps_issue, wifi_issue, isp_issue) {
                (true, true, _) | (true, _, true) => ("both", "bookmark.verdict.both"),
                (true, false, false) => ("fps_hardware", "bookmark.verdict.fps_hardware"),
                (false, true, _) => ("wifi_router", "bookmark.verdict.wifi_router"),
                (false, false, true) => ("isp_internet", "bookmark.verdict.isp_internet"),
                (false, false, false) => ("clean", "bookmark.verdict.clean"),
            };

            let cause_tag = nearby_spikes
                .iter()
                .flat_map(|s| s.cause_tags.iter())
                .next()
                .cloned()
                .unwrap_or_else(|| "frame_spike".to_string());

            UserBookmark {
                id: (idx + 1) as i64,
                session_id: session_id.to_string(),
                t_offset_ms: t_ms,
                verdict: verdict.to_string(),
                fps_at_mark,
                worst_ft_ms: if worst_ft > 0.0 {
                    Some(round1(worst_ft))
                } else {
                    None
                },
                gateway_ms: worst_gw.map(round1),
                external_ms: worst_ext.map(round1),
                summary_key: summary_key.to_string(),
                params: json!({
                    "sec": format!("{:.1}", t_ms as f64 / 1000.0),
                    "fps": fps_at_mark.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".to_string()),
                    "worst_ft": if worst_ft > 0.0 { format!("{worst_ft:.0}") } else { "—".to_string() },
                    "gw_ms": worst_gw.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".to_string()),
                    "ext_ms": worst_ext.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".to_string()),
                    "cause": cause_tag,
                }),
            }
        })
        .collect()
}

fn mean_opt(vals: &[f64]) -> Option<f64> {
    if vals.is_empty() {
        None
    } else {
        Some(round1(vals.iter().sum::<f64>() / vals.len() as f64))
    }
}

fn max_opt(vals: &[f64]) -> Option<f64> {
    if vals.is_empty() {
        None
    } else {
        Some(round1(vals.iter().copied().fold(0.0_f64, f64::max)))
    }
}

/// Mean absolute successive difference (RFC 3550 style jitter approximation).
fn jitter_opt(vals: &[f64]) -> Option<f64> {
    if vals.len() < 2 {
        return Some(0.0);
    }
    let diffs: f64 = vals.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
    Some(round1(diffs / (vals.len() - 1) as f64))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}
