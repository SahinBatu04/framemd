use super::ManualLockGuard;
use crate::{config_audit, gpu_telemetry, net_probe, pdh_sys, self_telemetry, sidecar, win_sys};
use chrono::Utc;
use framemd_core::db::default_db_path;
use framemd_core::detector::{
    analyze_session_deep, build_bottleneck_profile, build_network_summary,
    coalesce_frame_gen_samples, detect_spikes, evaluate_user_bookmarks, median_f64, percentile_f64,
    RawFrameSample, SessionRingBuffer, TelemetrySignalWindow,
};
use framemd_core::thresholds::{
    DEFAULT_MAX_FRAME_SAMPLES, GPU_THERMAL_WARN_C, SHADER_CPU_UTIL_MIN_PCT,
    SHADER_DISK_READ_MIN_MB_S, VRAM_SPILL_FRACTION,
};
use framemd_core::{
    CaptureStatus, Finding, FrameBucket, FrameMdDb, SessionReport, SessionSummary, SpikeEvent,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WARMUP_MS: u64 = 2_000;
const FOCUS_SETTLE_MS: u64 = 1_200;

pub(super) fn normalize_target_exe(target: Option<String>) -> Option<String> {
    target.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return None;
        }
        Path::new(trimmed)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .or_else(|| Some(trimmed.to_string()))
    })
}

pub fn is_shell_or_bg_presenter(lower_exe: &str) -> bool {
    matches!(
        lower_exe,
        "dwm.exe"
            | "explorer.exe"
            | "shellexperiencehost.exe"
            | "searchhost.exe"
            | "startmenuexperiencehost.exe"
            | "lockapp.exe"
            | "textinputhost.exe"
            | "applicationframehost.exe"
            | "systemsettings.exe"
            | "framemd.exe"
            | "framemd-ui.exe"
            | "framemd-app.exe"
            | "framemd-service.exe"
            | "framemd-tray.exe"
            | "msedgewebview2.exe"
            | "nvidia overlay.exe"
            | "nvidia share.exe"
            | "nvidia app.exe"
            | "gamebar.exe"
            | "gameoverlayui.exe"
            | "wallpaper32.exe"
            | "wallpaper64.exe"
            | "riotclientuxrender.exe"
            | "riotclientux.exe"
            | "riotclientservices.exe"
            | "leagueclientuxrender.exe"
            | "leagueclientux.exe"
            | "leagueclient.exe"
            | "steam.exe"
            | "steamwebhelper.exe"
            | "epicgameslauncher.exe"
            | "epicwebhelper.exe"
            | "battlenet.exe"
            | "eadesktop.exe"
            | "ealocalhostsvc.exe"
            | "ubisoftconnect.exe"
            | "upc.exe"
            | "galaxyclient.exe"
            | "xboxpcapp.exe"
            | "discord.exe"
            | "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "opera.exe"
            | "brave.exe"
            | "spotify.exe"
            | "obs64.exe"
            | "code.exe"
            | "presentmon-2.6.0-x64.exe"
            | "<unknown>"
            | ""
    )
}

fn refresh_pid_map() -> HashMap<u32, String> {
    win_sys::enumerate_processes_nt()
        .into_iter()
        .map(|p| (p.pid, p.name))
        .collect()
}

fn resolve_sample_exe(
    sample: &sidecar::PresentMonSample,
    pid_map: &HashMap<u32, String>,
) -> String {
    let app = sample.application.trim();
    if !app.is_empty() && app != "<unknown>" {
        return app.to_string();
    }
    pid_map
        .get(&sample.pid)
        .cloned()
        .unwrap_or_else(|| "<unknown>".to_string())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_capture_internal(
    session_id: &str,
    duration_sec: Option<u64>,
    target_exe: Option<String>,
    db_override: Option<PathBuf>,
    stop_flag: Arc<AtomicBool>,
    live_status: Option<Arc<Mutex<CaptureStatus>>>,
    bookmark_offsets: Option<Arc<Mutex<Vec<i64>>>>,
    pm_session_name: &str,
) -> Result<SessionReport, String> {
    let _lock = ManualLockGuard::acquire();
    let started_at = Utc::now().timestamp_millis();
    let settings = crate::load_settings();
    let net_worker = net_probe::NetworkProbeWorker::spawn(
        settings.network_probe_enabled,
        &settings.network_probe_host,
    );

    let health = config_audit::collect_system_health();
    let config = config_audit::build_config_snapshot(session_id, &health);
    let db_path = db_override.unwrap_or_else(default_db_path);
    let mut db = FrameMdDb::open(&db_path).map_err(|e| e.to_string())?;
    let known_games = db.list_games().unwrap_or_default();

    let mut pm_session = sidecar::PresentMonSession::start(pm_session_name)?;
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

    let mut pid_map = refresh_pid_map();
    let mut last_pid_refresh = Instant::now();
    let mut detected_exe: Option<String> = target_exe.clone();
    let mut target_pids: Vec<u32> = Vec::new();
    let mut seen_target_pids: HashSet<u32> = HashSet::new();
    let known_game_exes_lower: HashSet<String> = known_games
        .iter()
        .map(|g| g.exe_name.to_lowercase())
        .collect();
    let mut last_focus_gain: Option<Instant> = None;
    let mut was_focused = false;

    let mut steady_ring = SessionRingBuffer::new(DEFAULT_MAX_FRAME_SAMPLES);
    let mut warmup_frames: Vec<RawFrameSample> = Vec::with_capacity(2_000);
    let mut buckets: Vec<FrameBucket> = Vec::new();
    let mut warmup_buckets: Vec<FrameBucket> = Vec::new();

    let mut cpu_samples_for_self = Vec::new();
    let mut peak_self_ram = 0.0_f64;

    let start_instant = Instant::now();
    let duration_limit = duration_sec.map(Duration::from_secs);
    let mut last_sec_tick = Instant::now();
    let mut sec_index: i64 = 0;

    // Accumulators for the current 1-second bucket, separated by SwapChainAddress so overlays don't dilute FPS
    let mut sec_by_swapchain: HashMap<String, Vec<(f64, Option<f64>, i64)>> = HashMap::new();
    let mut sec_gpu_util = None;
    let mut sec_vram_ded = None;
    let mut sec_vram_total = 8192.0_f64;
    let mut sec_temp = None;
    let mut sec_throttled = false;

    loop {
        if stop_flag.load(Ordering::SeqCst) {
            break;
        }
        if let Some(limit) = duration_limit {
            if start_instant.elapsed() >= limit {
                break;
            }
        }

        std::thread::sleep(Duration::from_millis(200));

        if last_pid_refresh.elapsed() >= Duration::from_secs(1) {
            pid_map = refresh_pid_map();
            last_pid_refresh = Instant::now();
            if let Some(ref exe_match) = detected_exe {
                target_pids = pid_map
                    .iter()
                    .filter(|(_, name)| name.eq_ignore_ascii_case(exe_match))
                    .map(|(&pid, _)| pid)
                    .collect();
                for &p in &target_pids {
                    seen_target_pids.insert(p);
                }
            }
        }

        let fg_pid = win_sys::foreground_process_id();
        let batch = pm_session.drain_samples();
        let t_off = start_instant.elapsed().as_millis() as i64;

        // If auto-detecting target (target_exe == None), prefer:
        // 1) Any tracked game actively presenting frames (upgrading cleanly out of dwm.exe or helper apps)
        // 2) Active foreground non-shell 3D app
        // 3) Highest-rate non-shell presenter (or dwm.exe desktop fallback if no game is open)
        if target_exe.is_none() {
            let current_is_tracked = detected_exe
                .as_deref()
                .map(|d| known_game_exes_lower.contains(&d.to_lowercase()))
                .unwrap_or(false);
            let current_is_dwm_or_none = detected_exe
                .as_deref()
                .map(|d| {
                    d.eq_ignore_ascii_case("dwm.exe") || is_shell_or_bg_presenter(&d.to_lowercase())
                })
                .unwrap_or(true);

            let mut promoted_exe: Option<String> = None;

            // Check if a known tracked game is currently presenting frames
            if !current_is_tracked {
                for s in &batch {
                    let name = resolve_sample_exe(s, &pid_map);
                    if known_game_exes_lower.contains(&name.to_lowercase()) {
                        promoted_exe = Some(name);
                        break;
                    }
                }
            }

            if promoted_exe.is_none() && current_is_dwm_or_none {
                let fg_candidate = fg_pid.and_then(|pid| pid_map.get(&pid)).cloned();
                if let Some(ref fg_name) = fg_candidate {
                    let fg_lower = fg_name.to_lowercase();
                    if !is_shell_or_bg_presenter(&fg_lower)
                        && batch
                            .iter()
                            .any(|s| resolve_sample_exe(s, &pid_map).eq_ignore_ascii_case(fg_name))
                    {
                        promoted_exe = Some(fg_name.clone());
                    }
                }
            }

            if promoted_exe.is_none() && current_is_dwm_or_none {
                let mut counts: HashMap<String, usize> = HashMap::new();
                for s in &batch {
                    let name = resolve_sample_exe(s, &pid_map);
                    if !is_shell_or_bg_presenter(&name.to_lowercase()) {
                        *counts.entry(name).or_insert(0) += 1;
                    }
                }
                if let Some((best_app, _)) = counts.into_iter().max_by_key(|(_, c)| *c) {
                    promoted_exe = Some(best_app);
                }
            }

            if let Some(new_exe) = promoted_exe {
                let switching_from_desktop = detected_exe
                    .as_deref()
                    .map(|d| !d.eq_ignore_ascii_case(&new_exe))
                    .unwrap_or(false);
                if switching_from_desktop && !current_is_tracked {
                    // Discard desktop/lobby preamble samples so the game report stays pure
                    steady_ring = SessionRingBuffer::new(DEFAULT_MAX_FRAME_SAMPLES);
                    warmup_frames.clear();
                    buckets.clear();
                    warmup_buckets.clear();
                    sec_by_swapchain.clear();
                    seen_target_pids.clear();
                    sec_index = 0;
                }
                detected_exe = Some(new_exe);
            }

            if detected_exe.is_none()
                && target_exe.is_none()
                && start_instant.elapsed().as_millis() >= 1_500
                && batch
                    .iter()
                    .any(|s| resolve_sample_exe(s, &pid_map).eq_ignore_ascii_case("dwm.exe"))
            {
                detected_exe = Some("dwm.exe".to_string());
            }

            if let Some(ref exe_match) = detected_exe {
                target_pids = pid_map
                    .iter()
                    .filter(|(_, name)| name.eq_ignore_ascii_case(exe_match))
                    .map(|(&pid, _)| pid)
                    .collect();
                for &p in &target_pids {
                    seen_target_pids.insert(p);
                }
            }
        }

        // Track focus & Alt+Tab warm-up
        let active_target_is_game = detected_exe
            .as_deref()
            .map(|d| !is_shell_or_bg_presenter(&d.to_lowercase()))
            .unwrap_or(false);
        let focused_now = match (fg_pid, target_pids.is_empty()) {
            (Some(fg), false) => target_pids.contains(&fg),
            _ => !active_target_is_game,
        };
        if focused_now && !was_focused {
            last_focus_gain = Some(Instant::now());
        }
        was_focused = focused_now;

        let in_initial_warmup = (t_off as u64) < WARMUP_MS && target_exe.is_some();
        let in_focus_settle = active_target_is_game
            && (!focused_now
                || last_focus_gain
                    .map(|g| g.elapsed() < Duration::from_millis(FOCUS_SETTLE_MS))
                    .unwrap_or(false));
        let in_warmup = in_initial_warmup || in_focus_settle;

        // Filter PresentMon samples matching active target executable
        if let Some(ref target_name) = detected_exe {
            for s in &batch {
                let sample_exe = resolve_sample_exe(s, &pid_map);
                if sample_exe.eq_ignore_ascii_case(target_name)
                    || (!target_pids.is_empty() && target_pids.contains(&s.pid))
                    || seen_target_pids.contains(&s.pid)
                {
                    seen_target_pids.insert(s.pid);
                    sec_by_swapchain
                        .entry(s.swap_chain.clone())
                        .or_default()
                        .push((s.frame_time_ms, s.gpu_busy_ms, t_off));
                }
            }
        }

        // Sample hardware sensors & finalize 1-second bucket
        if last_sec_tick.elapsed() >= Duration::from_millis(950) {
            last_sec_tick = Instant::now();

            if let Some(gm) = gpu_mon.sample_primary() {
                sec_gpu_util = Some(gm.utilization_pct);
                sec_vram_ded = Some(gm.vram_used_mb);
                sec_vram_total = gm.vram_total_mb.max(1024.0);
                sec_temp = if gm.temp_c > 0.0 {
                    Some(gm.temp_c)
                } else {
                    None
                };
                sec_throttled = !gm.throttle_reasons.is_empty() || gm.temp_c >= GPU_THERMAL_WARN_C;
            }

            let excl = detected_exe.as_deref();
            let sys_sample = sampler.sample(excl);
            let sec_cpu = sys_sample.cpu_total_pct;
            let spill_mb = sec_vram_ded
                .map(|used| (used - (sec_vram_total * VRAM_SPILL_FRACTION)).max(0.0))
                .unwrap_or(0.0);
            let vram_pct = sec_vram_ded
                .map(|used| (used / sec_vram_total) * 100.0)
                .unwrap_or(0.0);
            let sec_vram_shared = Some(spill_mb);

            if !in_warmup {
                steady_ring.push_signal(TelemetrySignalWindow {
                    t_offset_ms: t_off,
                    vram_spill_mb: spill_mb,
                    vram_pct,
                    thermal_or_power_throttle: sec_throttled,
                    bg_cpu_proc: sys_sample.top_cpu_process.clone(),
                    dpc_pct: sys_sample.dpc_pct,
                    interrupt_pct: sys_sample.interrupt_pct,
                    disk_latency_ms: sys_sample.disk_latency_ms,
                    shader_burst_hint: sys_sample.disk_read_mb_s >= SHADER_DISK_READ_MIN_MB_S
                        && sys_sample.cpu_total_pct >= SHADER_CPU_UTIL_MIN_PCT,
                    cpu_temp_c: sys_sample.cpu_temp_c,
                    ram_available_mb: sys_sample.ram_available_mb,
                });
            }

            let (scpu, sram) = self_tel.sample();
            cpu_samples_for_self.push(scpu);
            if sram > peak_self_ram {
                peak_self_ram = sram;
            }

            // Pick the primary SwapChain with the highest present count in this 1-second window
            let primary_frames = sec_by_swapchain
                .drain()
                .max_by_key(|(_, vec)| vec.len())
                .map(|(_, vec)| vec)
                .unwrap_or_default();

            let mut inst_fps_this_sec: Option<f64> = None;
            if !primary_frames.is_empty() {
                let mut fts: Vec<f64> = Vec::with_capacity(primary_frames.len());
                let mut gbs: Vec<f64> = Vec::new();
                for &(ft, gb, ts) in &primary_frames {
                    fts.push(ft);
                    if let Some(g) = gb {
                        gbs.push(g);
                    }
                    let sample_obj = RawFrameSample {
                        t_offset_ms: ts,
                        frame_time_ms: ft,
                        gpu_busy_ms: gb,
                    };
                    if in_warmup {
                        warmup_frames.push(sample_obj);
                    } else {
                        steady_ring.push_frame(sample_obj);
                    }
                }

                let mean_ft = (fts.iter().sum::<f64>() / fts.len() as f64).max(0.1);
                inst_fps_this_sec = Some(round2(1000.0 / mean_ft));
                let raw_sec_samples: Vec<RawFrameSample> = primary_frames
                    .iter()
                    .map(|&(ft, gb, ts)| RawFrameSample {
                        t_offset_ms: ts,
                        frame_time_ms: ft,
                        gpu_busy_ms: gb,
                    })
                    .collect();
                let (coalesced_sec, _) = coalesce_frame_gen_samples(&raw_sec_samples);
                let bucket_fts: Vec<f64> = if coalesced_sec.is_empty() {
                    fts.clone()
                } else {
                    coalesced_sec.iter().map(|s| s.frame_time_ms).collect()
                };
                let ft_med = median_f64(&bucket_fts);
                let ft_p99 = percentile_f64(&bucket_fts, 0.99);
                let ft_max = bucket_fts.iter().copied().fold(0.0_f64, f64::max);
                let gpu_busy = if gbs.is_empty() {
                    None
                } else {
                    Some(median_f64(&gbs))
                };

                let net_snap = net_worker.snapshot();
                let bucket = FrameBucket {
                    session_id: session_id.to_string(),
                    t_offset_ms: sec_index * 1000,
                    ft_median_ms: round2(ft_med),
                    ft_p99_ms: round2(ft_p99),
                    ft_max_ms: round2(ft_max),
                    gpu_busy_ms: gpu_busy.map(round2),
                    cpu_util_pct: Some(round2(sec_cpu)),
                    gpu_util_pct: sec_gpu_util.map(round2),
                    vram_ded_mb: sec_vram_ded.map(round2),
                    vram_shared_mb: sec_vram_shared.map(round2),
                    gpu_temp_c: sec_temp.map(round2),
                    perf_limit_pct: Some(if sec_throttled { 100.0 } else { 0.0 }),
                    net_gateway_ms: net_snap.gateway_ms,
                    net_external_ms: net_snap.external_ms,
                    net_loss_pct: net_snap.loss_pct,
                };
                if in_warmup {
                    warmup_buckets.push(bucket);
                } else {
                    buckets.push(bucket);
                    sec_index += 1;
                }
            }

            if let Some(ref status_arc) = live_status {
                let (raw_so_far, _) = steady_ring.snapshot();
                let source_frames = if raw_so_far.is_empty() {
                    &warmup_frames
                } else {
                    &raw_so_far
                };
                let (avg_so_far, p99_so_far) = compute_fps_metrics(source_frames);
                let total_cnt = (steady_ring.frames_len() + warmup_frames.len()) as u64;

                let resolved_title = detected_exe.as_ref().and_then(|exe| {
                    known_games
                        .iter()
                        .find(|g| g.exe_name.eq_ignore_ascii_case(exe))
                        .map(|g| g.display_name.clone())
                });

                if let Ok(mut st) = status_arc.lock() {
                    st.elapsed_ms = start_instant.elapsed().as_millis() as u64;
                    st.detected_exe = detected_exe.clone();
                    st.game_title = resolved_title;
                    st.captured_frames = total_cnt;
                    st.current_fps = inst_fps_this_sec.or(st.current_fps);
                    st.avg_fps_so_far = avg_so_far;
                    st.p99_fps_so_far = p99_so_far;
                    st.in_warmup = in_warmup;
                }
            }
        }
    }

    pm_session.stop();

    // Drain any final buffered PresentMon CSV frames flushed on graceful shutdown
    let trailing = pm_session.drain_samples();
    if !trailing.is_empty() {
        pid_map = refresh_pid_map();
        if detected_exe.is_none() && target_exe.is_none() {
            let mut counts: HashMap<String, usize> = HashMap::new();
            for s in &trailing {
                let name = resolve_sample_exe(s, &pid_map);
                if !is_shell_or_bg_presenter(&name.to_lowercase()) {
                    *counts.entry(name).or_insert(0) += 1;
                }
            }
            detected_exe = counts
                .into_iter()
                .max_by_key(|(_, c)| *c)
                .map(|(n, _)| n)
                .or_else(|| {
                    trailing
                        .iter()
                        .map(|s| resolve_sample_exe(s, &pid_map))
                        .find(|n| n.eq_ignore_ascii_case("dwm.exe"))
                });
        }
        if let Some(ref target_name) = detected_exe {
            let pids: Vec<u32> = pid_map
                .iter()
                .filter(|(_, n)| n.eq_ignore_ascii_case(target_name))
                .map(|(&pid, _)| pid)
                .collect();
            let t_end = start_instant.elapsed().as_millis() as i64;
            for s in &trailing {
                let sample_exe = resolve_sample_exe(s, &pid_map);
                if sample_exe.eq_ignore_ascii_case(target_name)
                    || (!pids.is_empty() && pids.contains(&s.pid))
                    || seen_target_pids.contains(&s.pid)
                {
                    sec_by_swapchain
                        .entry(s.swap_chain.clone())
                        .or_default()
                        .push((s.frame_time_ms, s.gpu_busy_ms, t_end));
                }
            }
        }
    }

    if let Some((_, leftover_primary)) = sec_by_swapchain.drain().max_by_key(|(_, vec)| vec.len()) {
        if !leftover_primary.is_empty() {
            let mut fts = Vec::with_capacity(leftover_primary.len());
            let mut gbs = Vec::new();
            for &(ft, gb, ts) in &leftover_primary {
                fts.push(ft);
                if let Some(g) = gb {
                    gbs.push(g);
                }
                steady_ring.push_frame(RawFrameSample {
                    t_offset_ms: ts,
                    frame_time_ms: ft,
                    gpu_busy_ms: gb,
                });
            }
            let net_snap = net_worker.snapshot();
            buckets.push(FrameBucket {
                session_id: session_id.to_string(),
                t_offset_ms: sec_index * 1000,
                ft_median_ms: round2(median_f64(&fts)),
                ft_p99_ms: round2(percentile_f64(&fts, 0.99)),
                ft_max_ms: round2(fts.iter().copied().fold(0.0_f64, f64::max)),
                gpu_busy_ms: if gbs.is_empty() {
                    None
                } else {
                    Some(round2(median_f64(&gbs)))
                },
                cpu_util_pct: None,
                gpu_util_pct: sec_gpu_util.map(round2),
                vram_ded_mb: sec_vram_ded.map(round2),
                vram_shared_mb: None,
                gpu_temp_c: sec_temp.map(round2),
                perf_limit_pct: Some(if sec_throttled { 100.0 } else { 0.0 }),
                net_gateway_ms: net_snap.gateway_ms,
                net_external_ms: net_snap.external_ms,
                net_loss_pct: net_snap.loss_pct,
            });
        }
    }

    let (steady_samples, signals) = steady_ring.snapshot();
    let use_steady = !steady_samples.is_empty();
    let final_samples = if use_steady {
        steady_samples
    } else {
        warmup_frames
    };
    let final_buckets = if !buckets.is_empty() {
        buckets
    } else {
        // Re-index warmup buckets cleanly from t = 0
        warmup_buckets
            .into_iter()
            .enumerate()
            .map(|(i, mut b)| {
                b.t_offset_ms = (i as i64) * 1000;
                b
            })
            .collect()
    };

    if final_samples.is_empty() {
        return Err(match target_exe {
            Some(exe) => format!(
                "{exe} için hiç kare (frame) yakalanamadı. Oyunu başlatıp oyun sahnesine girdikten sonra ölçümü başlatın."
            ),
            None => "Aktif 3D oyun karesi algılanamadı. Önce oyunu açıp oyun sahnesine girin, ardından Ölçümü Başlat'a basın veya oyun içinde Alt+F10 kullanın.".to_string(),
        });
    }

    let final_exe = detected_exe.unwrap_or_else(|| "dwm.exe".to_string());
    let matched_game_title = known_games
        .into_iter()
        .find(|g| g.exe_name.eq_ignore_ascii_case(&final_exe))
        .map(|g| g.display_name);

    let game_title = matched_game_title.or_else(|| {
        if final_exe.eq_ignore_ascii_case("dwm.exe") {
            Some("Masaüstü Görünümü (Oyun Açık Değil)".to_string())
        } else {
            Some(
                Path::new(&final_exe)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| final_exe.clone()),
            )
        }
    });

    let ended_at = Utc::now().timestamp_millis();
    let duration_ms = (ended_at - started_at).max(1);

    let (avg_fps, p99_fps, p999_fps) = compute_full_fps_metrics(&final_samples);
    let (_, fg_detected) = coalesce_frame_gen_samples(&final_samples);

    let mut spikes: Vec<SpikeEvent> = if use_steady {
        detect_spikes(session_id, &final_samples, &signals)
    } else {
        Vec::new()
    };

    let mut findings: Vec<Finding> = analyze_session_deep(
        session_id,
        active_gpu_is_igpu,
        active_gpu_name.as_deref(),
        has_discrete_gpu,
        health.display_refresh_hz,
        health.display_max_refresh_hz,
        avg_fps,
        p99_fps,
        sec_vram_total,
        fg_detected,
        &final_buckets,
        &spikes,
        &signals,
        &config,
    );

    let bottleneck = Some(build_bottleneck_profile(
        avg_fps,
        p99_fps,
        &final_buckets,
        &spikes,
        &signals,
        sec_vram_total,
        fg_detected,
    ));

    let avg_self_cpu = if cpu_samples_for_self.is_empty() {
        0.0
    } else {
        cpu_samples_for_self.iter().sum::<f64>() / cpu_samples_for_self.len() as f64
    };

    let session = SessionSummary {
        id: session_id.to_string(),
        exe_name: final_exe,
        game_title,
        started_at,
        ended_at: Some(ended_at),
        duration_ms: Some(duration_ms),
        gpu_name: active_gpu_name,
        is_igpu_warning: active_gpu_is_igpu && has_discrete_gpu,
        avg_fps,
        p99_fps,
        p999_fps,
        stutter_count: spikes.len() as i64,
        self_cpu_pct: Some(round2(avg_self_cpu)),
        self_ram_mb: Some(round2(peak_self_ram)),
    };

    let raw_marks: Vec<i64> = bookmark_offsets
        .and_then(|arc| arc.lock().ok().map(|v| v.clone()))
        .unwrap_or_default();
    let mut bookmarks = evaluate_user_bookmarks(session_id, &raw_marks, &final_buckets, &spikes);
    let network_summary = build_network_summary(&final_buckets, &settings.network_probe_host);

    db.save_full_session_with_bookmarks(
        &session,
        &final_buckets,
        &mut spikes,
        &mut findings,
        &config,
        &mut bookmarks,
    )
    .map_err(|e| e.to_string())?;

    Ok(SessionReport {
        session,
        frame_buckets: final_buckets,
        spike_events: spikes,
        findings,
        config_snapshot: Some(config),
        bottleneck,
        bookmarks,
        network_summary,
    })
}

fn compute_fps_metrics(samples: &[RawFrameSample]) -> (Option<f64>, Option<f64>) {
    if samples.is_empty() {
        return (None, None);
    }
    let fts: Vec<f64> = samples.iter().map(|s| s.frame_time_ms).collect();
    let avg_ft = (fts.iter().sum::<f64>() / fts.len() as f64).max(0.1);
    let p99_ft = percentile_f64(&fts, 0.99).max(0.1);
    (Some(round2(1000.0 / avg_ft)), Some(round2(1000.0 / p99_ft)))
}

fn compute_full_fps_metrics(samples: &[RawFrameSample]) -> (Option<f64>, Option<f64>, Option<f64>) {
    if samples.is_empty() {
        return (None, None, None);
    }
    let fts: Vec<f64> = samples.iter().map(|s| s.frame_time_ms).collect();
    let avg_ft = (fts.iter().sum::<f64>() / fts.len() as f64).max(0.1);
    let p99_ft = percentile_f64(&fts, 0.99).max(0.1);
    let p999_ft = percentile_f64(&fts, 0.999).max(0.1);
    (
        Some(round2(1000.0 / avg_ft)),
        Some(round2(1000.0 / p99_ft)),
        Some(round2(1000.0 / p999_ft)),
    )
}

pub(super) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::is_shell_or_bg_presenter;

    #[test]
    fn shell_and_lobby_filter_blocks_clients_and_allows_real_games() {
        assert!(is_shell_or_bg_presenter("leagueclientuxrender.exe"));
        assert!(is_shell_or_bg_presenter("riotclientuxrender.exe"));
        assert!(is_shell_or_bg_presenter("discord.exe"));
        assert!(is_shell_or_bg_presenter("chrome.exe"));
        assert!(is_shell_or_bg_presenter("dwm.exe"));
        assert!(!is_shell_or_bg_presenter("league of legends.exe"));
        assert!(!is_shell_or_bg_presenter("tftclient-win64-shipping.exe"));
        assert!(!is_shell_or_bg_presenter(
            "dyinglightgame_thebeast_x64_rwdi.exe"
        ));
        assert!(!is_shell_or_bg_presenter("cs2.exe"));
    }
}
