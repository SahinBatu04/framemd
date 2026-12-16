use super::{DbResult, FrameMdDb};
use crate::detector::{
    analyze_session_deep, is_unclosable_system_or_ac_proc, TelemetrySignalWindow,
};
use crate::models::{ConfigSnapshot, Finding, FrameBucket, SpikeEvent};
use crate::thresholds::{
    CPU_THERMAL_WARN_C, FRAME_GEN_SUB_MS_THRESHOLD_MS, GPU_THERMAL_WARN_C,
    MIN_STUTTER_FRAME_TIME_MS, RAM_PRESSURE_WARN_MB, SEVERE_FREEZE_SINGLE_MS, VRAM_WARN_PCT,
};
use rusqlite::params;

impl FrameMdDb {
    pub fn reanalyze_all_sessions(
        &mut self,
        display_hz: u32,
        display_max_hz: u32,
    ) -> DbResult<usize> {
        let session_ids: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT id FROM sessions")?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        let mut updated = 0usize;
        for sid in session_ids {
            let Some(mut report) = self.get_session_report(&sid)? else {
                continue;
            };
            let fg_hint = report
                .frame_buckets
                .iter()
                .any(|b| b.ft_median_ms < FRAME_GEN_SUB_MS_THRESHOLD_MS)
                || report
                    .spike_events
                    .iter()
                    .any(|s| s.baseline_ms < 1.5 && s.frame_time_ms < MIN_STUTTER_FRAME_TIME_MS);

            if fg_hint {
                let fallback_med = report
                    .session
                    .avg_fps
                    .filter(|&f| f > 1.0)
                    .map(|f| (1000.0 / f).clamp(4.0, 33.0))
                    .unwrap_or(5.5);

                let tx = self.conn.transaction()?;
                tx.execute(
                    "DELETE FROM spike_events WHERE session_id = ?1 AND baseline_ms < 1.5 AND frame_time_ms < 21.0",
                    params![sid],
                )?;
                tx.execute(
                    "UPDATE frame_buckets SET ft_median_ms = ROUND(?2, 2) WHERE session_id = ?1 AND ft_median_ms < 1.2",
                    params![sid, fallback_med],
                )?;
                tx.execute(
                    "UPDATE sessions SET stutter_count = (SELECT COUNT(*) FROM spike_events WHERE session_id = ?1) WHERE id = ?1",
                    params![sid],
                )?;
                tx.commit()?;

                let Some(reloaded) = self.get_session_report(&sid)? else {
                    continue;
                };
                report = reloaded;
            }

            // Reconstruct hardware telemetry signals from both buckets & spike evidence
            let vram_total = vram_total_from_cfg(report.config_snapshot.as_ref());
            let mut clean_spikes = report.spike_events.clone();
            for sp in &mut clean_spikes {
                sp.cause_tags.retain(|t| {
                    if let Some(proc_n) = t.strip_prefix("bg_cpu:") {
                        !is_unclosable_system_or_ac_proc(&proc_n.to_lowercase())
                    } else {
                        true
                    }
                });
            }
            let signals = reconstruct_signals(&report.frame_buckets, &clean_spikes, vram_total);

            let mut cfg = report.config_snapshot.clone().unwrap_or(ConfigSnapshot {
                session_id: sid.clone(),
                power_source: "ac".to_string(),
                power_mode: Some("balanced".to_string()),
                hags_enabled: Some(true),
                game_mode: Some(true),
                vrr_enabled: None,
                overlays: vec![],
                gpu_list: vec![],
            });
            // Strip Windows 11 idle GameBar broker from historical overlay snapshots
            cfg.overlays
                .retain(|o| !o.process_name.eq_ignore_ascii_case("gamebar.exe"));

            let active_gpu_name = report.session.gpu_name.as_deref();
            let has_discrete = cfg.gpu_list.iter().any(|g| g.is_discrete);

            let mut new_findings = analyze_session_deep(
                &sid,
                report.session.is_igpu_warning,
                active_gpu_name,
                has_discrete,
                display_hz,
                display_max_hz,
                report.session.avg_fps,
                report.session.p99_fps,
                vram_total,
                fg_hint,
                &report.frame_buckets,
                &clean_spikes,
                &signals,
                &cfg,
            );

            let tx = self.conn.transaction()?;
            tx.execute("DELETE FROM findings WHERE session_id = ?1", params![sid])?;
            {
                let mut stmt = tx.prepare_cached(
                    "
                    INSERT INTO findings (
                      session_id, rule_id, category, severity, confidence,
                      affected_spikes, lift_score, title_key, params_json,
                      remedy_key, spike_ids_json
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                    ",
                )?;
                for finding in new_findings.iter_mut() {
                    if finding.spike_ids.is_empty() && !clean_spikes.is_empty() {
                        finding.spike_ids = match_finding_spike_ids(finding, &clean_spikes);
                    }
                    stmt.execute(params![
                        sid,
                        finding.rule_id,
                        finding.category,
                        finding.severity,
                        finding.confidence,
                        finding.affected_spikes,
                        finding.lift_score,
                        finding.title_key,
                        serde_json::to_string(&finding.params)?,
                        finding.remedy_key,
                        serde_json::to_string(&finding.spike_ids)?,
                    ])?;
                }
            }
            tx.commit()?;
            updated += 1;
        }
        Ok(updated)
    }
}

pub(super) fn vram_total_from_cfg(cfg: Option<&ConfigSnapshot>) -> f64 {
    cfg.and_then(|c| {
        c.gpu_list
            .iter()
            .find(|g| g.is_discrete)
            .or_else(|| c.gpu_list.first())
            .map(|g| g.dedicated_vram_mb as f64)
    })
    .filter(|&v| v >= 1024.0)
    .unwrap_or(8188.0)
}

pub(super) fn reconstruct_signals(
    buckets: &[FrameBucket],
    spikes: &[SpikeEvent],
    vram_total_mb: f64,
) -> Vec<TelemetrySignalWindow> {
    let mut sigs = Vec::with_capacity(buckets.len() + spikes.len());
    for b in buckets {
        let vram_pct = b
            .vram_ded_mb
            .map(|u| (u / vram_total_mb.max(1024.0)) * 100.0)
            .unwrap_or(0.0);
        let gpu_throttled = b.gpu_temp_c.unwrap_or(0.0) >= GPU_THERMAL_WARN_C;
        sigs.push(TelemetrySignalWindow {
            t_offset_ms: b.t_offset_ms,
            vram_spill_mb: b.vram_shared_mb.unwrap_or(0.0),
            vram_pct,
            thermal_or_power_throttle: gpu_throttled,
            bg_cpu_proc: None,
            dpc_pct: 0.0,
            interrupt_pct: 0.0,
            disk_latency_ms: 0.0,
            shader_burst_hint: false,
            cpu_temp_c: None,
            ram_available_mb: 8192,
        });
    }
    for sp in spikes {
        let ev = &sp.evidence;
        let bg = ev.get("bg_cpu").and_then(|b| {
            let p = b.get("process").and_then(|v| v.as_str())?;
            let pct = b.get("pct").and_then(|v| v.as_f64())?;
            if is_unclosable_system_or_ac_proc(&p.to_lowercase()) {
                None
            } else {
                Some((p.to_string(), pct))
            }
        });
        sigs.push(TelemetrySignalWindow {
            t_offset_ms: sp.t_offset_ms,
            vram_spill_mb: ev
                .get("vram_spill_mb")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            vram_pct: ev.get("vram_pct").and_then(|v| v.as_f64()).unwrap_or(0.0),
            thermal_or_power_throttle: ev
                .get("gpu_throttled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            bg_cpu_proc: bg,
            dpc_pct: ev.get("dpc_pct").and_then(|v| v.as_f64()).unwrap_or(0.0),
            interrupt_pct: ev.get("isr_pct").and_then(|v| v.as_f64()).unwrap_or(0.0),
            disk_latency_ms: ev
                .get("disk_latency_ms")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
            shader_burst_hint: sp.cause_tags.iter().any(|t| t == "shader_pso"),
            cpu_temp_c: ev.get("cpu_temp_c").and_then(|v| v.as_f64()),
            ram_available_mb: ev
                .get("min_ram_mb")
                .and_then(|v| v.as_u64())
                .unwrap_or(8192),
        });
    }
    sigs
}

fn match_finding_spike_ids(finding: &Finding, spikes: &[SpikeEvent]) -> Vec<i64> {
    let r = finding.rule_id.as_str();
    spikes
        .iter()
        .filter(|sp| match r {
            "CPU_THERMAL_THROTTLE" => sp
                .evidence
                .get("cpu_temp_c")
                .and_then(|v| v.as_f64())
                .map(|c| c >= CPU_THERMAL_WARN_C)
                .unwrap_or(false),
            "VRAM_OVERCOMMIT" => {
                sp.severity == "freeze"
                    || sp
                        .evidence
                        .get("vram_pct")
                        .and_then(|v| v.as_f64())
                        .map(|p| p >= VRAM_WARN_PCT)
                        .unwrap_or(false)
            }
            "RAM_PRESSURE" => sp
                .evidence
                .get("min_ram_mb")
                .and_then(|v| v.as_u64())
                .map(|m| m < RAM_PRESSURE_WARN_MB)
                .unwrap_or(false),
            "BG_CPU_SPIKE" => {
                let target_proc = finding
                    .params
                    .get("process")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                sp.evidence
                    .get("bg_cpu")
                    .and_then(|b| b.get("process"))
                    .and_then(|v| v.as_str())
                    .map(|p| p.eq_ignore_ascii_case(target_proc))
                    .unwrap_or(false)
            }
            "SEVERE_FREEZE_SPIKES" => {
                sp.severity == "freeze" || sp.frame_time_ms >= SEVERE_FREEZE_SINGLE_MS
            }
            _ => false,
        })
        .map(|sp| sp.id)
        .filter(|&id| id > 0)
        .take(50)
        .collect()
}
