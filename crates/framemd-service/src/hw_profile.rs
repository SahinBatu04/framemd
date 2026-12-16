use crate::{config_audit, dxgi, pdh_sys, win_sys};
use framemd_core::HardwareProfile;
use windows::Win32::System::SystemInformation::{
    GetSystemFirmwareTable, GlobalMemoryStatusEx, FIRMWARE_TABLE_PROVIDER, MEMORYSTATUSEX,
};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

/// Collects full PC hardware & OS inventory using fast Win32 APIs and registry (< 5ms).
pub fn collect_hardware_profile() -> HardwareProfile {
    let adapters = dxgi::enumerate_dxgi_adapters();
    let (display_width, display_height, display_refresh_hz, display_max_refresh_hz) =
        dxgi::query_primary_display_refresh();
    let (hags_supported, hags_enabled) = config_audit::read_hags_state(&adapters);
    let game_mode_enabled = config_audit::read_game_mode_enabled();
    let vrr_enabled = config_audit::read_vrr_enabled();
    let (power_source, _) = config_audit::read_power_status();
    let (_, power_scheme_name) = config_audit::read_power_scheme();
    let disks = pdh_sys::read_fixed_disks();
    let anticheat_detected = pdh_sys::detect_anticheat_present();

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let (os_caption, os_build) = read_os_info(&hklm);
    let (system_manufacturer, system_model, board_manufacturer, board_product) =
        read_bios_info(&hklm);
    let (cpu_name, cpu_max_mhz) = read_cpu_registry(&hklm);

    let cpu_threads = win_sys::logical_cpu_count();
    let cpu_cores = (cpu_threads / 2).max(1);

    let mut mem_st = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let ram_total_gb = if unsafe { GlobalMemoryStatusEx(&mut mem_st) }.is_ok() {
        (mem_st.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0) * 10.0).round() / 10.0
    } else {
        let (tot_mb, _) = win_sys::read_memory_mb();
        (tot_mb as f64 / 1024.0 * 10.0).round() / 10.0
    };

    let (ram_stick_count, ram_speed_mts, ram_manufacturer) = read_smbios_ram_info();

    HardwareProfile {
        system_manufacturer,
        system_model,
        board_manufacturer,
        board_product,
        os_caption,
        os_build,
        cpu_name,
        cpu_cores,
        cpu_threads,
        cpu_max_mhz,
        ram_total_gb,
        ram_speed_mts,
        ram_stick_count,
        ram_manufacturer,
        gpus: adapters,
        display_width,
        display_height,
        display_refresh_hz,
        display_max_refresh_hz,
        disks,
        hags_enabled,
        hags_supported,
        game_mode_enabled,
        vrr_enabled,
        power_source,
        power_scheme_name,
        anticheat_detected,
    }
}

fn read_os_info(hklm: &RegKey) -> (String, String) {
    let Ok(k) = hklm.open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
        return ("Windows".to_string(), "".to_string());
    };
    let product: String = k
        .get_value("ProductName")
        .unwrap_or_else(|_| "Windows".to_string());
    let build: String = k.get_value("CurrentBuildNumber").unwrap_or_default();
    let display_ver: String = k.get_value("DisplayVersion").unwrap_or_default();
    let caption = if build.parse::<u32>().unwrap_or(0) >= 22000 {
        product.replace("Windows 10", "Windows 11")
    } else {
        product
    };
    let full_build = if display_ver.is_empty() {
        build
    } else {
        format!("{display_ver} (Build {build})")
    };
    (caption, full_build)
}

fn read_bios_info(hklm: &RegKey) -> (String, String, String, String) {
    let Ok(k) = hklm.open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS") else {
        return (
            "Unknown".to_string(),
            "PC".to_string(),
            "Unknown".to_string(),
            "".to_string(),
        );
    };
    let sys_mfg: String = k.get_value("SystemManufacturer").unwrap_or_default();
    let sys_prod: String = k.get_value("SystemProductName").unwrap_or_default();
    let brd_mfg: String = k.get_value("BaseBoardManufacturer").unwrap_or_default();
    let brd_prod: String = k.get_value("BaseBoardProduct").unwrap_or_default();
    (
        sys_mfg.trim().to_string(),
        sys_prod.trim().to_string(),
        brd_mfg.trim().to_string(),
        brd_prod.trim().to_string(),
    )
}

fn read_cpu_registry(hklm: &RegKey) -> (String, u32) {
    let Ok(k) = hklm.open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") else {
        return ("CPU".to_string(), 0);
    };
    let name: String = k
        .get_value("ProcessorNameString")
        .unwrap_or_else(|_| "CPU".to_string());
    let mhz: u32 = k.get_value("~MHz").unwrap_or(0);
    (name.trim().to_string(), mhz)
}

/// Parses SMBIOS Type 17 (Memory Device) tables via Win32 `GetSystemFirmwareTable("RSMB")`
/// to extract physical DIMM count, MT/s speed, and module manufacturer with zero WMI delay.
fn read_smbios_ram_info() -> (usize, Option<u32>, Option<String>) {
    let provider = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let size = unsafe { GetSystemFirmwareTable(provider, 0, None) };
    if size < 16 {
        return (0, None, None);
    }
    let mut buf = vec![0u8; size as usize];
    let written = unsafe { GetSystemFirmwareTable(provider, 0, Some(&mut buf)) };
    if written < 16 {
        return (0, None, None);
    }

    // RawSMBIOSData header is 8 bytes: Used20CallingMethod, Major, Minor, DmiRevision, Length(u32)
    let mut idx = 8usize;
    let mut sticks = 0usize;
    let mut speed_mts: Option<u32> = None;
    let mut mfg: Option<String> = None;

    while idx + 4 <= buf.len() {
        let rec_type = buf[idx];
        let rec_len = buf[idx + 1] as usize;
        if rec_len < 4 || idx + rec_len > buf.len() {
            break;
        }
        let struct_bytes = &buf[idx..idx + rec_len];

        // Locate end of double-NUL terminated string section
        let mut str_pos = idx + rec_len;
        let mut strings: Vec<String> = Vec::new();
        while str_pos < buf.len() {
            if buf[str_pos] == 0 {
                str_pos += 1;
                if str_pos < buf.len() && buf[str_pos] == 0 {
                    str_pos += 1;
                    break;
                }
                if strings.is_empty() {
                    // Immediate double NUL (no strings)
                    if str_pos < buf.len() && buf[str_pos] == 0 {
                        str_pos += 1;
                    }
                    break;
                }
            } else {
                let start = str_pos;
                while str_pos < buf.len() && buf[str_pos] != 0 {
                    str_pos += 1;
                }
                strings.push(
                    String::from_utf8_lossy(&buf[start..str_pos])
                        .trim()
                        .to_string(),
                );
                if str_pos < buf.len() && buf[str_pos] == 0 {
                    str_pos += 1;
                }
                if str_pos < buf.len() && buf[str_pos] == 0 {
                    str_pos += 1;
                    break;
                }
            }
        }

        if rec_type == 17 && rec_len >= 0x18 {
            let size_field = u16::from_le_bytes([struct_bytes[0x0C], struct_bytes[0x0D]]);
            if size_field != 0 && size_field != 0xFFFF {
                sticks += 1;
                let spd = if rec_len >= 0x22 {
                    let conf_spd = u16::from_le_bytes([struct_bytes[0x20], struct_bytes[0x21]]);
                    if conf_spd > 0 && conf_spd != 0xFFFF {
                        conf_spd as u32
                    } else {
                        u16::from_le_bytes([struct_bytes[0x15], struct_bytes[0x16]]) as u32
                    }
                } else {
                    u16::from_le_bytes([struct_bytes[0x15], struct_bytes[0x16]]) as u32
                };
                if spd > 0 && spd < 20_000 {
                    speed_mts = Some(spd);
                }
                let mfg_idx = struct_bytes[0x17] as usize;
                if mfg_idx > 0 && mfg_idx <= strings.len() {
                    let s = &strings[mfg_idx - 1];
                    if !s.is_empty() && !s.eq_ignore_ascii_case("unknown") {
                        mfg = Some(s.clone());
                    }
                }
            }
        }

        if rec_type == 127 {
            break;
        }
        idx = str_pos.max(idx + rec_len + 2);
    }

    (sticks, speed_mts, mfg)
}
