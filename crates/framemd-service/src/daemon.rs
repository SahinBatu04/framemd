use crate::{
    config_audit, gpu_telemetry, net_probe, pdh_sys, recorder, self_telemetry, sidecar, win_sys,
};
use chrono::Utc;
use framemd_core::db::default_db_path;
use framemd_core::detector::{
    analyze_session_deep, coalesce_frame_gen_samples, detect_spikes, evaluate_user_bookmarks,
    median_f64, percentile_f64, RawFrameSample, SessionRingBuffer, TelemetrySignalWindow,
};
use framemd_core::thresholds::{
    DEFAULT_MAX_FRAME_SAMPLES, GPU_THERMAL_WARN_C, SHADER_CPU_UTIL_MIN_PCT,
    SHADER_DISK_READ_MIN_MB_S, VRAM_SPILL_FRACTION,
};
use framemd_core::{
    CaptureStatus, Finding, FrameBucket, FrameMdDb, SessionSummary, SpikeEvent, TrackedGame,
};
use framemd_ipc::{serve_named_pipe_on, JsonRpcResponse, PIPE_NAME};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Default)]
struct WatcherState {
    active_exe: Option<String>,
    active_title: Option<String>,
    active_session_id: Option<String>,
    active_started: Option<Instant>,
    active_bookmarks: Arc<Mutex<Vec<i64>>>,
    stop_active_capture: Arc<AtomicBool>,
    captured_frames: u64,
    current_fps: Option<f64>,
    avg_fps_so_far: Option<f64>,
    p99_fps_so_far: Option<f64>,
    stutter_count_so_far: u64,
    in_warmup: bool,
    last_started_notice: Option<String>,
    last_finished_summary: Option<String>,
    last_completed_session_id: Option<String>,
    restart_count: u32,
}

impl WatcherState {
    fn to_capture_status(&self) -> CaptureStatus {
        let active = self.active_exe.is_some();
        let elapsed_ms = self
            .active_started
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        let bookmark_count = self
            .active_bookmarks
            .lock()
            .map(|v| v.len() as u64)
            .unwrap_or(0);
        CaptureStatus {
            active,
            session_id: self.active_session_id.clone(),
            target_exe: self.active_exe.clone(),
            detected_exe: self.active_exe.clone(),
            game_title: self.active_title.clone(),
            elapsed_ms,
            duration_limit_sec: None,
            captured_frames: self.captured_frames,
            current_fps: self.current_fps,
            avg_fps_so_far: self.avg_fps_so_far,
            p99_fps_so_far: self.p99_fps_so_far,
            stutter_count_so_far: self.stutter_count_so_far,
            bookmark_count,
            in_warmup: self.in_warmup,
            etw_active: sidecar::verify_presentmon_binary().is_ok() && win_sys::is_etw_permitted(),
            source: "watcher".to_string(),
            last_completed_session_id: self.last_completed_session_id.clone(),
            last_error: None,
        }
    }
}

fn lock_state(m: &Mutex<WatcherState>) -> std::sync::MutexGuard<'_, WatcherState> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn daemon_log_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("FrameMD").join("daemon.log")
    } else {
        std::env::temp_dir().join("framemd_daemon.log")
    }
}

fn log_daemon_event(msg: &str) {
    let path = daemon_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 262_144 {
            let _ = std::fs::write(&path, "");
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "[{}] {msg}", Utc::now().to_rfc3339());
    }
}

/// Runs the silent background daemon under a panic-resilient watchdog supervisor:
/// - Serves hardened owner-only Named Pipe JSON-RPC on `\\.\pipe\framemd-v1`
/// - Polls every 2s with minimal footprint (~0% CPU) to detect tracked games AND built-in popular game exes
/// - Reports live watcher capture status (`service.status`) and accepts `capture.bookmark` & `capture.stop`
/// - Automatically recovers from unexpected panics/errors with bounded exponential backoff.
pub fn run_daemon() -> Result<(), String> {
    let shutdown = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(WatcherState::default()));
    log_daemon_event(&format!(
        "FrameMD daemon v{} started (etw_permitted={}, presentmon_ok={})",
        env!("CARGO_PKG_VERSION"),
        win_sys::is_etw_permitted(),
        sidecar::verify_presentmon_binary().is_ok()
    ));

    let state_rpc = Arc::clone(&state);
    let shutdown_rpc = Arc::clone(&shutdown);
    std::thread::spawn(move || {
        let mut backoff_secs = 1u64;
        while !shutdown_rpc.load(Ordering::SeqCst) {
            let state_c = Arc::clone(&state_rpc);
            let shutdown_c = Arc::clone(&shutdown_rpc);
            let started = Instant::now();
            let res = catch_unwind(AssertUnwindSafe(move || {
                serve_named_pipe_on(PIPE_NAME, Arc::clone(&shutdown_c), move |req| {
                    match req.method.as_str() {
                        "service.ping" => {
                            JsonRpcResponse::ok(req.id.clone(), json!({ "ok": true }))
                        }
                        "service.status" => {
                            let guard = lock_state(&state_c);
                            let capture_status = guard.to_capture_status();
                            JsonRpcResponse::ok(
                                req.id.clone(),
                                json!({
                                    "active_exe": guard.active_exe,
                                    "active_title": guard.active_title,
                                    "restart_count": guard.restart_count,
                                    "capture_status": capture_status,
                                }),
                            )
                        }
                        "events.poll_finished" => {
                            let mut guard = lock_state(&state_c);
                            let started_msg = guard.last_started_notice.take();
                            let finished_msg = guard.last_finished_summary.take();
                            JsonRpcResponse::ok(
                                req.id.clone(),
                                json!({
                                    "started": started_msg,
                                    "event": finished_msg,
                                    "active_title": guard.active_title,
                                    "current_fps": guard.current_fps,
                                }),
                            )
                        }
                        "capture.bookmark" => {
                            let guard = lock_state(&state_c);
                            if let (Some(_), Some(started)) =
                                (&guard.active_exe, guard.active_started)
                            {
                                let offset_ms = started.elapsed().as_millis() as i64;
                                let count = {
                                    let mut bm = guard
                                        .active_bookmarks
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    bm.push(offset_ms);
                                    bm.len() as u64
                                };
                                JsonRpcResponse::ok(
                                    req.id.clone(),
                                    json!({ "ok": true, "count": count }),
                                )
                            } else {
                                JsonRpcResponse::ok(
                                    req.id.clone(),
                                    json!({ "ok": false, "count": 0 }),
                                )
                            }
                        }
                        "capture.stop" => {
                            let guard = lock_state(&state_c);
                            if guard.active_exe.is_some() {
                                guard.stop_active_capture.store(true, Ordering::SeqCst);
                                JsonRpcResponse::ok(req.id.clone(), json!({ "stopping": true }))
                            } else {
                                JsonRpcResponse::ok(req.id.clone(), json!({ "stopping": false }))
                            }
                        }
                        "service.stop" => {
                            shutdown_c.store(true, Ordering::SeqCst);
                            let guard = lock_state(&state_c);
                            guard.stop_active_capture.store(true, Ordering::SeqCst);
                            JsonRpcResponse::ok(req.id.clone(), json!({ "stopping": true }))
                        }
                        _ => JsonRpcResponse::err(req.id.clone(), -32601, "Method not found"),
                    }
                })
            }));
            if shutdown_rpc.load(Ordering::SeqCst) {
                break;
            }
            if started.elapsed() >= Duration::from_secs(60) {
                backoff_secs = 1;
            }
            match res {
                Ok(Ok(())) => break,
                Ok(Err(e)) => log_daemon_event(&format!(
                    "IPC server error: {e}; retrying in {backoff_secs}s"
                )),
                Err(_) => log_daemon_event(&format!(
                    "IPC server panicked; restarting in {backoff_secs}s"
                )),
            }
            {
                let mut g = lock_state(&state_rpc);
                g.restart_count = g.restart_count.saturating_add(1);
            }
            std::thread::sleep(Duration::from_secs(backoff_secs));
            backoff_secs = (backoff_secs * 2).min(15);
        }
    });

    let mut watcher_backoff_secs = 1u64;
    while !shutdown.load(Ordering::SeqCst) {
        let cycle_start = Instant::now();
        let state_ref = Arc::clone(&state);
        let shutdown_ref = Arc::clone(&shutdown);
        let step = catch_unwind(AssertUnwindSafe(move || {
            run_watcher_tick(&state_ref, &shutdown_ref);
        }));
        if step.is_err() {
            log_daemon_event(&format!(
                "Watcher cycle panicked; recovering after {watcher_backoff_secs}s"
            ));
            let mut g = lock_state(&state);
            g.active_exe = None;
            g.active_title = None;
            g.active_session_id = None;
            g.active_started = None;
            g.restart_count = g.restart_count.saturating_add(1);
            drop(g);
            std::thread::sleep(Duration::from_secs(watcher_backoff_secs));
            watcher_backoff_secs = (watcher_backoff_secs * 2).min(15);
            continue;
        }
        if cycle_start.elapsed() >= Duration::from_secs(60) {
            watcher_backoff_secs = 1;
        }
        std::thread::sleep(Duration::from_secs(2));
    }

    log_daemon_event("FrameMD daemon shutting down cleanly.");
    Ok(())
}

fn find_active_game_candidate() -> Option<TrackedGame> {
    let running_procs = win_sys::enumerate_processes_nt();
    let running_lower: HashSet<String> = running_procs
        .iter()
        .map(|p| p.name.to_lowercase())
        .collect();

    // 1. Prefer explicitly tracked games in SQLite `games` table
    let tracked = load_tracked_games();
    if let Some(game) = tracked.into_iter().find(|g| {
        let low = g.exe_name.to_lowercase();
        !recorder::is_shell_or_bg_presenter(&low) && running_lower.contains(&low)
    }) {
        return Some(game);
    }

    // 2. Also recognize built-in curated popular game executables (e.g. TFT, VALORANT, CS2,
    //    Cyberpunk, GTA V, Fortnite, Apex, Elden Ring, etc.) even before manual "Add Game"
    let settings_db =
        framemd_core::load_game_settings_db(crate::game_settings_override_path().as_deref());
    for profile in &settings_db.games {
        for pat in &profile.exe_patterns {
            let low = pat.to_lowercase();
            if recorder::is_shell_or_bg_presenter(&low) {
                continue;
            }
            if let Some(proc_entry) = running_procs
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&low))
            {
                return Some(TrackedGame {
                    id: format!("auto-{}", profile.id),
                    exe_name: proc_entry.name.clone(),
                    display_name: profile.display_name.clone(),
                    exe_path: None,
                    source: "auto_watcher".to_string(),
                    icon_data_url: None,
                    gpu_preference: "system_default".to_string(),
                    added_at: Utc::now().timestamp_millis(),
                });
            }
        }
    }

    // Built-in extra Riot / Unreal client game exe aliases
    const EXTRA_KNOWN_GAMES: &[(&str, &str)] = &[
        ("tftclient-win64-shipping.exe", "Teamfight Tactics"),
        ("valorant-win64-shipping.exe", "VALORANT"),
        ("r5apex.exe", "Apex Legends"),
        ("r5apex_dx12.exe", "Apex Legends"),
        ("helldivers2.exe", "Helldivers 2"),
        ("bg3.exe", "Baldur's Gate 3"),
        ("bg3_dx11.exe", "Baldur's Gate 3"),
        ("marvel-win64-shipping.exe", "Marvel Rivals"),
        ("overwatch.exe", "Overwatch 2"),
        ("dota2.exe", "Dota 2"),
        ("rocketleague.exe", "Rocket League"),
        ("rainbowsix.exe", "Rainbow Six Siege"),
        ("rainbowsix_vulkan.exe", "Rainbow Six Siege"),
    ];
    for &(exe_low, title) in EXTRA_KNOWN_GAMES {
        if let Some(proc_entry) = running_procs
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(exe_low))
        {
            return Some(TrackedGame {
                id: format!("auto-{exe_low}"),
                exe_name: proc_entry.name.clone(),
                display_name: title.to_string(),
                exe_path: None,
                source: "auto_watcher".to_string(),
                icon_data_url: None,
                gpu_preference: "system_default".to_string(),
                added_at: Utc::now().timestamp_millis(),
            });
        }
    }

    None
}

fn run_watcher_tick(state: &Arc<Mutex<WatcherState>>, shutdown: &Arc<AtomicBool>) {
    if recorder::is_manual_capture_active() {
        return;
    }

    if let Some(game) = find_active_game_candidate() {
        let session_id = Uuid::now_v7().to_string();
        let bookmarks_arc = Arc::new(Mutex::new(Vec::<i64>::new()));
        let stop_capture = Arc::new(AtomicBool::new(false));
        log_daemon_event(&format!(
            "Detected running game '{}' ({}) -> starting watcher session {session_id}",
            game.display_name, game.exe_name
        ));
        {
            let mut guard = lock_state(state);
            guard.active_exe = Some(game.exe_name.clone());
            guard.active_title = Some(game.display_name.clone());
            guard.active_session_id = Some(session_id.clone());
            guard.active_started = Some(Instant::now());
            guard.active_bookmarks = Arc::clone(&bookmarks_arc);
            guard.stop_active_capture = Arc::clone(&stop_capture);
            guard.captured_frames = 0;
            guard.current_fps = None;
            guard.avg_fps_so_far = None;
            guard.p99_fps_so_far = None;
            guard.stutter_count_so_far = 0;
            guard.in_warmup = true;
            guard.last_started_notice = Some(format!(
                "{} otomatik izleniyor (Alt+F11 ile anlık işaretle)",
                game.display_name
            ));
        }

        match capture_until_game_exits(
            &session_id,
            &game,
            shutdown,
            &stop_capture,
            bookmarks_arc,
            state,
        ) {
            Ok((summary, saved_id)) => {
                let mut guard = lock_state(state);
                if !summary.is_empty() {
                    guard.last_finished_summary = Some(summary);
                }
                if saved_id.is_some() {
                    guard.last_completed_session_id = saved_id;
                }
                guard.active_exe = None;
                guard.active_title = None;
                guard.active_session_id = None;
                guard.active_started = None;
                guard.current_fps = None;
            }
            Err(err) => {
                log_daemon_event(&format!(
                    "Watcher capture error for {}: {err}",
                    game.exe_name
                ));
                let mut guard = lock_state(state);
                guard.active_exe = None;
                guard.active_title = None;
                guard.active_session_id = None;
                guard.active_started = None;
                guard.current_fps = None;
                drop(guard);
                // Avoid hammering PresentMon every 2s if ETW or binary fails
                std::thread::sleep(Duration::from_secs(8));
            }
        }
    }
}

fn load_tracked_games() -> Vec<TrackedGame> {
    let db_path = default_db_path();
    FrameMdDb::open(db_path)
        .and_then(|db| db.list_games())
        .unwrap_or_default()
}

fn capture_until_game_exits(
    session_id: &str,
    game: &TrackedGame,
    shutdown: &AtomicBool,
    stop_capture: &AtomicBool,
    bookmarks_arc: Arc<Mutex<Vec<i64>>>,
    state: &Arc<Mutex<WatcherState>>,
) -> Result<(String, Option<String>), String> {
    let started_at = Utc::now().timestamp_millis();
    let health = config_audit::collect_system_health();
    let config = config_audit::build_config_snapshot(session_id, &health);
    let settings = crate::load_settings();
    let net_worker = net_probe::NetworkProbeWorker::spawn(
        settings.network_probe_enabled,
        &settings.network_probe_host,
    );

    let mut pm_session = sidecar::PresentMonSession::start("FrameMD_Watcher")?;
    let mut gpu_mon = gpu_telemetry::GpuTelemetryMonitor::new();
    let mut sampler = pdh_sys::SystemSampler::new();
    let mut self_tel = self_telemetry::SelfTelemetry::new();

    let active_gpu = health
        .gpu_adapters
        .iter()
        .find(|g| g.is_discrete)
        .or_else(|| health.gpu_adapters.iter().find(|g| !g.is_software));
    let active_gpu_name = active_gpu.map(|g| g.name.clone());
    let has_discrete_gpu = health.gpu_adapters.iter().any(|g| g.is_discrete);
    let active_gpu_is_igpu = active_gpu.map(|g| !g.is_discrete).unwrap_or(false);

    let mut ring = SessionRingBuffer::new(DEFAULT_MAX_FRAME_SAMPLES);
    let mut warmup_frames: Vec<RawFrameSample> = Vec::with_capacity(2_000);
    let mut buckets: Vec<FrameBucket> = Vec::new();
    let target_lower = game.exe_name.to_lowercase();

    let start_instant = Instant::now();
    let mut last_sec = Instant::now();
    let mut sec_idx: i64 = 0;
    let mut self_cpus = Vec::new();
    let mut peak_ram = 0.0_f64;

    let mut pid_map: HashMap<u32, String> = win_sys::enumerate_processes_nt()
        .into_iter()
        .map(|p| (p.pid, p.name))
        .collect();
    // Remember EVERY PID ever owned by the target game across this session so protected
    // games (whose PresentMon `Application` column is `<unknown>` without admin) ALWAYS match
    // both live AND on trailing pipe flush after exit!
    let mut seen_target_pids: HashSet<u32> = pid_map
        .iter()
        .filter(|(_, name)| name.to_lowercase() == target_lower)
        .map(|(&pid, _)| pid)
        .collect();
    let mut missing_ticks: u32 = 0;

    let mut sec_by_swapchain: HashMap<String, Vec<(f64, Option<f64>, i64)>> = HashMap::new();
    let mut sec_gpu_util = None;
    let mut sec_vram = None;
    let mut sec_vram_total = 8192.0_f64;
    let mut sec_temp = None;
    let mut sec_throttled = false;

    while !shutdown.load(Ordering::SeqCst) && !stop_capture.load(Ordering::SeqCst) {
        if recorder::is_manual_capture_active() {
            log_daemon_event("Manual capture started; yielding watcher session cleanly.");
            break;
        }
        std::thread::sleep(Duration::from_millis(250));

        let batch = pm_session.drain_samples();
        let t_off = start_instant.elapsed().as_millis() as i64;
        let in_warmup = start_instant.elapsed() < Duration::from_secs(3);

        for s in &batch {
            let matches_name = s.application.eq_ignore_ascii_case(&game.exe_name);
            let matches_pid = seen_target_pids.contains(&s.pid);
            if matches_name || matches_pid {
                seen_target_pids.insert(s.pid);
                if in_warmup {
                    warmup_frames.push(RawFrameSample {
                        t_offset_ms: t_off,
                        frame_time_ms: s.frame_time_ms,
                        gpu_busy_ms: s.gpu_busy_ms,
                    });
                } else {
                    sec_by_swapchain
                        .entry(s.swap_chain.clone())
                        .or_default()
                        .push((s.frame_time_ms, s.gpu_busy_ms, t_off));
                }
            }
        }

        if last_sec.elapsed() >= Duration::from_millis(950) {
            last_sec = Instant::now();
            pid_map = win_sys::enumerate_processes_nt()
                .into_iter()
                .map(|p| (p.pid, p.name))
                .collect();

            let mut still_running = false;
            for (&pid, name) in &pid_map {
                if name.to_lowercase() == target_lower {
                    seen_target_pids.insert(pid);
                    still_running = true;
                }
            }
            if !still_running {
                missing_ticks += 1;
                if missing_ticks >= 2 {
                    break;
                }
            } else {
                missing_ticks = 0;
            }

            if let Some(g) = gpu_mon.sample_primary() {
                sec_gpu_util = Some(g.utilization_pct);
                sec_vram = Some(g.vram_used_mb);
                sec_vram_total = g.vram_total_mb.max(1024.0);
                sec_temp = if g.temp_c > 0.0 { Some(g.temp_c) } else { None };
                sec_throttled = !g.throttle_reasons.is_empty() || g.temp_c >= GPU_THERMAL_WARN_C;
            }

            let s = sampler.sample(Some(&game.exe_name));
            let sec_cpu = s.cpu_total_pct;
            let spill = sec_vram
                .map(|u| (u - (sec_vram_total * VRAM_SPILL_FRACTION)).max(0.0))
                .unwrap_or(0.0);
            let vram_pct = sec_vram
                .map(|u| (u / sec_vram_total) * 100.0)
                .unwrap_or(0.0);

            if !in_warmup {
                ring.push_signal(TelemetrySignalWindow {
                    t_offset_ms: t_off,
                    vram_spill_mb: spill,
                    vram_pct,
                    thermal_or_power_throttle: sec_throttled,
                    bg_cpu_proc: s.top_cpu_process.clone(),
                    dpc_pct: s.dpc_pct,
                    interrupt_pct: s.interrupt_pct,
                    disk_latency_ms: s.disk_latency_ms,
                    shader_burst_hint: s.disk_read_mb_s >= SHADER_DISK_READ_MIN_MB_S
                        && s.cpu_total_pct >= SHADER_CPU_UTIL_MIN_PCT,
                    cpu_temp_c: s.cpu_temp_c,
                    ram_available_mb: s.ram_available_mb,
                });
            }

            let (sc, sr) = self_tel.sample();
            self_cpus.push(sc);
            if sr > peak_ram {
                peak_ram = sr;
            }

            let mut inst_fps: Option<f64> = None;
            if let Some((_, primary)) = sec_by_swapchain.drain().max_by_key(|(_, vec)| vec.len()) {
                if !primary.is_empty() {
                    let mut fts = Vec::with_capacity(primary.len());
                    let mut gbs = Vec::new();
                    for &(ft, gb, ts) in &primary {
                        fts.push(ft);
                        if let Some(g) = gb {
                            gbs.push(g);
                        }
                        ring.push_frame(RawFrameSample {
                            t_offset_ms: ts,
                            frame_time_ms: ft,
                            gpu_busy_ms: gb,
                        });
                    }
                    let mean_ft = (fts.iter().sum::<f64>() / fts.len() as f64).max(0.1);
                    inst_fps = Some((1000.0 / mean_ft * 10.0).round() / 10.0);

                    let sec_raw: Vec<RawFrameSample> = primary
                        .iter()
                        .map(|&(ft, gb, ts)| RawFrameSample {
                            t_offset_ms: ts,
                            frame_time_ms: ft,
                            gpu_busy_ms: gb,
                        })
                        .collect();
                    let (coalesced_sec, _) = coalesce_frame_gen_samples(&sec_raw);
                    let bucket_fts: Vec<f64> = if coalesced_sec.is_empty() {
                        fts
                    } else {
                        coalesced_sec.iter().map(|s| s.frame_time_ms).collect()
                    };
                    let net_snap = net_worker.snapshot();
                    buckets.push(FrameBucket {
                        session_id: session_id.to_string(),
                        t_offset_ms: sec_idx * 1000,
                        ft_median_ms: (median_f64(&bucket_fts) * 100.0).round() / 100.0,
                        ft_p99_ms: (percentile_f64(&bucket_fts, 0.99) * 100.0).round() / 100.0,
                        ft_max_ms: (bucket_fts.iter().copied().fold(0.0_f64, f64::max) * 100.0)
                            .round()
                            / 100.0,
                        gpu_busy_ms: if gbs.is_empty() {
                            None
                        } else {
                            Some((median_f64(&gbs) * 100.0).round() / 100.0)
                        },
                        cpu_util_pct: Some((sec_cpu * 100.0).round() / 100.0),
                        gpu_util_pct: sec_gpu_util,
                        vram_ded_mb: sec_vram,
                        vram_shared_mb: Some((spill * 100.0).round() / 100.0),
                        gpu_temp_c: sec_temp,
                        perf_limit_pct: Some(if sec_throttled { 100.0 } else { 0.0 }),
                        net_gateway_ms: net_snap.gateway_ms,
                        net_external_ms: net_snap.external_ms,
                        net_loss_pct: net_snap.loss_pct,
                    });
                    sec_idx += 1;
                }
            }

            // Update live WatcherState so UI & System Tray show real-time capture progress
            let (raw_so_far, _) = ring.snapshot();
            let src_frames = if raw_so_far.is_empty() {
                &warmup_frames
            } else {
                &raw_so_far
            };
            let avg_so_far = if src_frames.is_empty() {
                None
            } else {
                let m = (src_frames.iter().map(|f| f.frame_time_ms).sum::<f64>()
                    / src_frames.len() as f64)
                    .max(0.1);
                Some((1000.0 / m * 10.0).round() / 10.0)
            };
            {
                let mut g = lock_state(state);
                g.captured_frames = (ring.frames_len() + warmup_frames.len()) as u64;
                g.current_fps = inst_fps.or(g.current_fps);
                g.avg_fps_so_far = avg_so_far;
                g.in_warmup = in_warmup;
            }
        }
    }

    pm_session.stop();

    for s in &pm_session.drain_samples() {
        let matches_name = s.application.eq_ignore_ascii_case(&game.exe_name);
        let matches_pid = seen_target_pids.contains(&s.pid);
        if matches_name || matches_pid {
            sec_by_swapchain
                .entry(s.swap_chain.clone())
                .or_default()
                .push((
                    s.frame_time_ms,
                    s.gpu_busy_ms,
                    start_instant.elapsed().as_millis() as i64,
                ));
        }
    }
    if let Some((_, primary)) = sec_by_swapchain.drain().max_by_key(|(_, vec)| vec.len()) {
        for &(ft, gb, ts) in &primary {
            ring.push_frame(RawFrameSample {
                t_offset_ms: ts,
                frame_time_ms: ft,
                gpu_busy_ms: gb,
            });
        }
    }

    let ended_at = Utc::now().timestamp_millis();
    let duration_ms = (ended_at - started_at).max(1);
    let (steady_samples, signals) = ring.snapshot();
    let raw_samples = if steady_samples.is_empty() {
        warmup_frames
    } else {
        steady_samples
    };
    if duration_ms < 4_000 || raw_samples.len() < 20 {
        log_daemon_event(&format!(
            "Discarded short watcher session for {} (duration={}ms, frames={}, seen_pids={:?})",
            game.exe_name,
            duration_ms,
            raw_samples.len(),
            seen_target_pids
        ));
        return Ok((String::new(), None));
    }

    let fts: Vec<f64> = raw_samples.iter().map(|s| s.frame_time_ms).collect();
    let avg_ft = (fts.iter().sum::<f64>() / fts.len() as f64).max(0.1);
    let avg_fps = (1000.0 / avg_ft * 10.0).round() / 10.0;
    let p99_fps = (1000.0 / percentile_f64(&fts, 0.99).max(0.1) * 10.0).round() / 10.0;
    let p999_fps = (1000.0 / percentile_f64(&fts, 0.999).max(0.1) * 10.0).round() / 10.0;

    let (_, fg_detected) = coalesce_frame_gen_samples(&raw_samples);
    let mut spikes: Vec<SpikeEvent> = detect_spikes(session_id, &raw_samples, &signals);
    let mut findings: Vec<Finding> = analyze_session_deep(
        session_id,
        active_gpu_is_igpu,
        active_gpu_name.as_deref(),
        has_discrete_gpu,
        health.display_refresh_hz,
        health.display_max_refresh_hz,
        Some(avg_fps),
        Some(p99_fps),
        sec_vram_total,
        fg_detected,
        &buckets,
        &spikes,
        &signals,
        &config,
    );

    let avg_self_cpu = if self_cpus.is_empty() {
        0.0
    } else {
        self_cpus.iter().sum::<f64>() / self_cpus.len() as f64
    };

    let session = SessionSummary {
        id: session_id.to_string(),
        exe_name: game.exe_name.clone(),
        game_title: Some(game.display_name.clone()),
        started_at,
        ended_at: Some(ended_at),
        duration_ms: Some(duration_ms),
        gpu_name: active_gpu_name,
        is_igpu_warning: active_gpu_is_igpu && has_discrete_gpu,
        avg_fps: Some(avg_fps),
        p99_fps: Some(p99_fps),
        p999_fps: Some(p999_fps),
        stutter_count: spikes.len() as i64,
        self_cpu_pct: Some((avg_self_cpu * 100.0).round() / 100.0),
        self_ram_mb: Some((peak_ram * 100.0).round() / 100.0),
    };

    let raw_marks = bookmarks_arc.lock().map(|v| v.clone()).unwrap_or_default();
    let mut bookmarks = evaluate_user_bookmarks(&session.id, &raw_marks, &buckets, &spikes);

    let mut db = FrameMdDb::open(default_db_path()).map_err(|e| e.to_string())?;
    db.save_full_session_with_bookmarks(
        &session,
        &buckets,
        &mut spikes,
        &mut findings,
        &config,
        &mut bookmarks,
    )
    .map_err(|e| e.to_string())?;

    log_daemon_event(&format!(
        "Saved watcher session {} for {} ({} frames, {:.1} avg FPS, {} stutters, {} bookmarks)",
        session.id,
        game.display_name,
        raw_samples.len(),
        avg_fps,
        session.stutter_count,
        bookmarks.len()
    ));

    Ok((
        format!(
            "{}: {:.0} FPS · {} takılma",
            game.display_name, avg_fps, session.stutter_count
        ),
        Some(session.id),
    ))
}
