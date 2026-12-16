use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, FILETIME, HANDLE};
use windows::Win32::Security::{
    CheckTokenMembership, CreateWellKnownSid, WinBuiltinPerfLoggingUsersSid, PSID,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{
    GetNativeSystemInfo, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, GetSystemTimes, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, MSG, WM_HOTKEY,
};

#[link(name = "user32")]
extern "system" {
    fn RegisterHotKey(hwnd: isize, id: i32, fs_modifiers: u32, vk: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn Beep(dw_freq: u32, dw_duration: u32) -> i32;
}

/// Plays a short, unobtrusive confirmation tone (`880 Hz`, `55 ms`) on a detached thread
/// when the user marks an in-game stutter via `Alt+F11` — zero focus steal, zero overlay.
pub fn play_bookmark_beep() {
    std::thread::spawn(|| unsafe {
        let _ = Beep(880, 55);
    });
}

/// Registers safe OS-level `Alt+F10` (toggle capture) and `Alt+F11` (mark stutter bookmark)
/// hotkeys on a background message thread — ZERO `SetWindowsHookEx` / zero keyboard hooks
/// (100% Vanguard-safe).
pub fn spawn_global_hotkeys_thread<F1, F2>(on_toggle_capture: F1, on_bookmark: F2)
where
    F1: Fn() + Send + 'static,
    F2: Fn() + Send + 'static,
{
    std::thread::spawn(move || {
        // MOD_ALT (0x0001) | MOD_NOREPEAT (0x4000)
        // VK_F10 = 0x79 (ID 1), VK_F11 = 0x7A (ID 2)
        let ok_f10 = unsafe { RegisterHotKey(0, 1, 0x4001, 0x79) } != 0;
        let ok_f11 = unsafe { RegisterHotKey(0, 2, 0x4001, 0x7A) } != 0;
        if !ok_f10 && !ok_f11 {
            return;
        }
        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    match msg.wParam.0 {
                        1 => on_toggle_capture(),
                        2 => on_bookmark(),
                        _ => {}
                    }
                }
            }
        }
    });
}

/// Backwards-compatible helper registering only `Alt+F10`.
pub fn spawn_alt_f10_hotkey_thread<F>(on_toggle: F)
where
    F: Fn() + Send + 'static,
{
    spawn_global_hotkeys_thread(on_toggle, || {});
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

#[repr(C)]
struct SystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    spare_li1: i64,
    spare_li2: i64,
    spare_li3: i64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(
        system_information_class: u32,
        system_information: *mut c_void,
        system_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = -1073741820; // 0xC0000004

#[derive(Debug, Clone)]
pub struct NtProcessEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_time_100ns: u64,
    pub working_set_bytes: u64,
}

/// Enumerates all processes via `ntdll!NtQuerySystemInformation(SystemProcessInformation)`
/// in a single read-only kernel snapshot — ZERO `OpenProcess`, ZERO `PROCESS_VM_READ`, ZERO `ReadProcessMemory`.
pub fn enumerate_processes_nt() -> Vec<NtProcessEntry> {
    let mut cap: u32 = 512 * 1024;
    let mut buf: Vec<u8> = vec![0u8; cap as usize];
    let mut ret_len: u32 = 0;

    for _ in 0..5 {
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_PROCESS_INFORMATION_CLASS,
                buf.as_mut_ptr().cast::<c_void>(),
                cap,
                &mut ret_len,
            )
        };
        if status == 0 {
            break;
        }
        if status == STATUS_INFO_LENGTH_MISMATCH {
            cap = ret_len.max(cap * 2) + 65536;
            buf.resize(cap as usize, 0);
        } else {
            return Vec::new();
        }
    }

    let mut out = Vec::with_capacity(256);
    let mut offset = 0usize;
    while offset + std::mem::size_of::<SystemProcessInformation>() <= buf.len() {
        let entry = unsafe { &*(buf.as_ptr().add(offset).cast::<SystemProcessInformation>()) };
        let pid = entry.unique_process_id as u32;

        let name = if !entry.image_name.buffer.is_null() && entry.image_name.length > 0 {
            let slice_len = (entry.image_name.length / 2) as usize;
            let slice = unsafe { std::slice::from_raw_parts(entry.image_name.buffer, slice_len) };
            String::from_utf16_lossy(slice)
        } else if pid == 0 {
            "System Idle Process".to_string()
        } else {
            "System".to_string()
        };

        let cpu_100ns =
            (entry.kernel_time.max(0) as u64).saturating_add(entry.user_time.max(0) as u64);
        out.push(NtProcessEntry {
            pid,
            name,
            cpu_time_100ns: cpu_100ns,
            working_set_bytes: entry.working_set_size as u64,
        });

        if entry.next_entry_offset == 0 {
            break;
        }
        offset += entry.next_entry_offset as usize;
    }
    out
}

/// Returns `(total_mb, available_mb)` physical RAM via `GlobalMemoryStatusEx`.
pub fn read_memory_mb() -> (u64, u64) {
    let mut st = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut st) }.is_ok() {
        let total = st.ullTotalPhys / (1024 * 1024);
        let avail = st.ullAvailPhys / (1024 * 1024);
        (total, avail)
    } else {
        (0, 0)
    }
}

/// Returns Windows logical processor count (`threads`).
pub fn logical_cpu_count() -> usize {
    let mut info = SYSTEM_INFO::default();
    unsafe { GetNativeSystemInfo(&mut info) };
    (info.dwNumberOfProcessors as usize).max(1)
}

/// Returns system uptime in seconds via `GetTickCount64`.
pub fn uptime_seconds() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

/// Returns the PID owning the current foreground window (zero `PROCESS_VM_READ`).
pub fn foreground_process_id() -> Option<u32> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid > 0 {
            Some(pid)
        } else {
            None
        }
    }
}

/// Checks whether current process can open ETW DXGI/PresentMon traces cleanly:
/// true if elevated Administrator OR member of `BUILTIN\Performance Log Users` (S-1-5-32-559).
pub fn is_etw_permitted() -> bool {
    if unsafe { IsUserAnAdmin().as_bool() } {
        return true;
    }
    let mut sid_buf = [0u8; 68];
    let mut sid_size = sid_buf.len() as u32;
    let psid = PSID(sid_buf.as_mut_ptr().cast::<c_void>());
    if unsafe { CreateWellKnownSid(WinBuiltinPerfLoggingUsersSid, None, psid, &mut sid_size) }
        .is_err()
    {
        return false;
    }
    let mut is_member = BOOL(0);
    unsafe { CheckTokenMembership(None, psid, &mut is_member) }.is_ok() && is_member.as_bool()
}

/// Queries executable full path for a user-mode PID using `PROCESS_QUERY_LIMITED_INFORMATION` ONLY
/// (never `PROCESS_VM_READ`). Only called when user opens Running App Picker.
pub fn query_process_exe_limited(pid: u32) -> Option<String> {
    if pid <= 4 {
        return None;
    }
    let handle: HANDLE =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }
    if ok && len > 0 {
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    } else {
        None
    }
}

/// Tracks global CPU %, per-process normalized CPU %, and own-process CPU/RAM using pure Win32 counters.
pub struct CpuDeltaTracker {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    prev_proc_times: HashMap<u32, u64>,
    prev_total_wall: u64,
}

impl CpuDeltaTracker {
    pub fn new() -> Self {
        let (idle, kernel, user) = read_system_times();
        let procs = enumerate_processes_nt();
        let mut map = HashMap::with_capacity(procs.len());
        for p in procs {
            map.insert(p.pid, p.cpu_time_100ns);
        }
        Self {
            prev_idle: idle,
            prev_kernel: kernel,
            prev_user: user,
            prev_proc_times: map,
            prev_total_wall: kernel.saturating_add(user),
        }
    }

    pub fn sample_global_and_top(
        &mut self,
        exclude_exe: Option<&str>,
    ) -> (f64, Option<(String, f64)>) {
        let (idle, kernel, user) = read_system_times();
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_kernel = kernel.saturating_sub(self.prev_kernel);
        let d_user = user.saturating_sub(self.prev_user);
        let d_total = d_kernel.saturating_add(d_user);

        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;

        let global_pct = if d_total > 0 {
            let busy = d_total.saturating_sub(d_idle) as f64;
            ((busy / d_total as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };

        let procs = enumerate_processes_nt();
        let self_pid = std::process::id();
        let excl_lower = exclude_exe.map(|s| s.to_lowercase());
        let denom = d_total.max(1) as f64;

        let mut next_map = HashMap::with_capacity(procs.len());
        let mut top_proc: Option<(String, f64)> = None;

        for p in procs {
            next_map.insert(p.pid, p.cpu_time_100ns);
            if p.pid <= 4 || p.pid == self_pid {
                continue;
            }
            let lower = p.name.to_lowercase();
            if matches!(
                lower.as_str(),
                "system idle process"
                    | "idle"
                    | "system"
                    | "registry"
                    | "memcompression"
                    | "memory compression"
                    | "presentmon-2.6.0-x64.exe"
                    | "framemd.exe"
                    | "framemd-ui.exe"
                    | "framemd-service.exe"
                    | "framemd-tray.exe"
            ) {
                continue;
            }
            if let Some(ref ex) = excl_lower {
                if &lower == ex {
                    continue;
                }
            }
            if let Some(&prev_t) = self.prev_proc_times.get(&p.pid) {
                let delta = p.cpu_time_100ns.saturating_sub(prev_t) as f64;
                let pct = ((delta / denom) * 100.0 * 10.0).round() / 10.0;
                if pct > 0.2 && pct <= 100.0 {
                    let replace = top_proc
                        .as_ref()
                        .map(|(_, best)| pct > *best)
                        .unwrap_or(true);
                    if replace {
                        top_proc = Some((p.name, pct));
                    }
                }
            }
        }
        self.prev_proc_times = next_map;
        self.prev_total_wall = kernel.saturating_add(user);

        ((global_pct * 10.0).round() / 10.0, top_proc)
    }
}

impl Default for CpuDeltaTracker {
    fn default() -> Self {
        Self::new()
    }
}

pub fn read_self_cpu_and_ram(prev_proc_100ns: &mut u64, prev_sys_100ns: &mut u64) -> (f64, f64) {
    let (_, kernel, user) = read_system_times();
    let sys_total = kernel.saturating_add(user);

    let mut c = FILETIME::default();
    let mut e = FILETIME::default();
    let mut k = FILETIME::default();
    let mut u = FILETIME::default();
    let proc_total = unsafe {
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).is_ok() {
            ft_to_u64(k).saturating_add(ft_to_u64(u))
        } else {
            0
        }
    };

    let d_sys = sys_total.saturating_sub(*prev_sys_100ns);
    let d_proc = proc_total.saturating_sub(*prev_proc_100ns);
    *prev_sys_100ns = sys_total;
    *prev_proc_100ns = proc_total;

    let cpu_pct = if d_sys > 0 {
        ((d_proc as f64 / d_sys as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let mut pmc = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let ram_mb = unsafe {
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            pmc.WorkingSetSize as f64 / (1024.0 * 1024.0)
        } else {
            0.0
        }
    };

    (
        (cpu_pct * 100.0).round() / 100.0,
        (ram_mb * 100.0).round() / 100.0,
    )
}

fn read_system_times() -> (u64, u64, u64) {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            (ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user))
        } else {
            (0, 0, 0)
        }
    }
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nt_process_enum_finds_self_without_vm_read() {
        let list = enumerate_processes_nt();
        let my_pid = std::process::id();
        let me = list.iter().find(|p| p.pid == my_pid);
        assert!(
            me.is_some(),
            "current process must appear in NtQuerySystemInformation"
        );
        assert!(me.unwrap().working_set_bytes > 0);
        let (tot, avail) = read_memory_mb();
        assert!(tot > 512 && avail > 0 && avail <= tot);
        assert!(uptime_seconds() > 0, "system uptime must be > 0");
    }

    #[test]
    fn nt_process_enum_and_system_times_are_repeatable_without_ub() {
        for _ in 0..3 {
            let procs = enumerate_processes_nt();
            assert!(!procs.is_empty());
            assert!(procs.iter().all(|p| !p.name.is_empty()));
        }
        let (i1, k1, u1) = read_system_times();
        assert!(k1 + u1 >= i1);
        let _etw_flag = is_etw_permitted();
    }
}
