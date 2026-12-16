pub mod config_audit;
pub mod daemon;
pub mod dxgi;
pub mod exporter;
pub mod games;
pub mod gpu_telemetry;
pub mod hw_profile;
pub mod live_monitor;
pub mod net_probe;
pub mod nvml;
pub mod pdh_sys;
pub mod recorder;
pub mod self_telemetry;
pub mod sidecar;
pub mod validation;
pub mod win_sys;

use framemd_core::{
    AppSettings, CaptureStatus, FrameMdDb, GamePerformanceStats, GameSettingsGuideResponse,
    HardwareProfile, RunningAppCandidate, ServiceStatus, SessionComparison, SessionReport,
    SessionSummary, SettingAbMeasurement, SystemHealthReport, TrackedGame,
};
use std::path::PathBuf;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

pub fn settings_path() -> PathBuf {
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app)
            .join("FrameMD")
            .join("settings.json");
    }
    PathBuf::from("settings.json")
}

pub fn load_settings() -> AppSettings {
    let p = settings_path();
    if let Ok(raw) = std::fs::read_to_string(&p) {
        let clean = raw.trim_start_matches('\u{feff}');
        if let Ok(parsed) = serde_json::from_str::<AppSettings>(clean) {
            return parsed;
        }
    }
    let mut defaults = AppSettings::default();
    if let Ok(lang) = std::env::var("LANG") {
        if lang.to_lowercase().starts_with("tr") {
            defaults.language = "tr".to_string();
        }
    }
    defaults
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let p = settings_path();
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(p, body).map_err(|e| e.to_string())
}

pub fn is_watcher_running() -> bool {
    framemd_ipc::is_pipe_alive()
}

/// Sends an in-game `Alt+F11` bookmark to the running background watcher daemon via the
/// hardened Named Pipe (`capture.bookmark`), returning the total bookmark count if accepted.
pub fn send_daemon_bookmark() -> Option<u64> {
    let resp = framemd_ipc::call_named_pipe("capture.bookmark", serde_json::json!({})).ok()?;
    if resp.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Some(resp.get("count").and_then(|v| v.as_u64()).unwrap_or(1))
    } else {
        None
    }
}

/// Queries live capture status from the running background watcher daemon (if alive).
pub fn query_daemon_capture_status() -> Option<CaptureStatus> {
    if !is_watcher_running() {
        return None;
    }
    let resp = framemd_ipc::call_named_pipe("service.status", serde_json::json!({})).ok()?;
    let cs = resp.get("capture_status")?;
    serde_json::from_value::<CaptureStatus>(cs.clone()).ok()
}

/// Requests the background watcher daemon to finalize and save its active game capture now.
pub fn stop_daemon_capture() -> Result<bool, String> {
    let resp = framemd_ipc::call_named_pipe("capture.stop", serde_json::json!({}))
        .map_err(|e| e.to_string())?;
    Ok(resp
        .get("stopping")
        .and_then(|v| v.as_bool())
        .unwrap_or(false))
}

/// Ensures `framemd-tray.exe` is running in the notification area.
/// When `autostart_daemon == false`, passes `--ui-tray` so hiding the UI during a manual capture
/// provides a tray restore icon without unexpectedly starting the background game watcher.
pub fn ensure_tray_running(autostart_daemon: bool) -> Result<bool, String> {
    if is_tray_running() {
        return Ok(true);
    }
    let tray = resolve_sibling_exe("framemd-tray.exe")
        .ok_or_else(|| "framemd-tray.exe bulunamadı.".to_string())?;
    let mut cmd = std::process::Command::new(&tray);
    if !autostart_daemon {
        cmd.arg("--ui-tray");
    }
    if let Some(dir) = tray.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn is_tray_running() -> bool {
    win_sys::enumerate_processes_nt()
        .into_iter()
        .any(|p| p.name.eq_ignore_ascii_case("framemd-tray.exe"))
}

pub fn is_startup_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .and_then(|k| k.get_value::<String, _>("FrameMDTray"))
        .is_ok()
}

pub fn set_startup_enabled(enabled: bool) -> Result<bool, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .map_err(|e| e.to_string())?;
    if enabled {
        let tray_exe = resolve_sibling_exe("framemd-tray.exe")
            .ok_or_else(|| "framemd-tray.exe not found in runtime directory".to_string())?;
        key.set_value("FrameMDTray", &format!("\"{}\"", tray_exe.display()))
            .map_err(|e| e.to_string())?;
    } else {
        let _ = key.delete_value("FrameMDTray");
    }
    Ok(enabled)
}

pub fn resolve_sibling_exe(name: &str) -> Option<PathBuf> {
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let rt_root = PathBuf::from(local_app).join("FrameMD").join("runtime");
        if let Ok(entries) = std::fs::read_dir(rt_root) {
            for e in entries.flatten() {
                let candidate = e.path().join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub fn start_background_watcher() -> Result<bool, String> {
    if !is_watcher_running() {
        let svc = resolve_sibling_exe("framemd-service.exe")
            .ok_or_else(|| "framemd-service.exe çalışma dizininde bulunamadı.".to_string())?;
        let mut cmd = std::process::Command::new(&svc);
        cmd.arg("daemon");
        if let Some(dir) = svc.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.spawn().map_err(|e| e.to_string())?;

        // Wait up to 2.5s for the hardened Named Pipe listener to come online
        for _ in 0..25 {
            if is_watcher_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    let _ = ensure_tray_running(true);
    let alive = is_watcher_running();
    if !alive {
        return Err(
            "Arka plan izleyicisi (framemd-service daemon) başlatılamadı. %LOCALAPPDATA%\\FrameMD\\daemon.log dosyasını kontrol edin."
                .to_string(),
        );
    }
    Ok(true)
}

pub fn stop_background_watcher() -> Result<bool, String> {
    let _ = framemd_ipc::call_named_pipe("service.stop", serde_json::json!({}));
    for proc_info in win_sys::enumerate_processes_nt() {
        if proc_info.name.eq_ignore_ascii_case("framemd-tray.exe") {
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &proc_info.pid.to_string(), "/F"])
                .output();
        }
    }
    Ok(false)
}

pub fn get_service_status(db_override: Option<PathBuf>) -> Result<ServiceStatus, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    let session_count = db.count_sessions().map_err(|e| e.to_string())?;
    let tracked_game_count = db.count_games().map_err(|e| e.to_string())?;
    let db_size_bytes = db.db_size_bytes();
    let elevated = sidecar::is_elevated();
    let etw_ready =
        (elevated || win_sys::is_etw_permitted()) && sidecar::verify_presentmon_binary().is_ok();
    let presentmon_verified = sidecar::verify_presentmon_binary().is_ok();
    let mut sampler = self_telemetry::SelfTelemetry::new();
    let (cpu_pct, ram_mb) = sampler.sample();

    let watcher_alive = is_watcher_running();
    let active_session = if watcher_alive {
        query_daemon_capture_status()
            .filter(|cs| cs.active)
            .and_then(|cs| cs.game_title.or(cs.detected_exe))
    } else {
        None
    };

    Ok(ServiceStatus {
        version: env!("CARGO_PKG_VERSION").to_string(),
        privilege_level: if elevated {
            "elevated".to_string()
        } else if etw_ready {
            "etw_ready".to_string()
        } else {
            "limited".to_string()
        },
        active_session,
        db_path: db_path.display().to_string(),
        db_size_bytes,
        session_count,
        tracked_game_count,
        presentmon_verified,
        watcher_running: watcher_alive,
        tray_running: is_tray_running(),
        startup_enabled: is_startup_enabled(),
        self_cpu_pct: cpu_pct,
        self_ram_mb: ram_mb,
    })
}

pub fn run_health_audit() -> SystemHealthReport {
    let report = config_audit::collect_system_health();
    // Clean stale false config warnings if HAGS and Game Mode are actually enabled
    if report.hags_enabled == Some(true) && report.game_mode_enabled == Some(true) {
        if let Ok(mut db) = FrameMdDb::open(framemd_core::db::default_db_path()) {
            let _ = db.prune_false_config_findings(true, true);
        }
    }
    report
}

pub fn get_hardware_profile() -> HardwareProfile {
    hw_profile::collect_hardware_profile()
}

pub fn list_sessions(
    game_filter: Option<String>,
    db_override: Option<PathBuf>,
) -> Result<Vec<SessionSummary>, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.list_sessions(game_filter.as_deref())
        .map_err(|e| e.to_string())
}

pub fn get_session_report(
    session_id: &str,
    db_override: Option<PathBuf>,
) -> Result<Option<SessionReport>, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.get_session_report(session_id).map_err(|e| e.to_string())
}

pub fn compare_sessions(
    before_id: &str,
    after_id: &str,
    db_override: Option<PathBuf>,
) -> Result<SessionComparison, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    let before = db
        .get_session_report(before_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Baseline session not found: {before_id}"))?;
    let after = db
        .get_session_report(after_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Candidate session not found: {after_id}"))?;
    Ok(framemd_core::compare_session_reports(&before, &after))
}

pub fn export_session_html_dialog(
    session_id: &str,
    locale: &str,
    db_override: Option<PathBuf>,
) -> Result<Option<String>, String> {
    let report = get_session_report(session_id, db_override)?
        .ok_or_else(|| format!("Session not found: {session_id}"))?;
    exporter::export_session_html_with_dialog(&report, locale)
}

pub fn save_png_card_dialog(
    default_slug: &str,
    png_base64: &str,
) -> Result<Option<String>, String> {
    exporter::save_png_card_with_dialog(default_slug, png_base64)
}

pub fn list_games(db_override: Option<PathBuf>) -> Result<Vec<TrackedGame>, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.list_games().map_err(|e| e.to_string())
}

pub fn add_game(
    exe_or_path: &str,
    display_name: Option<String>,
    source: Option<String>,
    db_override: Option<PathBuf>,
) -> Result<TrackedGame, String> {
    let game = games::build_tracked_game(
        exe_or_path,
        display_name,
        source.as_deref().unwrap_or("manual"),
    );
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.upsert_game(&game).map_err(|e| e.to_string())?;
    Ok(game)
}

pub fn remove_game(game_id: &str, db_override: Option<PathBuf>) -> Result<(), String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.remove_game(game_id).map_err(|e| e.to_string())
}

pub fn get_game_stats(
    game_id: &str,
    db_override: Option<PathBuf>,
) -> Result<Option<GamePerformanceStats>, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.get_game_stats(game_id).map_err(|e| e.to_string())
}

pub fn delete_session(session_id: &str, db_override: Option<PathBuf>) -> Result<bool, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.delete_session(session_id).map_err(|e| e.to_string())
}

pub fn clear_sessions(
    game_exe: Option<&str>,
    db_override: Option<PathBuf>,
) -> Result<usize, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.clear_sessions(game_exe).map_err(|e| e.to_string())
}

pub fn discover_and_save_games(db_override: Option<PathBuf>) -> Result<Vec<TrackedGame>, String> {
    let discovered = games::discover_installed_games();
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let mut db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    let mut synced = db
        .sync_discovered_games(&discovered, games::is_tracked_game_valid)
        .map_err(|e| e.to_string())?;

    // Upgrade any manual entries that had raw technical names like `DyingLightGame TheBeast x64 rwdi`
    for g in &mut synced {
        if let Some(ref ep) = g.exe_path {
            if g.display_name.contains("_x64")
                || g.display_name.contains("x64 rwdi")
                || g.display_name.contains("Win64-Shipping")
            {
                let clean = games::prettify_game_name(std::path::Path::new(ep), &g.exe_name);
                if !clean.is_empty() && clean != g.display_name {
                    g.display_name = clean;
                    let _ = db.upsert_game(g);
                }
            }
        }
    }
    db.list_games().map_err(|e| e.to_string())
}

pub fn scan_folder_and_save_games(
    folder_path: &str,
    db_override: Option<PathBuf>,
) -> Result<Vec<TrackedGame>, String> {
    let found = games::scan_custom_game_folder(std::path::Path::new(folder_path));
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    for g in &found {
        db.upsert_game(g).map_err(|e| e.to_string())?;
    }
    db.list_games().map_err(|e| e.to_string())
}

pub fn reanalyze_all_sessions(db_override: Option<PathBuf>) -> Result<usize, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let mut db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    let (_, _, display_hz, display_max_hz) = dxgi::query_primary_display_refresh();
    db.reanalyze_all_sessions(display_hz, display_max_hz)
        .map_err(|e| e.to_string())
}

pub fn clean_legacy_and_sync(db_override: Option<PathBuf>) -> Result<serde_json::Value, String> {
    let db_path = db_override
        .clone()
        .unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    let removed_sessions = db
        .prune_synthetic_sleep_sessions()
        .map_err(|e| e.to_string())?;
    drop(db);

    let synced_games = discover_and_save_games(db_override.clone())?;
    let reanalyzed = reanalyze_all_sessions(db_override)?;
    let _health = run_health_audit();
    Ok(serde_json::json!({
        "removed_synthetic_sessions": removed_sessions,
        "reanalyzed_sessions": reanalyzed,
        "games_count": synced_games.len(),
        "games": synced_games,
    }))
}

pub fn list_running_apps() -> Vec<RunningAppCandidate> {
    games::list_running_app_candidates()
}

pub fn game_settings_override_path() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA").ok().map(|local| {
        PathBuf::from(local)
            .join("FrameMD")
            .join("game_settings_db.json")
    })
}

/// Returns the bottleneck-aware Graphics Settings Impact Guide for a game (15 curated games +
/// universal 12-setting fallback), enriched with the user's latest session bottleneck profile
/// and any saved personal A/B setting measurements.
pub fn get_game_settings_guide(
    exe_name: &str,
    game_title: Option<String>,
    db_override: Option<PathBuf>,
) -> Result<GameSettingsGuideResponse, String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;

    let mut latest_bound: Option<String> = None;
    let mut latest_vram_pct: Option<f64> = None;
    if let Ok(sessions) = db.list_sessions(Some(exe_name)) {
        if let Some(first) = sessions.first() {
            if let Ok(Some(rep)) = db.get_session_report(&first.id) {
                if let Some(bn) = rep.bottleneck {
                    latest_bound = Some(bn.bound_type);
                    latest_vram_pct = bn.vram_peak_pct;
                }
            }
        }
    }

    let measurements = db.list_setting_measurements(exe_name).unwrap_or_default();
    let override_path = game_settings_override_path();
    let settings_db = framemd_core::load_game_settings_db(override_path.as_deref());
    Ok(framemd_core::resolve_game_settings_guide(
        &settings_db,
        exe_name,
        game_title.as_deref(),
        latest_bound.as_deref(),
        latest_vram_pct,
        &measurements,
    ))
}

/// Computes and persists a personal A/B setting impact measurement from two real sessions
/// ("Senin PC'nde Ölçüldü: +X FPS · %1 Low +Y%").
pub fn save_setting_ab_measurement(
    game_exe: &str,
    setting_id: &str,
    before_session_id: &str,
    after_session_id: &str,
    note: Option<String>,
    db_override: Option<PathBuf>,
) -> Result<SettingAbMeasurement, String> {
    if before_session_id == after_session_id {
        return Err("Önce ve Sonra oturumları farklı olmalıdır.".to_string());
    }
    let cmp = compare_sessions(before_session_id, after_session_id, db_override.clone())?;
    let find_metric = |k: &str| cmp.metrics.iter().find(|m| m.key == k);
    let avg_m = find_metric("avg_fps");
    let p99_m = find_metric("p99_fps");
    let st_m = find_metric("stutter_count");
    let m = SettingAbMeasurement {
        game_exe: game_exe.to_string(),
        setting_id: setting_id.to_string(),
        before_session_id: before_session_id.to_string(),
        after_session_id: after_session_id.to_string(),
        avg_fps_delta: avg_m.and_then(|x| x.delta).unwrap_or(0.0),
        avg_fps_delta_pct: avg_m.and_then(|x| x.delta_pct).unwrap_or(0.0),
        p99_fps_delta: p99_m.and_then(|x| x.delta).unwrap_or(0.0),
        p99_fps_delta_pct: p99_m.and_then(|x| x.delta_pct).unwrap_or(0.0),
        stutter_delta: st_m.and_then(|x| x.delta).unwrap_or(0.0).round() as i64,
        note: note.unwrap_or_default().trim().to_string(),
        measured_at: chrono::Utc::now().timestamp_millis(),
    };
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    db.upsert_setting_measurement(&m)
        .map_err(|e| e.to_string())?;
    Ok(m)
}

pub fn delete_setting_ab_measurement(
    game_exe: &str,
    setting_id: &str,
    db_override: Option<PathBuf>,
) -> Result<(), String> {
    let db_path = db_override.unwrap_or_else(framemd_core::db::default_db_path);
    let db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    let _ = db
        .delete_setting_measurement(game_exe, setting_id)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dxgi_presentmon_and_hw_profile_verify_safely() {
        // CI-safe: Windows GitHub runners have Basic Render Driver (DXGI) & hardware profile,
        // while sidecar/PresentMon-2.6.0-x64.exe is only present when fetched locally/in release CI.
        let adapters = dxgi::enumerate_dxgi_adapters();
        assert!(!adapters.is_empty(), "expected at least one DXGI adapter");
        if sidecar::locate_presentmon_binary().is_some() {
            sidecar::verify_presentmon_binary()
                .expect("PresentMon SHA-256 must match when present");
        }
        let prof = hw_profile::collect_hardware_profile();
        assert!(!prof.cpu_name.is_empty());
        assert!(prof.ram_total_gb > 1.0);
        assert!(prof.display_refresh_hz > 0);
    }

    #[test]
    fn service_end_to_end_pipeline_db_games_sessions_and_reanalyze() {
        let temp_db =
            std::env::temp_dir().join(format!("framemd_e2e_test_{}.db", uuid::Uuid::now_v7()));
        let added = add_game(
            "synthetic-e2e-game.exe",
            Some("Synthetic E2E Game".to_string()),
            Some("manual".to_string()),
            Some(temp_db.clone()),
        )
        .expect("add_game must succeed");
        let games = list_games(Some(temp_db.clone())).expect("list_games");
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, added.id);

        // Run 12k benchmark write+read pipeline into isolated temp DB
        let bench = recorder::run_10k_benchmark(Some(temp_db.clone())).expect("benchmark-10k");
        assert_eq!(bench.get("points").and_then(|v| v.as_u64()), Some(12_000));

        // Cleanup any leftover WAL/SHM files
        let _ = std::fs::remove_file(&temp_db);
        let _ = std::fs::remove_file(format!("{}-wal", temp_db.display()));
        let _ = std::fs::remove_file(format!("{}-shm", temp_db.display()));
    }
}
