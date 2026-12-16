use crate::win_sys;
use framemd_core::DiskVolumeInfo;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterA, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayA,
    PdhGetFormattedCounterValue, PdhOpenQueryA, PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_A,
    PDH_FMT_DOUBLE,
};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

#[derive(Debug, Clone)]
pub struct SystemSample {
    pub cpu_total_pct: f64,
    pub cpu_clock_mhz: u32,
    pub cpu_cores: usize,
    pub cpu_threads: usize,
    pub cpu_temp_c: Option<f64>,
    pub ram_total_mb: u64,
    pub ram_available_mb: u64,
    pub top_cpu_process: Option<(String, f64)>,
    pub dpc_pct: f64,
    pub interrupt_pct: f64,
    pub disk_latency_ms: f64,
    pub disk_read_mb_s: f64,
    pub disk_write_mb_s: f64,
}

/// Samples Windows CPU %, thermal zones (driverless ACPI PDH), disk I/O, DPC/ISR %, and RAM.
pub struct SystemSampler {
    cpu_tracker: win_sys::CpuDeltaTracker,
    logical_threads: usize,
    physical_cores: usize,
    pdh_query: isize,
    dpc_counter: isize,
    isr_counter: isize,
    disk_lat_counter: isize,
    disk_read_counter: isize,
    disk_write_counter: isize,
    thermal_hp_counter: isize,
    thermal_std_counter: isize,
}

impl SystemSampler {
    pub fn new() -> Self {
        let logical_threads = win_sys::logical_cpu_count();
        let physical_cores = (logical_threads / 2).max(1);

        let mut pdh_query: isize = 0;
        let mut dpc_counter: isize = 0;
        let mut isr_counter: isize = 0;
        let mut disk_lat_counter: isize = 0;
        let mut disk_read_counter: isize = 0;
        let mut disk_write_counter: isize = 0;
        let mut thermal_hp_counter: isize = 0;
        let mut thermal_std_counter: isize = 0;

        unsafe {
            if PdhOpenQueryA(PCSTR::null(), 0, &mut pdh_query) == 0 {
                dpc_counter = add_counter(pdh_query, b"\\Processor(_Total)\\% DPC Time\0");
                isr_counter = add_counter(pdh_query, b"\\Processor(_Total)\\% Interrupt Time\0");
                disk_lat_counter = add_counter(
                    pdh_query,
                    b"\\PhysicalDisk(_Total)\\Avg. Disk sec/Transfer\0",
                );
                disk_read_counter =
                    add_counter(pdh_query, b"\\PhysicalDisk(_Total)\\Disk Read Bytes/sec\0");
                disk_write_counter =
                    add_counter(pdh_query, b"\\PhysicalDisk(_Total)\\Disk Write Bytes/sec\0");
                thermal_hp_counter = add_counter(
                    pdh_query,
                    b"\\Thermal Zone Information(*)\\High Precision Temperature\0",
                );
                thermal_std_counter =
                    add_counter(pdh_query, b"\\Thermal Zone Information(*)\\Temperature\0");
                let _ = PdhCollectQueryData(pdh_query);
            }
        }

        Self {
            cpu_tracker: win_sys::CpuDeltaTracker::new(),
            logical_threads,
            physical_cores,
            pdh_query,
            dpc_counter,
            isr_counter,
            disk_lat_counter,
            disk_read_counter,
            disk_write_counter,
            thermal_hp_counter,
            thermal_std_counter,
        }
    }

    pub fn sample(&mut self, exclude_exe: Option<&str>) -> SystemSample {
        let (cpu_total_pct, top_cpu_process) = self.cpu_tracker.sample_global_and_top(exclude_exe);
        let cpu_clock_mhz = read_cpu_base_mhz();
        let (ram_total_mb, ram_available_mb) = win_sys::read_memory_mb();

        let mut dpc_pct = 0.0;
        let mut interrupt_pct = 0.0;
        let mut disk_latency_ms = 0.0;
        let mut disk_read_mb_s = 0.0;
        let mut disk_write_mb_s = 0.0;
        let mut cpu_temp_c: Option<f64> = None;

        if self.pdh_query != 0 {
            unsafe {
                if PdhCollectQueryData(self.pdh_query) == 0 {
                    dpc_pct = round2(read_double(self.dpc_counter).unwrap_or(0.0));
                    interrupt_pct = round2(read_double(self.isr_counter).unwrap_or(0.0));
                    disk_latency_ms =
                        round2(read_double(self.disk_lat_counter).unwrap_or(0.0) * 1000.0);
                    disk_read_mb_s = round2(
                        read_double(self.disk_read_counter).unwrap_or(0.0) / (1024.0 * 1024.0),
                    );
                    disk_write_mb_s = round2(
                        read_double(self.disk_write_counter).unwrap_or(0.0) / (1024.0 * 1024.0),
                    );

                    cpu_temp_c = read_max_thermal_c(self.thermal_hp_counter)
                        .or_else(|| read_max_thermal_c(self.thermal_std_counter));
                }
            }
        }

        SystemSample {
            cpu_total_pct,
            cpu_clock_mhz,
            cpu_cores: self.physical_cores,
            cpu_threads: self.logical_threads,
            cpu_temp_c,
            ram_total_mb,
            ram_available_mb,
            top_cpu_process,
            dpc_pct,
            interrupt_pct,
            disk_latency_ms,
            disk_read_mb_s,
            disk_write_mb_s,
        }
    }
}

impl Default for SystemSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SystemSampler {
    fn drop(&mut self) {
        if self.pdh_query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.pdh_query);
            }
        }
    }
}

unsafe fn add_counter(query: isize, path_nul: &[u8]) -> isize {
    let mut counter: isize = 0;
    if PdhAddEnglishCounterA(query, PCSTR(path_nul.as_ptr()), 0, &mut counter) == 0 {
        counter
    } else {
        0
    }
}

/// Reads the highest valid ACPI thermal zone Celsius reading across wildcard instances.
/// Works on any Windows locale when added via `PdhAddEnglishCounterA`.
unsafe fn read_max_thermal_c(counter: isize) -> Option<f64> {
    if counter == 0 {
        return None;
    }
    let mut buf_size: u32 = 0;
    let mut item_count: u32 = 0;
    let _ = PdhGetFormattedCounterArrayA(
        counter,
        PDH_FMT_DOUBLE,
        &mut buf_size,
        &mut item_count,
        None,
    );
    if buf_size == 0 || item_count == 0 {
        return None;
    }
    let struct_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_A>().max(1);
    let cap = (buf_size as usize).div_ceil(struct_size) + 2;
    let mut items: Vec<PDH_FMT_COUNTERVALUE_ITEM_A> = vec![std::mem::zeroed(); cap];
    let rc = PdhGetFormattedCounterArrayA(
        counter,
        PDH_FMT_DOUBLE,
        &mut buf_size,
        &mut item_count,
        Some(items.as_mut_ptr()),
    );
    if rc != 0 {
        return None;
    }
    let mut best: Option<f64> = None;
    let count = (item_count as usize).min(items.len());
    for item in &items[..count] {
        let raw = item.FmtValue.Anonymous.doubleValue;
        if !raw.is_finite() || raw <= 0.0 {
            continue;
        }
        let celsius = if raw > 1500.0 {
            (raw / 10.0) - 273.15
        } else {
            raw - 273.15
        };
        if (5.0..=125.0).contains(&celsius) {
            let rounded = (celsius * 10.0).round() / 10.0;
            best = Some(best.map(|p| p.max(rounded)).unwrap_or(rounded));
        }
    }
    best
}

unsafe fn read_double(counter: isize) -> Option<f64> {
    if counter == 0 {
        return None;
    }
    let mut val = PDH_FMT_COUNTERVALUE::default();
    if PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut val) == 0 {
        let d = val.Anonymous.doubleValue;
        if d.is_finite() {
            return Some(d);
        }
    }
    None
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn read_cpu_base_mhz() -> u32 {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    hklm.open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .and_then(|k| k.get_value::<u32, _>("~MHz"))
        .unwrap_or(0)
}

/// Fast (<0.2 ms) Win32 fixed drive capacity & free-space enumeration.
pub fn read_fixed_disks() -> Vec<DiskVolumeInfo> {
    let mut buf = vec![0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) };
    if len == 0 {
        return Vec::new();
    }
    let mut disks = Vec::new();
    let slice = &buf[..len as usize];
    for part in slice.split(|&c| c == 0).filter(|s| !s.is_empty()) {
        let mut nul_term = part.to_vec();
        nul_term.push(0);
        let dtype = unsafe { GetDriveTypeW(PCWSTR(nul_term.as_ptr())) };
        if dtype != 3 {
            continue;
        }
        let mut free_avail: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        if unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(nul_term.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut total_free),
            )
        }
        .is_ok()
            && total > 0
        {
            let mount = OsString::from_wide(part).to_string_lossy().to_string();
            let gb = 1024.0 * 1024.0 * 1024.0;
            disks.push(DiskVolumeInfo {
                mount,
                total_gb: (total as f64 / gb * 10.0).round() / 10.0,
                free_gb: (free_avail as f64 / gb * 10.0).round() / 10.0,
            });
        }
    }
    disks
}

/// Passive, zero-handle check for common anti-cheat drivers/services in Windows Service registry.
pub fn detect_anticheat_present() -> Vec<String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut found = Vec::new();
    let checks = [
        ("vgk", "Riot Vanguard"),
        ("vgc", "Riot Vanguard"),
        ("EasyAntiCheat", "Easy Anti-Cheat"),
        ("EasyAntiCheat_EOS", "Easy Anti-Cheat"),
        ("BEService", "BattlEye"),
        ("FACEIT", "FACEIT AC"),
    ];
    for &(svc, label) in &checks {
        let path = format!(r"SYSTEM\CurrentControlSet\Services\{svc}");
        if hklm.open_subkey(&path).is_ok() && !found.iter().any(|x| x == label) {
            found.push(label.to_string());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdh_system_sampler_produces_bounded_finite_metrics() {
        let mut sampler = SystemSampler::new();
        std::thread::sleep(std::time::Duration::from_millis(120));
        let s = sampler.sample(Some("nonexistent-game.exe"));
        assert!(
            (0.0..=100.0).contains(&s.cpu_total_pct),
            "cpu_total_pct out of range: {}",
            s.cpu_total_pct
        );
        assert!(s.dpc_pct.is_finite() && s.dpc_pct >= 0.0);
        assert!(s.interrupt_pct.is_finite() && s.interrupt_pct >= 0.0);
        assert!(s.disk_latency_ms.is_finite() && s.disk_latency_ms >= 0.0);
        assert!(s.ram_available_mb > 0);
        if let Some(temp) = s.cpu_temp_c {
            assert!(
                (5.0..=125.0).contains(&temp),
                "implausible CPU temp: {temp}"
            );
        }
        let disks = read_fixed_disks();
        assert!(!disks.is_empty(), "expected at least one fixed disk");
    }
}
