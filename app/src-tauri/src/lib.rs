use framemd_core::{
    AppSettings, CaptureStatus, GamePerformanceStats, GameSettingsGuideResponse, HardwareProfile,
    LiveTelemetrySnapshot, RunningAppCandidate, ServiceStatus, SessionComparison, SessionReport,
    SessionSummary, SettingAbMeasurement, SystemHealthReport, TrackedGame,
};
use framemd_service::live_monitor::LiveMonitorState;
use framemd_service::recorder::ActiveCaptureManager;
use std::sync::{Arc, Mutex};
use tauri::{Manager, State};

struct AppState {
    monitor: Mutex<LiveMonitorState>,
    capture: Arc<ActiveCaptureManager>,
}

#[tauri::command]
fn get_live_snapshot(state: State<'_, AppState>) -> Result<LiveTelemetrySnapshot, String> {
    let mut guard = state
        .monitor
        .lock()
        .map_err(|_| "Monitor lock poisoned".to_string())?;
    let watcher = framemd_service::is_watcher_running();
    Ok(guard.sample(watcher))
}

#[tauri::command]
fn get_hardware_profile() -> HardwareProfile {
    framemd_service::get_hardware_profile()
}

#[tauri::command]
fn get_service_status() -> Result<ServiceStatus, String> {
    framemd_service::get_service_status(None)
}

#[tauri::command]
fn list_sessions(game_filter: Option<String>) -> Result<Vec<SessionSummary>, String> {
    framemd_service::list_sessions(game_filter, None)
}

#[tauri::command]
fn get_session_report(session_id: String) -> Result<Option<SessionReport>, String> {
    framemd_service::get_session_report(&session_id, None)
}

#[tauri::command]
fn compare_sessions(before_id: String, after_id: String) -> Result<SessionComparison, String> {
    framemd_service::compare_sessions(&before_id, &after_id, None)
}

#[tauri::command]
fn export_session_html(session_id: String, locale: String) -> Result<Option<String>, String> {
    framemd_service::export_session_html_dialog(&session_id, &locale, None)
}

#[tauri::command]
fn export_session_png(default_slug: String, png_base64: String) -> Result<Option<String>, String> {
    framemd_service::save_png_card_dialog(&default_slug, &png_base64)
}

#[tauri::command]
fn run_health_audit() -> SystemHealthReport {
    framemd_service::run_health_audit()
}

#[tauri::command]
fn record_quick_session(
    duration_sec: u64,
    target_exe: Option<String>,
) -> Result<SessionReport, String> {
    framemd_service::recorder::record_live_session(duration_sec, target_exe, None)
}

#[tauri::command]
fn start_capture(
    state: State<'_, AppState>,
    duration_sec: Option<u64>,
    target_exe: Option<String>,
) -> Result<CaptureStatus, String> {
    state.capture.start(duration_sec, target_exe, None)
}

#[tauri::command]
fn stop_capture(state: State<'_, AppState>) -> Result<Option<SessionReport>, String> {
    if state.capture.is_active() {
        return state.capture.stop();
    }
    // If background watcher daemon is actively capturing, ask it to stop and return the saved report
    if let Some(d_st) = framemd_service::query_daemon_capture_status() {
        if d_st.active {
            let sid = d_st.session_id.clone();
            let _ = framemd_service::stop_daemon_capture();
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(120));
                if let Some(ref id) = sid {
                    if let Ok(Some(rep)) = framemd_service::get_session_report(id, None) {
                        return Ok(Some(rep));
                    }
                }
                if let Some(next_st) = framemd_service::query_daemon_capture_status() {
                    if !next_st.active {
                        if let Some(done_id) = next_st.last_completed_session_id {
                            return framemd_service::get_session_report(&done_id, None);
                        }
                        break;
                    }
                }
            }
        }
    }
    Ok(None)
}

#[tauri::command]
fn get_capture_status(state: State<'_, AppState>) -> CaptureStatus {
    let manual = state.capture.status();
    if manual.active {
        return manual;
    }
    // Surface active background watcher capture seamlessly in the UI live banner
    if let Some(daemon_st) = framemd_service::query_daemon_capture_status() {
        if daemon_st.active {
            return daemon_st;
        }
        if manual.last_completed_session_id.is_none()
            && daemon_st.last_completed_session_id.is_some()
        {
            let mut merged = manual;
            merged.last_completed_session_id = daemon_st.last_completed_session_id;
            return merged;
        }
    }
    manual
}

#[tauri::command]
fn add_capture_bookmark(state: State<'_, AppState>) -> Result<u64, String> {
    if state.capture.is_active() {
        let count = state.capture.add_bookmark()?;
        if framemd_service::load_settings().bookmark_sound_enabled {
            framemd_service::win_sys::play_bookmark_beep();
        }
        return Ok(count);
    }
    if let Some(count) = framemd_service::send_daemon_bookmark() {
        if framemd_service::load_settings().bookmark_sound_enabled {
            framemd_service::win_sys::play_bookmark_beep();
        }
        return Ok(count);
    }
    Err("Aktif ölçüm bulunmuyor.".to_string())
}

#[tauri::command]
fn get_game_settings_guide(
    exe_name: String,
    game_title: Option<String>,
) -> Result<GameSettingsGuideResponse, String> {
    framemd_service::get_game_settings_guide(&exe_name, game_title, None)
}

#[tauri::command]
fn save_setting_ab_measurement(
    game_exe: String,
    setting_id: String,
    before_session_id: String,
    after_session_id: String,
    note: Option<String>,
) -> Result<SettingAbMeasurement, String> {
    framemd_service::save_setting_ab_measurement(
        &game_exe,
        &setting_id,
        &before_session_id,
        &after_session_id,
        note,
        None,
    )
}

#[tauri::command]
fn delete_setting_ab_measurement(game_exe: String, setting_id: String) -> Result<(), String> {
    framemd_service::delete_setting_ab_measurement(&game_exe, &setting_id, None)
}

#[tauri::command]
fn delete_session(session_id: String) -> Result<bool, String> {
    framemd_service::delete_session(&session_id, None)
}

#[tauri::command]
fn clear_sessions(game_exe: Option<String>) -> Result<usize, String> {
    framemd_service::clear_sessions(game_exe.as_deref(), None)
}

#[tauri::command]
fn get_settings() -> AppSettings {
    framemd_service::load_settings()
}

#[tauri::command]
fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<AppSettings, String> {
    framemd_service::save_settings(&settings)?;
    if let Ok(guard) = state.monitor.lock() {
        guard.update_network_config(settings.network_probe_enabled, &settings.network_probe_host);
    }
    Ok(settings)
}

#[tauri::command]
fn load_stress_preview() -> SessionReport {
    framemd_service::recorder::build_in_memory_stress_preview(12_000)
}

#[tauri::command]
fn list_games() -> Result<Vec<TrackedGame>, String> {
    framemd_service::list_games(None)
}

#[tauri::command]
fn pick_and_add_game() -> Result<Option<TrackedGame>, String> {
    let Some(path) = framemd_service::games::pick_exe_dialog() else {
        return Ok(None);
    };
    let game = framemd_service::add_game(&path, None, Some("manual".to_string()), None)?;
    Ok(Some(game))
}

#[tauri::command]
fn add_game_entry(
    exe_or_path: String,
    display_name: Option<String>,
    source: Option<String>,
) -> Result<TrackedGame, String> {
    framemd_service::add_game(&exe_or_path, display_name, source, None)
}

#[tauri::command]
fn remove_game(game_id: String) -> Result<(), String> {
    framemd_service::remove_game(&game_id, None)
}

#[tauri::command]
fn get_game_stats(game_id: String) -> Result<Option<GamePerformanceStats>, String> {
    framemd_service::get_game_stats(&game_id, None)
}

#[tauri::command]
fn discover_games() -> Result<Vec<TrackedGame>, String> {
    framemd_service::discover_and_save_games(None)
}

#[tauri::command]
fn scan_game_folder() -> Result<Option<Vec<TrackedGame>>, String> {
    let Some(folder) = framemd_service::games::pick_folder_dialog() else {
        return Ok(None);
    };
    let list = framemd_service::scan_folder_and_save_games(&folder, None)?;
    Ok(Some(list))
}

#[tauri::command]
fn clean_legacy_data() -> Result<serde_json::Value, String> {
    framemd_service::clean_legacy_and_sync(None)
}

#[tauri::command]
fn list_running_apps() -> Vec<RunningAppCandidate> {
    framemd_service::list_running_apps()
}

#[tauri::command]
fn toggle_watcher(enable: bool) -> Result<bool, String> {
    if enable {
        framemd_service::start_background_watcher()
    } else {
        framemd_service::stop_background_watcher()
    }
}

#[tauri::command]
fn set_startup_enabled(enable: bool) -> Result<bool, String> {
    framemd_service::set_startup_enabled(enable)
}

pub fn run() {
    let capture = Arc::new(ActiveCaptureManager::new());
    let capture_hotkey = Arc::clone(&capture);
    let capture_bookmark = Arc::clone(&capture);
    framemd_service::win_sys::spawn_global_hotkeys_thread(
        move || {
            if capture_hotkey.is_active() {
                let _ = capture_hotkey.stop();
            } else if framemd_service::query_daemon_capture_status()
                .map(|s| s.active)
                .unwrap_or(false)
            {
                let _ = framemd_service::stop_daemon_capture();
            } else {
                let _ = capture_hotkey.start(None, None, None);
            }
        },
        move || {
            let mut marked = false;
            if capture_bookmark.is_active() {
                if capture_bookmark.add_bookmark().is_ok() {
                    marked = true;
                }
            } else if framemd_service::send_daemon_bookmark().is_some() {
                marked = true;
            }
            if marked && framemd_service::load_settings().bookmark_sound_enabled {
                framemd_service::win_sys::play_bookmark_beep();
            }
        },
    );

    if let Err(err) = tauri::Builder::default()
        .manage(AppState {
            monitor: Mutex::new(LiveMonitorState::new()),
            capture,
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.capture.is_active() {
                    // Keep live manual capture running smoothly in the system tray instead of killing it
                    api.prevent_close();
                    let _ = window.hide();
                    let _ = framemd_service::ensure_tray_running(false);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_live_snapshot,
            get_hardware_profile,
            get_service_status,
            list_sessions,
            get_session_report,
            compare_sessions,
            export_session_html,
            export_session_png,
            run_health_audit,
            record_quick_session,
            start_capture,
            stop_capture,
            get_capture_status,
            add_capture_bookmark,
            get_game_settings_guide,
            save_setting_ab_measurement,
            delete_setting_ab_measurement,
            delete_session,
            clear_sessions,
            get_settings,
            save_settings,
            load_stress_preview,
            list_games,
            pick_and_add_game,
            add_game_entry,
            remove_game,
            get_game_stats,
            discover_games,
            scan_game_folder,
            clean_legacy_data,
            list_running_apps,
            toggle_watcher,
            set_startup_enabled,
        ])
        .run(tauri::generate_context!())
    {
        eprintln!("FrameMD UI runtime error: {err}");
    }
}
