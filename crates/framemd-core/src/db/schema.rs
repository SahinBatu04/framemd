use super::{DbResult, FrameMdDb};

impl FrameMdDb {
    pub(super) fn init_schema(&self) -> DbResult<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS sessions (
              id              TEXT PRIMARY KEY,
              exe_name        TEXT NOT NULL,
              game_title      TEXT,
              started_at      INTEGER NOT NULL,
              ended_at        INTEGER,
              duration_ms     INTEGER,
              gpu_name        TEXT,
              is_igpu_warning INTEGER NOT NULL DEFAULT 0,
              avg_fps         REAL,
              p99_fps         REAL,
              p999_fps        REAL,
              stutter_count   INTEGER NOT NULL DEFAULT 0,
              self_cpu_pct    REAL,
              self_ram_mb     REAL
            );

            CREATE TABLE IF NOT EXISTS frame_buckets (
              session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
              t_offset_ms     INTEGER NOT NULL,
              ft_median_ms    REAL NOT NULL,
              ft_p99_ms       REAL NOT NULL,
              ft_max_ms       REAL NOT NULL,
              gpu_busy_ms     REAL,
              cpu_util_pct    REAL,
              gpu_util_pct    REAL,
              vram_ded_mb     REAL,
              vram_shared_mb  REAL,
              gpu_temp_c      REAL,
              perf_limit_pct  REAL,
              net_gateway_ms  REAL,
              net_external_ms REAL,
              net_loss_pct    REAL,
              PRIMARY KEY (session_id, t_offset_ms)
            );

            CREATE TABLE IF NOT EXISTS spike_events (
              id              INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
              t_offset_ms     INTEGER NOT NULL,
              frame_time_ms   REAL NOT NULL,
              baseline_ms     REAL NOT NULL,
              severity        TEXT NOT NULL,
              cause_tags_json TEXT NOT NULL,
              evidence_json   TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS findings (
              id              INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
              rule_id         TEXT NOT NULL,
              category        TEXT NOT NULL,
              severity        TEXT NOT NULL,
              confidence      TEXT NOT NULL,
              affected_spikes INTEGER NOT NULL DEFAULT 0,
              lift_score      REAL,
              title_key       TEXT NOT NULL,
              params_json     TEXT NOT NULL,
              remedy_key      TEXT NOT NULL,
              spike_ids_json  TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS config_snapshots (
              session_id      TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
              power_source    TEXT NOT NULL,
              power_mode      TEXT,
              hags_enabled    INTEGER,
              game_mode       INTEGER,
              vrr_enabled     INTEGER,
              overlays_json   TEXT NOT NULL,
              gpu_list_json   TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS games (
              id              TEXT PRIMARY KEY,
              exe_name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
              display_name    TEXT NOT NULL,
              exe_path        TEXT,
              source          TEXT NOT NULL DEFAULT 'manual',
              icon_data_url   TEXT,
              gpu_preference  TEXT NOT NULL DEFAULT 'default',
              added_at        INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS user_bookmarks (
              id              INTEGER PRIMARY KEY AUTOINCREMENT,
              session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
              t_offset_ms     INTEGER NOT NULL,
              verdict         TEXT NOT NULL,
              fps_at_mark     REAL,
              worst_ft_ms     REAL,
              gateway_ms      REAL,
              external_ms     REAL,
              summary_key     TEXT NOT NULL,
              params_json     TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS setting_measurements (
              game_exe          TEXT NOT NULL COLLATE NOCASE,
              setting_id        TEXT NOT NULL,
              before_session_id TEXT NOT NULL,
              after_session_id  TEXT NOT NULL,
              note              TEXT NOT NULL DEFAULT '',
              avg_fps_delta     REAL NOT NULL,
              avg_fps_delta_pct REAL NOT NULL,
              p99_fps_delta     REAL NOT NULL,
              p99_fps_delta_pct REAL NOT NULL,
              stutter_delta     INTEGER NOT NULL,
              measured_at       INTEGER NOT NULL,
              PRIMARY KEY (game_exe, setting_id)
            );

            CREATE INDEX IF NOT EXISTS idx_spikes_session ON spike_events(session_id, t_offset_ms);
            CREATE INDEX IF NOT EXISTS idx_findings_session ON findings(session_id, severity);
            CREATE INDEX IF NOT EXISTS idx_sessions_exe ON sessions(exe_name COLLATE NOCASE, started_at DESC);
            CREATE INDEX IF NOT EXISTS idx_bookmarks_session ON user_bookmarks(session_id, t_offset_ms);
            ",
        )?;

        // Additive zero-downtime migration for pre-v0.2 databases (preserves all existing sessions)
        self.ensure_column_exists("frame_buckets", "net_gateway_ms", "REAL")?;
        self.ensure_column_exists("frame_buckets", "net_external_ms", "REAL")?;
        self.ensure_column_exists("frame_buckets", "net_loss_pct", "REAL")?;

        Ok(())
    }

    fn ensure_column_exists(&self, table: &str, column: &str, sql_type: &str) -> DbResult<()> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let exists = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(Result::ok)
            .any(|name| name.eq_ignore_ascii_case(column));
        if !exists {
            self.conn.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {sql_type}"),
                [],
            )?;
        }
        Ok(())
    }
}
