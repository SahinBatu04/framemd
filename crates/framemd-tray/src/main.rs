#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    FindWindowW, GetCursorPos, LoadIconW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetTimer, ShowWindow, TrackPopupMenu, TranslateMessage, MF_STRING, MSG, SW_RESTORE, SW_SHOW,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

const WM_TRAYICON: u32 = WM_APP + 1;
const CMD_OPEN_UI: usize = 1001;
const CMD_TOGGLE_WATCHER: usize = 1002;
const CMD_EXIT: usize = 1003;
const TIMER_POLL_EVENTS: usize = 1;
static WATCHER_DESIRED: AtomicBool = AtomicBool::new(true);
static CONSECUTIVE_PIPE_MISSES: AtomicU32 = AtomicU32::new(0);

fn to_wide_fixed<const N: usize>(s: &str) -> [u16; N] {
    let mut arr = [0u16; N];
    for (i, ch) in s.encode_utf16().take(N - 1).enumerate() {
        arr[i] = ch;
    }
    arr
}

/// Restores an existing `FrameMD` window even when hidden to the tray (`window.hide()`),
/// preventing duplicate UI instances and preserving active live captures.
fn restore_existing_ui_window() -> bool {
    let title: Vec<u16> = "FrameMD\0".encode_utf16().collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
                return true;
            }
        }
    }
    false
}

fn show_or_spawn_ui() {
    if restore_existing_ui_window() {
        return;
    }
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let ui = dir.join("framemd-ui.exe");
            if ui.is_file() {
                let _ = Command::new(ui).current_dir(dir).spawn();
            }
        }
    }
}

fn ensure_daemon_running() {
    if framemd_ipc::is_pipe_alive() {
        return;
    }
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let svc = dir.join("framemd-service.exe");
            if svc.is_file() {
                let _ = Command::new(svc)
                    .arg("daemon")
                    .current_dir(dir)
                    .creation_flags(0x0800_0000)
                    .spawn();
            }
        }
    }
}

fn update_tooltip(hwnd: HWND, text: &str) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_TIP,
        szTip: to_wide_fixed::<128>(text),
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn show_balloon(hwnd: HWND, title: &str, body: &str) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_INFO,
        szInfo: to_wide_fixed::<256>(body),
        szInfoTitle: to_wide_fixed::<64>(title),
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            let event = lparam.0 as u32;
            if event == WM_LBUTTONDBLCLK || event == WM_LBUTTONUP {
                show_or_spawn_ui();
            } else if event == WM_RBUTTONUP {
                if let Ok(menu) = CreatePopupMenu() {
                    let open_lbl: Vec<u16> =
                        "FrameMD Penceresini Göster / Aç\0".encode_utf16().collect();
                    let watch_lbl: Vec<u16> = if framemd_ipc::is_pipe_alive() {
                        "Otomatik İzleyici: Aktif (Durdur)\0"
                    } else {
                        "Otomatik İzleyiciyi Başlat\0"
                    }
                    .encode_utf16()
                    .collect();
                    let exit_lbl: Vec<u16> = "Tepsiden Çık\0".encode_utf16().collect();

                    let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_UI, PCWSTR(open_lbl.as_ptr()));
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        CMD_TOGGLE_WATCHER,
                        PCWSTR(watch_lbl.as_ptr()),
                    );
                    let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, PCWSTR(exit_lbl.as_ptr()));

                    let mut pt = windows::Win32::Foundation::POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = TrackPopupMenu(
                        menu,
                        TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        None,
                    );
                    let _ = DestroyMenu(menu);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            if cmd == CMD_OPEN_UI {
                show_or_spawn_ui();
            } else if cmd == CMD_TOGGLE_WATCHER {
                if framemd_ipc::is_pipe_alive() {
                    WATCHER_DESIRED.store(false, Ordering::SeqCst);
                    let _ = framemd_ipc::call_named_pipe("service.stop", serde_json::json!({}));
                    update_tooltip(hwnd, "FrameMD — Otomatik İzleyici Kapalı");
                } else {
                    WATCHER_DESIRED.store(true, Ordering::SeqCst);
                    CONSECUTIVE_PIPE_MISSES.store(0, Ordering::SeqCst);
                    ensure_daemon_running();
                    update_tooltip(hwnd, "FrameMD — Otomatik İzleyici Aktif");
                }
            } else if cmd == CMD_EXIT {
                WATCHER_DESIRED.store(false, Ordering::SeqCst);
                let _ = framemd_ipc::call_named_pipe("service.stop", serde_json::json!({}));
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_POLL_EVENTS {
                match framemd_ipc::call_named_pipe("events.poll_finished", serde_json::json!({})) {
                    Ok(val) => {
                        CONSECUTIVE_PIPE_MISSES.store(0, Ordering::SeqCst);
                        if let Some(started) = val.get("started").and_then(|v| v.as_str()) {
                            if !started.is_empty() {
                                show_balloon(hwnd, "FrameMD Otomatik İzleme Başladı", started);
                            }
                        }
                        if let Some(ev) = val.get("event").and_then(|v| v.as_str()) {
                            if !ev.is_empty() {
                                show_balloon(hwnd, "FrameMD Oturum Raporu Hazır", ev);
                            }
                        }
                        if let Some(title) = val.get("active_title").and_then(|v| v.as_str()) {
                            let tip = match val.get("current_fps").and_then(|v| v.as_f64()) {
                                Some(fps) => format!("FrameMD — Kayıtta: {title} ({fps:.0} FPS)"),
                                None => format!("FrameMD — Kayıtta: {title}"),
                            };
                            update_tooltip(hwnd, &tip);
                        } else {
                            update_tooltip(hwnd, "FrameMD — Otomatik İzleyici Aktif");
                        }
                    }
                    Err(_) if WATCHER_DESIRED.load(Ordering::SeqCst) => {
                        // Watchdog supervision: respawn background daemon if unreachable for ~12s
                        let misses = CONSECUTIVE_PIPE_MISSES.fetch_add(1, Ordering::SeqCst) + 1;
                        if misses >= 3 {
                            CONSECUTIVE_PIPE_MISSES.store(0, Ordering::SeqCst);
                            ensure_daemon_running();
                        }
                    }
                    Err(_) => {
                        update_tooltip(hwnd, "FrameMD — Sistem Tepsisinde Çalışıyor");
                    }
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let ui_tray_only = std::env::args().any(|a| a == "--ui-tray");
    if ui_tray_only {
        WATCHER_DESIRED.store(false, Ordering::SeqCst);
    } else {
        ensure_daemon_running();
    }

    let hinstance = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let class_name: Vec<u16> = "FrameMDTrayClass\0".encode_utf16().collect();

    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
    }
    .unwrap_or_default();

    #[allow(clippy::manual_dangling_ptr)]
    let icon = unsafe { LoadIconW(hinstance, PCWSTR(1usize as *const u16)) }.unwrap_or_default();
    let initial_tip = if ui_tray_only {
        "FrameMD — Canlı Ölçüm Arka Planda Devam Ediyor"
    } else {
        "FrameMD — Otomatik İzleyici Aktif"
    };
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: icon,
        szTip: to_wide_fixed::<128>(initial_tip),
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        SetTimer(hwnd, TIMER_POLL_EVENTS, 4000, None);
    }
    if ui_tray_only {
        show_balloon(
            hwnd,
            "FrameMD Sistem Tepsisinde",
            "Canlı oyun ölçümü arka planda devam ediyor. Pencereyi açmak için simgeye tıklayın veya Alt+F10 ile durdurun.",
        );
    }

    let mut msg = MSG::default();
    unsafe {
        while windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

#[allow(dead_code)]
fn _unused_path(_: PathBuf) {}
