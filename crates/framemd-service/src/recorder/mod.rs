pub mod benchmark;
pub mod capture;

pub use benchmark::{build_in_memory_stress_preview, run_10k_benchmark};
pub use capture::is_shell_or_bg_presenter;

use crate::{sidecar, win_sys};
use capture::{normalize_target_exe, run_capture_internal};
use framemd_core::{CaptureStatus, SessionReport};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use uuid::Uuid;

fn manual_lock_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local)
            .join("FrameMD")
            .join("manual_capture.lock")
    } else {
        std::env::temp_dir().join("framemd_manual_capture.lock")
    }
}

/// Checks if a manual UI/CLI capture session is currently running (so background daemon pauses cleanly).
pub fn is_manual_capture_active() -> bool {
    let p = manual_lock_path();
    if let Ok(meta) = std::fs::metadata(&p) {
        if let Ok(modified) = meta.modified() {
            if let Ok(age) = modified.elapsed() {
                if age < Duration::from_secs(7200) {
                    return true;
                }
            }
        }
        let _ = std::fs::remove_file(&p);
    }
    false
}

pub(super) struct ManualLockGuard {
    path: PathBuf,
}

impl ManualLockGuard {
    pub(super) fn acquire() -> Self {
        let path = manual_lock_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, format!("{}", std::process::id()));
        Self { path }
    }
}

impl Drop for ManualLockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Default)]
struct CaptureRuntime {
    active: bool,
    stop_flag: Option<Arc<AtomicBool>>,
    started_at: Option<Instant>,
    bookmarks: Arc<Mutex<Vec<i64>>>,
    status: Arc<Mutex<CaptureStatus>>,
    worker: Option<JoinHandle<Result<SessionReport, String>>>,
}

/// Thread-safe capture controller supporting user Start / Stop, timed benchmarks, and `Alt+F10` hotkey toggling.
pub struct ActiveCaptureManager {
    inner: Mutex<CaptureRuntime>,
}

impl Default for ActiveCaptureManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ActiveCaptureManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(CaptureRuntime::default()),
        }
    }

    pub fn status(&self) -> CaptureStatus {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut worker_done: Option<Result<SessionReport, String>> = None;
        if let Some(ref h) = guard.worker {
            if h.is_finished() {
                if let Some(handle) = guard.worker.take() {
                    worker_done = handle.join().ok();
                }
            }
        }
        if let Some(res) = worker_done {
            guard.active = false;
            guard.stop_flag = None;
            let mut st = guard.status.lock().unwrap_or_else(|e| e.into_inner());
            st.active = false;
            match res {
                Ok(rep) => {
                    st.last_completed_session_id = Some(rep.session.id);
                    st.last_error = None;
                }
                Err(e) => {
                    st.last_error = Some(e);
                }
            }
        }
        let snap = guard
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        snap
    }

    pub fn is_active(&self) -> bool {
        self.status().active
    }

    pub fn start(
        &self,
        duration_sec: Option<u64>,
        target_exe: Option<String>,
        db_override: Option<PathBuf>,
    ) -> Result<CaptureStatus, String> {
        let _ = self.status(); // Reap any finished timed session first
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.active {
            return Err("Zaten devam eden bir ölçüm var.".to_string());
        }

        let clean_target = normalize_target_exe(target_exe);
        let session_id = Uuid::now_v7().to_string();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let status_arc = Arc::new(Mutex::new(CaptureStatus {
            active: true,
            session_id: Some(session_id.clone()),
            target_exe: clean_target.clone(),
            detected_exe: clean_target.clone(),
            game_title: None,
            elapsed_ms: 0,
            duration_limit_sec: duration_sec,
            captured_frames: 0,
            current_fps: None,
            avg_fps_so_far: None,
            p99_fps_so_far: None,
            stutter_count_so_far: 0,
            bookmark_count: 0,
            in_warmup: true,
            etw_active: sidecar::verify_presentmon_binary().is_ok() && win_sys::is_etw_permitted(),
            source: "manual".to_string(),
            last_completed_session_id: None,
            last_error: None,
        }));

        let bookmarks_arc = Arc::new(Mutex::new(Vec::<i64>::new()));
        let stop_c = Arc::clone(&stop_flag);
        let status_c = Arc::clone(&status_arc);
        let bookmarks_c = Arc::clone(&bookmarks_arc);

        let handle = std::thread::spawn(move || {
            run_capture_internal(
                &session_id,
                duration_sec,
                clean_target,
                db_override,
                stop_c,
                Some(status_c),
                Some(bookmarks_c),
                "FrameMD_Live",
            )
        });

        guard.active = true;
        guard.stop_flag = Some(stop_flag);
        guard.started_at = Some(Instant::now());
        guard.bookmarks = bookmarks_arc;
        guard.status = Arc::clone(&status_arc);
        guard.worker = Some(handle);

        let snap = status_arc.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Ok(snap)
    }

    pub fn stop(&self) -> Result<Option<SessionReport>, String> {
        let (flag, handle, status_arc) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (
                guard.stop_flag.take(),
                guard.worker.take(),
                Arc::clone(&guard.status),
            )
        };
        if let Some(f) = flag {
            f.store(true, Ordering::SeqCst);
        }
        let result = match handle {
            Some(h) => match h.join() {
                Ok(inner_res) => Some(inner_res?),
                Err(_) => {
                    return Err("Ölçüm iş parçacığı beklenmedik şekilde sonlandı.".to_string())
                }
            },
            None => None,
        };
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.active = false;
            guard.stop_flag = None;
            let mut st = status_arc.lock().unwrap_or_else(|e| e.into_inner());
            st.active = false;
            if let Some(ref rep) = result {
                st.last_completed_session_id = Some(rep.session.id.clone());
                st.last_error = None;
            }
        }
        Ok(result)
    }

    /// Records an in-game `Alt+F11` stutter bookmark at the current capture offset.
    pub fn add_bookmark(&self) -> Result<u64, String> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.active {
            return Err("Aktif ölçüm bulunmuyor.".to_string());
        }
        let offset_ms = guard
            .started_at
            .map(|s| s.elapsed().as_millis() as i64)
            .unwrap_or(0);
        let count = {
            let mut bm = guard.bookmarks.lock().unwrap_or_else(|e| e.into_inner());
            bm.push(offset_ms);
            bm.len() as u64
        };
        if let Ok(mut st) = guard.status.lock() {
            st.bookmark_count = count;
        }
        Ok(count)
    }
}

/// Blocking synchronous live capture helper (used by CLI `record`).
pub fn record_live_session(
    duration_sec: u64,
    target_exe: Option<String>,
    db_override: Option<PathBuf>,
) -> Result<SessionReport, String> {
    let duration_sec = duration_sec.clamp(3, 3600);
    let session_id = Uuid::now_v7().to_string();
    let stop_flag = Arc::new(AtomicBool::new(false));
    run_capture_internal(
        &session_id,
        Some(duration_sec),
        normalize_target_exe(target_exe),
        db_override,
        stop_flag,
        None,
        None,
        "FrameMD_CLI",
    )
}
