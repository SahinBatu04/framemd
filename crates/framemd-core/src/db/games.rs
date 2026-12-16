use super::sessions::map_session_row;
use super::{DbResult, FrameMdDb};
use crate::models::{
    Finding, GamePerformanceStats, SessionSummary, SettingAbMeasurement, TrackedGame,
};
use rusqlite::{params, OptionalExtension};

impl FrameMdDb {
    pub fn count_games(&self) -> DbResult<i64> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
        Ok(count)
    }

    pub fn upsert_game(&self, game: &TrackedGame) -> DbResult<()> {
        self.conn.execute(
            "
            INSERT INTO games (
              id, exe_name, display_name, exe_path, source,
              icon_data_url, gpu_preference, added_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(exe_name) DO UPDATE SET
              display_name = excluded.display_name,
              exe_path = COALESCE(excluded.exe_path, games.exe_path),
              icon_data_url = COALESCE(excluded.icon_data_url, games.icon_data_url),
              gpu_preference = CASE
                WHEN excluded.gpu_preference != 'default' THEN excluded.gpu_preference
                ELSE games.gpu_preference
              END
            ",
            params![
                game.id,
                game.exe_name,
                game.display_name,
                game.exe_path,
                game.source,
                game.icon_data_url,
                game.gpu_preference,
                game.added_at,
            ],
        )?;
        Ok(())
    }

    pub fn remove_game(&self, game_id: &str) -> DbResult<()> {
        self.conn
            .execute("DELETE FROM games WHERE id = ?1", params![game_id])?;
        Ok(())
    }

    pub fn sync_discovered_games<F>(
        &mut self,
        discovered: &[TrackedGame],
        is_valid_fn: F,
    ) -> DbResult<Vec<TrackedGame>>
    where
        F: Fn(&TrackedGame) -> bool,
    {
        let existing = self.list_games()?;
        for old in &existing {
            if old.source != "manual" && !is_valid_fn(old) {
                self.remove_game(&old.id)?;
            }
        }
        for g in discovered {
            self.upsert_game(g)?;
        }
        self.list_games()
    }

    pub fn list_games(&self) -> DbResult<Vec<TrackedGame>> {
        let mut stmt = self.conn.prepare(
            "
            SELECT id, exe_name, display_name, exe_path, source,
                   icon_data_url, gpu_preference, added_at
            FROM games
            ORDER BY added_at DESC, display_name ASC
            ",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TrackedGame {
                    id: r.get(0)?,
                    exe_name: r.get(1)?,
                    display_name: r.get(2)?,
                    exe_path: r.get(3)?,
                    source: r.get(4)?,
                    icon_data_url: r.get(5)?,
                    gpu_preference: r.get(6)?,
                    added_at: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_game_stats(&self, game_id: &str) -> DbResult<Option<GamePerformanceStats>> {
        let game = self
            .conn
            .query_row(
                "
                SELECT id, exe_name, display_name, exe_path, source,
                       icon_data_url, gpu_preference, added_at
                FROM games WHERE id = ?1
                ",
                params![game_id],
                |r| {
                    Ok(TrackedGame {
                        id: r.get(0)?,
                        exe_name: r.get(1)?,
                        display_name: r.get(2)?,
                        exe_path: r.get(3)?,
                        source: r.get(4)?,
                        icon_data_url: r.get(5)?,
                        gpu_preference: r.get(6)?,
                        added_at: r.get(7)?,
                    })
                },
            )
            .optional()?;

        let Some(game) = game else {
            return Ok(None);
        };

        let mut stmt = self.conn.prepare(
            "
            SELECT id, exe_name, game_title, started_at, ended_at, duration_ms,
                   gpu_name, is_igpu_warning, avg_fps, p99_fps, p999_fps,
                   stutter_count, self_cpu_pct, self_ram_mb
            FROM sessions
            WHERE LOWER(exe_name) = LOWER(?1)
            ORDER BY started_at DESC
            LIMIT 100
            ",
        )?;
        let sessions = stmt
            .query_map(params![game.exe_name], map_session_row)?
            .collect::<Result<Vec<_>, _>>()?;

        let session_count = sessions.len() as i64;
        let total_duration_ms: i64 = sessions.iter().filter_map(|s| s.duration_ms).sum();
        let fps_vals: Vec<f64> = sessions.iter().filter_map(|s| s.avg_fps).collect();
        let p99_vals: Vec<f64> = sessions.iter().filter_map(|s| s.p99_fps).collect();
        let total_stutters: i64 = sessions.iter().map(|s| s.stutter_count).sum();

        let avg_fps = if fps_vals.is_empty() {
            None
        } else {
            Some((fps_vals.iter().sum::<f64>() / fps_vals.len() as f64 * 10.0).round() / 10.0)
        };
        let best_fps = fps_vals.iter().copied().reduce(f64::max);
        let avg_p99_fps = if p99_vals.is_empty() {
            None
        } else {
            Some((p99_vals.iter().sum::<f64>() / p99_vals.len() as f64 * 10.0).round() / 10.0)
        };

        let mut top_findings = Vec::new();
        if let Some(latest) = sessions.first() {
            if let Some(rep) = self.get_session_report(&latest.id)? {
                top_findings = rep.findings;
            }
        }

        let smoothness_score = compute_game_score(&sessions, &top_findings);

        Ok(Some(GamePerformanceStats {
            game,
            session_count,
            total_duration_ms,
            avg_fps,
            best_fps,
            avg_p99_fps,
            total_stutters,
            smoothness_score,
            sessions,
            top_findings,
        }))
    }

    pub fn upsert_setting_measurement(&self, m: &SettingAbMeasurement) -> DbResult<()> {
        self.conn.execute(
            "
            INSERT INTO setting_measurements (
              game_exe, setting_id, before_session_id, after_session_id, note,
              avg_fps_delta, avg_fps_delta_pct, p99_fps_delta, p99_fps_delta_pct,
              stutter_delta, measured_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(game_exe, setting_id) DO UPDATE SET
              before_session_id = excluded.before_session_id,
              after_session_id = excluded.after_session_id,
              note = excluded.note,
              avg_fps_delta = excluded.avg_fps_delta,
              avg_fps_delta_pct = excluded.avg_fps_delta_pct,
              p99_fps_delta = excluded.p99_fps_delta,
              p99_fps_delta_pct = excluded.p99_fps_delta_pct,
              stutter_delta = excluded.stutter_delta,
              measured_at = excluded.measured_at
            ",
            params![
                m.game_exe,
                m.setting_id,
                m.before_session_id,
                m.after_session_id,
                m.note,
                m.avg_fps_delta,
                m.avg_fps_delta_pct,
                m.p99_fps_delta,
                m.p99_fps_delta_pct,
                m.stutter_delta,
                m.measured_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_setting_measurements(&self, game_exe: &str) -> DbResult<Vec<SettingAbMeasurement>> {
        let mut stmt = self.conn.prepare(
            "
            SELECT game_exe, setting_id, before_session_id, after_session_id, note,
                   avg_fps_delta, avg_fps_delta_pct, p99_fps_delta, p99_fps_delta_pct,
                   stutter_delta, measured_at
            FROM setting_measurements
            WHERE LOWER(game_exe) = LOWER(?1)
            ORDER BY measured_at DESC
            ",
        )?;
        let rows = stmt
            .query_map(params![game_exe], |r| {
                Ok(SettingAbMeasurement {
                    game_exe: r.get(0)?,
                    setting_id: r.get(1)?,
                    before_session_id: r.get(2)?,
                    after_session_id: r.get(3)?,
                    note: r.get(4)?,
                    avg_fps_delta: r.get(5)?,
                    avg_fps_delta_pct: r.get(6)?,
                    p99_fps_delta: r.get(7)?,
                    p99_fps_delta_pct: r.get(8)?,
                    stutter_delta: r.get(9)?,
                    measured_at: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn delete_setting_measurement(&self, game_exe: &str, setting_id: &str) -> DbResult<bool> {
        let count = self.conn.execute(
            "DELETE FROM setting_measurements WHERE LOWER(game_exe) = LOWER(?1) AND setting_id = ?2",
            params![game_exe, setting_id],
        )?;
        Ok(count > 0)
    }
}

fn compute_game_score(sessions: &[SessionSummary], findings: &[Finding]) -> i32 {
    let Some(latest) = sessions.first() else {
        return 100;
    };
    let mut score = 100;
    let avg = latest.avg_fps.unwrap_or(60.0);
    let low = latest.p99_fps.unwrap_or(avg);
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
    score -= (latest.stutter_count * 4).min(30) as i32;
    if latest.is_igpu_warning {
        score -= 40;
    }
    if findings.iter().any(|f| f.severity == "critical") {
        score -= 20;
    }
    if findings.iter().any(|f| f.severity == "warning") {
        score -= 6;
    }
    score.clamp(12, 100)
}
