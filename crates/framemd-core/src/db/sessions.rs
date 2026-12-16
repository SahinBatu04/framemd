use super::reanalyze::{reconstruct_signals, vram_total_from_cfg};
use super::{DbResult, FrameMdDb};
use crate::detector::{build_bottleneck_profile, build_network_summary};
use crate::models::{
    ConfigSnapshot, Finding, FrameBucket, GpuAdapterInfo, OverlayInfo, SessionReport,
    SessionSummary, SpikeEvent, UserBookmark,
};
use crate::thresholds::FRAME_GEN_SUB_MS_THRESHOLD_MS;
use rusqlite::{params, OptionalExtension};

impl FrameMdDb {
    pub fn prune_false_config_findings(
        &mut self,
        hags_on: bool,
        game_mode_on: bool,
    ) -> DbResult<usize> {
        if !(hags_on && game_mode_on) {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        let deleted = tx.execute(
            "DELETE FROM findings WHERE rule_id = 'SYSTEM_CONFIG_AUDIT'",
            [],
        )?;
        tx.execute(
            "UPDATE config_snapshots SET hags_enabled = 1, game_mode = 1 WHERE hags_enabled IS NULL OR game_mode = 0",
            [],
        )?;
        tx.commit()?;
        Ok(deleted)
    }

    /// Inserts or replaces an entire session atomically in a single transaction (without bookmarks).
    pub fn save_full_session(
        &mut self,
        session: &SessionSummary,
        buckets: &[FrameBucket],
        spikes: &mut [SpikeEvent],
        findings: &mut [Finding],
        config: &ConfigSnapshot,
    ) -> DbResult<()> {
        let mut empty_marks: Vec<UserBookmark> = Vec::new();
        self.save_full_session_with_bookmarks(
            session,
            buckets,
            spikes,
            findings,
            config,
            &mut empty_marks,
        )
    }

    /// Inserts or replaces an entire session (including user `Alt+F11` bookmarks) atomically.
    pub fn save_full_session_with_bookmarks(
        &mut self,
        session: &SessionSummary,
        buckets: &[FrameBucket],
        spikes: &mut [SpikeEvent],
        findings: &mut [Finding],
        config: &ConfigSnapshot,
        bookmarks: &mut [UserBookmark],
    ) -> DbResult<()> {
        let tx = self.conn.transaction()?;

        tx.execute("DELETE FROM sessions WHERE id = ?1", params![session.id])?;

        tx.execute(
            "
            INSERT INTO sessions (
              id, exe_name, game_title, started_at, ended_at, duration_ms,
              gpu_name, is_igpu_warning, avg_fps, p99_fps, p999_fps,
              stutter_count, self_cpu_pct, self_ram_mb
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
            ",
            params![
                session.id,
                session.exe_name,
                session.game_title,
                session.started_at,
                session.ended_at,
                session.duration_ms,
                session.gpu_name,
                i32::from(session.is_igpu_warning),
                session.avg_fps,
                session.p99_fps,
                session.p999_fps,
                session.stutter_count,
                session.self_cpu_pct,
                session.self_ram_mb,
            ],
        )?;

        {
            let mut stmt = tx.prepare_cached(
                "
                INSERT INTO frame_buckets (
                  session_id, t_offset_ms, ft_median_ms, ft_p99_ms, ft_max_ms,
                  gpu_busy_ms, cpu_util_pct, gpu_util_pct, vram_ded_mb,
                  vram_shared_mb, gpu_temp_c, perf_limit_pct,
                  net_gateway_ms, net_external_ms, net_loss_pct
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                ",
            )?;
            for b in buckets {
                stmt.execute(params![
                    session.id,
                    b.t_offset_ms,
                    b.ft_median_ms,
                    b.ft_p99_ms,
                    b.ft_max_ms,
                    b.gpu_busy_ms,
                    b.cpu_util_pct,
                    b.gpu_util_pct,
                    b.vram_ded_mb,
                    b.vram_shared_mb,
                    b.gpu_temp_c,
                    b.perf_limit_pct,
                    b.net_gateway_ms,
                    b.net_external_ms,
                    b.net_loss_pct,
                ])?;
            }
        }

        if !bookmarks.is_empty() {
            let mut stmt = tx.prepare_cached(
                "
                INSERT INTO user_bookmarks (
                  session_id, t_offset_ms, verdict, fps_at_mark, worst_ft_ms,
                  gateway_ms, external_ms, summary_key, params_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ",
            )?;
            for bm in bookmarks.iter_mut() {
                let p_json = serde_json::to_string(&bm.params)?;
                stmt.execute(params![
                    session.id,
                    bm.t_offset_ms,
                    bm.verdict,
                    bm.fps_at_mark,
                    bm.worst_ft_ms,
                    bm.gateway_ms,
                    bm.external_ms,
                    bm.summary_key,
                    p_json,
                ])?;
                bm.id = tx.last_insert_rowid();
            }
        }

        let mut assigned_spike_ids: Vec<(i64, Vec<String>)> = Vec::with_capacity(spikes.len());
        {
            let mut stmt = tx.prepare_cached(
                "
                INSERT INTO spike_events (
                  session_id, t_offset_ms, frame_time_ms, baseline_ms,
                  severity, cause_tags_json, evidence_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ",
            )?;
            for spike in spikes.iter_mut() {
                let tags_json = serde_json::to_string(&spike.cause_tags)?;
                let ev_json = serde_json::to_string(&spike.evidence)?;
                stmt.execute(params![
                    session.id,
                    spike.t_offset_ms,
                    spike.frame_time_ms,
                    spike.baseline_ms,
                    spike.severity,
                    tags_json,
                    ev_json,
                ])?;
                let row_id = tx.last_insert_rowid();
                spike.id = row_id;
                assigned_spike_ids.push((row_id, spike.cause_tags.clone()));
            }
        }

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
            for finding in findings.iter_mut() {
                if finding.spike_ids.is_empty() {
                    let rule_tag = finding.rule_id.to_lowercase();
                    finding.spike_ids = assigned_spike_ids
                        .iter()
                        .filter(|(_, tags)| {
                            tags.iter().any(|t| {
                                let tl = t.to_lowercase();
                                (rule_tag.contains("vram") && tl.contains("vram"))
                                    || (rule_tag.contains("thermal") && tl.contains("throttle"))
                                    || (rule_tag.contains("bg_cpu") && tl.contains("bg_cpu"))
                                    || (rule_tag.contains("ram") && tl.contains("ram"))
                                    || (rule_tag.contains("disk") && tl.contains("disk"))
                                    || (rule_tag.contains("dpc") && tl.contains("dpc"))
                                    || (rule_tag.contains("shader") && tl.contains("shader"))
                            })
                        })
                        .map(|(id, _)| *id)
                        .collect();
                }
                let params_json = serde_json::to_string(&finding.params)?;
                let spike_ids_json = serde_json::to_string(&finding.spike_ids)?;
                stmt.execute(params![
                    session.id,
                    finding.rule_id,
                    finding.category,
                    finding.severity,
                    finding.confidence,
                    finding.affected_spikes,
                    finding.lift_score,
                    finding.title_key,
                    params_json,
                    finding.remedy_key,
                    spike_ids_json,
                ])?;
                finding.id = tx.last_insert_rowid();
            }
        }

        tx.execute(
            "
            INSERT INTO config_snapshots (
              session_id, power_source, power_mode, hags_enabled,
              game_mode, vrr_enabled, overlays_json, gpu_list_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ",
            params![
                session.id,
                config.power_source,
                config.power_mode,
                config.hags_enabled.map(i32::from),
                config.game_mode.map(i32::from),
                config.vrr_enabled.map(i32::from),
                serde_json::to_string(&config.overlays)?,
                serde_json::to_string(&config.gpu_list)?,
            ],
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn count_sessions(&self) -> DbResult<i64> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?;
        Ok(count)
    }

    pub fn delete_session(&self, session_id: &str) -> DbResult<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![session_id])?;
        Ok(deleted > 0)
    }

    pub fn clear_sessions(&self, exe_filter: Option<&str>) -> DbResult<usize> {
        let count = if let Some(exe) = exe_filter.map(str::trim).filter(|s| !s.is_empty()) {
            self.conn.execute(
                "DELETE FROM sessions WHERE LOWER(exe_name) = LOWER(?1)",
                params![exe],
            )?
        } else {
            self.conn.execute("DELETE FROM sessions", [])?
        };
        Ok(count)
    }

    /// Removes pre-fix bogus synthetic `sleep(95)/6` capture sessions (`desktop-live-capture.exe` or locked ~62.9 FPS dummy data).
    pub fn prune_synthetic_sleep_sessions(&self) -> DbResult<usize> {
        let removed = self.conn.execute(
            "
            DELETE FROM sessions
            WHERE LOWER(exe_name) = 'desktop-live-capture.exe'
               OR (
                 EXISTS (SELECT 1 FROM frame_buckets fb WHERE fb.session_id = sessions.id)
                 AND NOT EXISTS (
                   SELECT 1 FROM frame_buckets fb
                   WHERE fb.session_id = sessions.id
                     AND (fb.ft_median_ms < 15.70 OR fb.ft_median_ms > 16.25)
                 )
                 AND avg_fps BETWEEN 59.5 AND 64.0
               )
            ",
            [],
        )?;
        Ok(removed)
    }

    pub fn list_sessions(&self, game_filter: Option<&str>) -> DbResult<Vec<SessionSummary>> {
        let filter_pattern = game_filter
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_lowercase()));

        let mut out = Vec::new();
        if let Some(pat) = filter_pattern {
            let mut stmt = self.conn.prepare(
                "
                SELECT id, exe_name, game_title, started_at, ended_at, duration_ms,
                       gpu_name, is_igpu_warning, avg_fps, p99_fps, p999_fps,
                       stutter_count, self_cpu_pct, self_ram_mb
                FROM sessions
                WHERE LOWER(exe_name) LIKE ?1 OR LOWER(COALESCE(game_title, '')) LIKE ?1
                ORDER BY started_at DESC
                LIMIT 200
                ",
            )?;
            let rows = stmt.query_map(params![pat], map_session_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                "
                SELECT id, exe_name, game_title, started_at, ended_at, duration_ms,
                       gpu_name, is_igpu_warning, avg_fps, p99_fps, p999_fps,
                       stutter_count, self_cpu_pct, self_ram_mb
                FROM sessions
                ORDER BY started_at DESC
                LIMIT 200
                ",
            )?;
            let rows = stmt.query_map([], map_session_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn get_session_report(&self, session_id: &str) -> DbResult<Option<SessionReport>> {
        let session = self
            .conn
            .query_row(
                "
                SELECT id, exe_name, game_title, started_at, ended_at, duration_ms,
                       gpu_name, is_igpu_warning, avg_fps, p99_fps, p999_fps,
                       stutter_count, self_cpu_pct, self_ram_mb
                FROM sessions WHERE id = ?1
                ",
                params![session_id],
                map_session_row,
            )
            .optional()?;

        let Some(session) = session else {
            return Ok(None);
        };

        let mut bucket_stmt = self.conn.prepare(
            "
            SELECT session_id, t_offset_ms, ft_median_ms, ft_p99_ms, ft_max_ms,
                   gpu_busy_ms, cpu_util_pct, gpu_util_pct, vram_ded_mb,
                   vram_shared_mb, gpu_temp_c, perf_limit_pct,
                   net_gateway_ms, net_external_ms, net_loss_pct
            FROM frame_buckets
            WHERE session_id = ?1
            ORDER BY t_offset_ms ASC
            ",
        )?;
        let frame_buckets = bucket_stmt
            .query_map(params![session_id], |r| {
                Ok(FrameBucket {
                    session_id: r.get(0)?,
                    t_offset_ms: r.get(1)?,
                    ft_median_ms: r.get(2)?,
                    ft_p99_ms: r.get(3)?,
                    ft_max_ms: r.get(4)?,
                    gpu_busy_ms: r.get(5)?,
                    cpu_util_pct: r.get(6)?,
                    gpu_util_pct: r.get(7)?,
                    vram_ded_mb: r.get(8)?,
                    vram_shared_mb: r.get(9)?,
                    gpu_temp_c: r.get(10)?,
                    perf_limit_pct: r.get(11)?,
                    net_gateway_ms: r.get(12)?,
                    net_external_ms: r.get(13)?,
                    net_loss_pct: r.get(14)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut spike_stmt = self.conn.prepare(
            "
            SELECT id, session_id, t_offset_ms, frame_time_ms, baseline_ms,
                   severity, cause_tags_json, evidence_json
            FROM spike_events
            WHERE session_id = ?1
            ORDER BY t_offset_ms ASC
            ",
        )?;
        let mut spike_events = Vec::new();
        for row in spike_stmt.query_map(params![session_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })? {
            let (id, sid, t_offset_ms, frame_time_ms, baseline_ms, severity, tags_s, ev_s) = row?;
            spike_events.push(SpikeEvent {
                id,
                session_id: sid,
                t_offset_ms,
                frame_time_ms,
                baseline_ms,
                severity,
                cause_tags: serde_json::from_str(&tags_s)?,
                evidence: serde_json::from_str(&ev_s)?,
            });
        }

        let mut finding_stmt = self.conn.prepare(
            "
            SELECT id, session_id, rule_id, category, severity, confidence,
                   affected_spikes, lift_score, title_key, params_json,
                   remedy_key, spike_ids_json
            FROM findings
            WHERE session_id = ?1
            ORDER BY
              CASE severity WHEN 'critical' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END,
              affected_spikes DESC
            ",
        )?;
        let mut findings = Vec::new();
        for row in finding_stmt.query_map(params![session_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<f64>>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
            ))
        })? {
            let (
                id,
                sid,
                rule_id,
                category,
                severity,
                confidence,
                affected_spikes,
                lift_score,
                title_key,
                params_s,
                remedy_key,
                spike_ids_s,
            ) = row?;
            findings.push(Finding {
                id,
                session_id: sid,
                rule_id,
                category,
                severity,
                confidence,
                affected_spikes,
                lift_score,
                title_key,
                params: serde_json::from_str(&params_s)?,
                remedy_key,
                spike_ids: serde_json::from_str(&spike_ids_s)?,
            });
        }

        let cfg_row = self
            .conn
            .query_row(
                "
                SELECT session_id, power_source, power_mode, hags_enabled,
                       game_mode, vrr_enabled, overlays_json, gpu_list_json
                FROM config_snapshots
                WHERE session_id = ?1
                ",
                params![session_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<i32>>(3)?,
                        r.get::<_, Option<i32>>(4)?,
                        r.get::<_, Option<i32>>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                    ))
                },
            )
            .optional()?;

        let config_snapshot = match cfg_row {
            Some((sid, power_source, power_mode, hags, gm, vrr, ov_s, gpu_s)) => {
                let overlays: Vec<OverlayInfo> = serde_json::from_str(&ov_s)?;
                let gpu_list: Vec<GpuAdapterInfo> = serde_json::from_str(&gpu_s)?;
                Some(ConfigSnapshot {
                    session_id: sid,
                    power_source,
                    power_mode,
                    hags_enabled: hags.map(|v| v != 0),
                    game_mode: gm.map(|v| v != 0),
                    vrr_enabled: vrr.map(|v| v != 0),
                    overlays,
                    gpu_list,
                })
            }
            None => None,
        };

        let reconstructed_signals = reconstruct_signals(
            &frame_buckets,
            &spike_events,
            vram_total_from_cfg(config_snapshot.as_ref()),
        );
        let frame_gen_hint = frame_buckets
            .iter()
            .any(|b| b.ft_median_ms < FRAME_GEN_SUB_MS_THRESHOLD_MS);
        let bottleneck = Some(build_bottleneck_profile(
            session.avg_fps,
            session.p99_fps,
            &frame_buckets,
            &spike_events,
            &reconstructed_signals,
            vram_total_from_cfg(config_snapshot.as_ref()),
            frame_gen_hint,
        ));

        let mut bm_stmt = self.conn.prepare(
            "
            SELECT id, session_id, t_offset_ms, verdict, fps_at_mark, worst_ft_ms,
                   gateway_ms, external_ms, summary_key, params_json
            FROM user_bookmarks
            WHERE session_id = ?1
            ORDER BY t_offset_ms ASC
            ",
        )?;
        let mut bookmarks = Vec::new();
        for row in bm_stmt.query_map(params![session_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<f64>>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, Option<f64>>(6)?,
                r.get::<_, Option<f64>>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
            ))
        })? {
            let (
                id,
                sid,
                t_offset_ms,
                verdict,
                fps_at_mark,
                worst_ft_ms,
                gateway_ms,
                external_ms,
                summary_key,
                params_s,
            ) = row?;
            bookmarks.push(UserBookmark {
                id,
                session_id: sid,
                t_offset_ms,
                verdict,
                fps_at_mark,
                worst_ft_ms,
                gateway_ms,
                external_ms,
                summary_key,
                params: serde_json::from_str(&params_s)?,
            });
        }

        let network_summary = build_network_summary(&frame_buckets, "1.1.1.1");

        Ok(Some(SessionReport {
            session,
            frame_buckets,
            spike_events,
            findings,
            config_snapshot,
            bottleneck,
            bookmarks,
            network_summary,
        }))
    }
}

pub(super) fn map_session_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionSummary> {
    let igpu_flag: i32 = r.get(7)?;
    Ok(SessionSummary {
        id: r.get(0)?,
        exe_name: r.get(1)?,
        game_title: r.get(2)?,
        started_at: r.get(3)?,
        ended_at: r.get(4)?,
        duration_ms: r.get(5)?,
        gpu_name: r.get(6)?,
        is_igpu_warning: igpu_flag != 0,
        avg_fps: r.get(8)?,
        p99_fps: r.get(9)?,
        p999_fps: r.get(10)?,
        stutter_count: r.get(11)?,
        self_cpu_pct: r.get(12)?,
        self_ram_mb: r.get(13)?,
    })
}
