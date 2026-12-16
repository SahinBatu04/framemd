#![windows_subsystem = "windows"]

use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

const APP_BYTES: &[u8] = include_bytes!(env!("FRAMEMD_APP_BIN"));
const SVC_BYTES: &[u8] = include_bytes!(env!("FRAMEMD_SVC_BIN"));
const TRAY_BYTES: &[u8] = include_bytes!(env!("FRAMEMD_TRAY_BIN"));
const WV2_BYTES: &[u8] = include_bytes!(env!("FRAMEMD_WV2_DLL"));
const PRESENTMON_BYTES: &[u8] = include_bytes!(env!("FRAMEMD_PRESENTMON_BIN"));

#[link(name = "user32")]
extern "system" {
    fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
    fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
    fn SetForegroundWindow(h_wnd: isize) -> i32;
}

fn try_focus_existing_window() -> bool {
    let title: Vec<u16> = "FrameMD\0".encode_utf16().collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            ShowWindow(hwnd, 5); // SW_SHOW (restores window even if hidden to tray)
            ShowWindow(hwnd, 9); // SW_RESTORE
            SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

fn ensure_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() == bytes.len() as u64 {
            return Ok(());
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn main() {
    if try_focus_existing_window() {
        return;
    }

    let hash = hex::encode(Sha256::digest(APP_BYTES));
    let short_hash = &hash[..12];

    let base_dir = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let runtime_dir = base_dir.join("FrameMD").join("runtime").join(format!(
        "v{}-{}",
        env!("CARGO_PKG_VERSION"),
        short_hash
    ));

    let ui_exe = runtime_dir.join("framemd-ui.exe");
    let svc_exe = runtime_dir.join("framemd-service.exe");
    let tray_exe = runtime_dir.join("framemd-tray.exe");
    let wv2_dll = runtime_dir.join("WebView2Loader.dll");
    let pm_exe = runtime_dir.join("sidecar").join("PresentMon-2.6.0-x64.exe");

    if ensure_file(&ui_exe, APP_BYTES).is_err()
        || ensure_file(&svc_exe, SVC_BYTES).is_err()
        || ensure_file(&tray_exe, TRAY_BYTES).is_err()
        || (!WV2_BYTES.is_empty() && ensure_file(&wv2_dll, WV2_BYTES).is_err())
        || ensure_file(&pm_exe, PRESENTMON_BYTES).is_err()
    {
        return;
    }

    let _ = Command::new(&ui_exe).current_dir(&runtime_dir).spawn();
}
