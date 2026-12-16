use crate::{dxgi, gpu_telemetry, pdh_sys, sidecar, win_sys};
use chrono::Utc;
use framemd_core::{
    ConfigSnapshot, GpuAdapterInfo, HealthCheckItem, OverlayInfo, SystemHealthReport,
};
use serde_json::json;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

const KNOWN_OVERLAYS: &[(&str, &str)] = &[
    ("discord.exe", "Discord Overlay"),
    ("gameoverlayui.exe", "Steam Overlay"),
    ("nvidia overlay.exe", "NVIDIA Overlay"),
    ("nvidia share.exe", "NVIDIA Overlay"),
    ("rtss.exe", "RivaTuner (RTSS)"),
    ("overwolf.exe", "Overwolf"),
    ("medal.exe", "Medal.tv"),
];

/// Runs a full live system hardware and configuration audit.
pub fn collect_system_health() -> SystemHealthReport {
    let adapters = dxgi::enumerate_dxgi_adapters();
    let live_gpu_metrics = gpu_telemetry::query_primary_gpu_once();
    let elevated = sidecar::is_elevated();
    let etw_permitted = win_sys::is_etw_permitted();
    let presentmon_ok = sidecar::verify_presentmon_binary().is_ok();
    let etw_ready = (elevated || etw_permitted) && presentmon_ok;

    let has_discrete = adapters.iter().any(|a| a.is_discrete);
    let has_igpu = adapters.iter().any(|a| !a.is_discrete && !a.is_software);
    let hybrid_gpu_detected = has_discrete && has_igpu;

    let (power_source, battery_pct) = read_power_status();
    let (power_mode, power_scheme_name) = read_power_scheme();
    let (hags_supported, hags_enabled) = read_hags_state(&adapters);
    let game_mode_enabled = read_game_mode_enabled();
    let vrr_enabled = read_vrr_enabled();
    let (display_width, display_height, display_refresh_hz, display_max_refresh_hz) =
        dxgi::query_primary_display_refresh();
    let overlays = detect_active_overlays();
    let anticheat_detected = pdh_sys::detect_anticheat_present();

    let mut sampler = pdh_sys::SystemSampler::new();
    std::thread::sleep(std::time::Duration::from_millis(120));
    let sys_sample = sampler.sample(None);

    let mut checks = Vec::new();

    // 1. Power Source Check
    checks.push(HealthCheckItem {
        rule_id: "POWER_LIMIT_BATTERY".to_string(),
        status: if power_source == "battery" {
            "critical".to_string()
        } else if power_mode == "best_efficiency" {
            "warning".to_string()
        } else {
            "ok".to_string()
        },
        title_key: "health.check.power.title".to_string(),
        summary_key: if power_source == "battery" {
            "health.check.power.battery".to_string()
        } else {
            "health.check.power.ac".to_string()
        },
        params: json!({
            "power_source": power_source,
            "battery_pct": battery_pct,
            "power_scheme": power_scheme_name,
        }),
    });

    // 2. Hybrid GPU Check
    checks.push(HealthCheckItem {
        rule_id: "WRONG_GPU_IGPU".to_string(),
        status: "ok".to_string(),
        title_key: "health.check.gpu.title".to_string(),
        summary_key: if hybrid_gpu_detected {
            "health.check.gpu.hybrid".to_string()
        } else {
            "health.check.gpu.single".to_string()
        },
        params: json!({
            "adapter_count": adapters.iter().filter(|a| !a.is_software).count(),
            "hybrid": hybrid_gpu_detected,
        }),
    });

    // 3. Overlays Check
    checks.push(HealthCheckItem {
        rule_id: "OVERLAY_CONFLICT".to_string(),
        status: if overlays.len() >= 2 {
            "warning".to_string()
        } else {
            "ok".to_string()
        },
        title_key: "health.check.overlays.title".to_string(),
        summary_key: if overlays.len() >= 2 {
            "health.check.overlays.multiple".to_string()
        } else {
            "health.check.overlays.clean".to_string()
        },
        params: json!({
            "count": overlays.len(),
            "names": overlays.iter().map(|o| o.label.clone()).collect::<Vec<_>>(),
        }),
    });

    // 4. HAGS / Game Mode / VRR (Real kernel D3DKMT + GameBar check)
    let cfg_ok = hags_enabled.unwrap_or(true) && game_mode_enabled.unwrap_or(true);
    checks.push(HealthCheckItem {
        rule_id: "SYSTEM_CONFIG_AUDIT".to_string(),
        status: if cfg_ok {
            "ok".to_string()
        } else {
            "warning".to_string()
        },
        title_key: "health.check.windows_gaming.title".to_string(),
        summary_key: if cfg_ok {
            "health.check.windows_gaming.ok".to_string()
        } else {
            "health.check.windows_gaming.warn".to_string()
        },
        params: json!({
            "hags": hags_enabled,
            "game_mode": game_mode_enabled,
            "vrr": vrr_enabled,
        }),
    });

    // 5. Display Refresh Rate Check
    let hz_suboptimal = display_max_refresh_hz >= 100
        && display_refresh_hz > 0
        && display_refresh_hz + 5 < display_max_refresh_hz;
    checks.push(HealthCheckItem {
        rule_id: "DISPLAY_REFRESH_SUBOPTIMAL".to_string(),
        status: if hz_suboptimal {
            "warning".to_string()
        } else {
            "ok".to_string()
        },
        title_key: "health.check.display.title".to_string(),
        summary_key: if hz_suboptimal {
            "health.check.display.suboptimal".to_string()
        } else {
            "health.check.display.ok".to_string()
        },
        params: json!({
            "width": display_width,
            "height": display_height,
            "current_hz": display_refresh_hz,
            "max_hz": display_max_refresh_hz,
        }),
    });

    // 6. Privilege & ETW Collector Mode
    checks.push(HealthCheckItem {
        rule_id: "DPC_DRIVER_LATENCY".to_string(),
        status: if etw_ready {
            "ok".to_string()
        } else {
            "warning".to_string()
        },
        title_key: "health.check.etw.title".to_string(),
        summary_key: if etw_ready {
            "health.check.etw.elevated".to_string()
        } else {
            "health.check.etw.limited".to_string()
        },
        params: json!({
            "elevated": elevated,
            "etw_permitted": etw_permitted,
            "presentmon_verified": presentmon_ok,
        }),
    });

    SystemHealthReport {
        scanned_at: Utc::now().timestamp_millis(),
        privilege_level: if elevated {
            "elevated".to_string()
        } else if etw_ready {
            "etw_ready".to_string()
        } else {
            "limited".to_string()
        },
        presentmon_available: presentmon_ok,
        presentmon_sha256_ok: presentmon_ok,
        hybrid_gpu_detected,
        power_source,
        battery_pct,
        power_mode,
        power_scheme_name,
        hags_enabled,
        hags_supported,
        game_mode_enabled,
        vrr_enabled,
        display_width,
        display_height,
        display_refresh_hz,
        display_max_refresh_hz,
        cpu_temp_c: sys_sample.cpu_temp_c,
        gpu_adapters: adapters,
        live_gpu_metrics,
        overlays,
        anticheat_detected,
        system_ram_total_mb: sys_sample.ram_total_mb,
        system_ram_available_mb: sys_sample.ram_available_mb,
        top_cpu_process: sys_sample.top_cpu_process,
        checks,
    }
}

pub fn build_config_snapshot(session_id: &str, health: &SystemHealthReport) -> ConfigSnapshot {
    ConfigSnapshot {
        session_id: session_id.to_string(),
        power_source: health.power_source.clone(),
        power_mode: Some(health.power_mode.clone()),
        hags_enabled: health.hags_enabled,
        game_mode: health.game_mode_enabled,
        vrr_enabled: health.vrr_enabled,
        overlays: health.overlays.clone(),
        gpu_list: health.gpu_adapters.clone(),
    }
}

pub fn read_power_status() -> (String, Option<u8>) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_ok() {
        let source = if status.ACLineStatus == 0 {
            "battery"
        } else {
            "ac"
        };
        let pct = if status.BatteryLifePercent <= 100 {
            Some(status.BatteryLifePercent)
        } else {
            None
        };
        (source.to_string(), pct)
    } else {
        ("ac".to_string(), None)
    }
}

pub fn read_power_scheme() -> (String, String) {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(key) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes")
    else {
        return ("unknown".to_string(), "Unknown".to_string());
    };
    let guid: String = key.get_value("ActivePowerScheme").unwrap_or_default();
    match guid.to_lowercase().as_str() {
        "381b4222-f694-41f0-9685-ff5bb260df2e" => ("balanced".to_string(), "Balanced".to_string()),
        "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c" => (
            "best_performance".to_string(),
            "High Performance".to_string(),
        ),
        "e9a42b02-d5df-448d-aa00-03f14749eb61" => (
            "best_performance".to_string(),
            "Ultimate Performance".to_string(),
        ),
        "a1841308-3541-4fab-bc81-f71556f20b4a" => {
            ("best_efficiency".to_string(), "Power Saver".to_string())
        }
        _ if !guid.is_empty() => ("balanced".to_string(), format!("Custom ({guid})")),
        _ => ("unknown".to_string(), "Unknown".to_string()),
    }
}

/// Queries live kernel HAGS state via D3DKMTQueryAdapterInfo (`WDDM_2_7_CAPS`) on discrete/primary GPU,
/// falling back to `HwSchMode` registry key only if D3DKMT fails.
pub fn read_hags_state(adapters: &[GpuAdapterInfo]) -> (Option<bool>, Option<bool>) {
    let mut ordered: Vec<&GpuAdapterInfo> = adapters.iter().filter(|a| !a.is_software).collect();
    ordered.sort_by_key(|a| if a.is_discrete { 0 } else { 1 });

    for gpu in ordered {
        let (supported, enabled) = dxgi::query_d3dkmt_hags(gpu.luid_low, gpu.luid_high);
        if supported == Some(true) || enabled.is_some() {
            return (supported, enabled);
        }
    }

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok(key) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers") {
        if let Ok(val) = key.get_value::<u32, _>("HwSchMode") {
            return (Some(true), Some(val == 2));
        }
    }
    (None, None)
}

pub fn read_game_mode_enabled() -> Option<bool> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey(r"Software\Microsoft\GameBar") else {
        return Some(true);
    };
    let val: Result<u32, _> = key.get_value("AutoGameModeEnabled");
    match val {
        Ok(v) => Some(v != 0),
        Err(_) => Some(true),
    }
}

pub fn read_vrr_enabled() -> Option<bool> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\DirectX\UserGpuPreferences")
        .ok()?;
    let global: String = key.get_value("DirectXUserGlobalSettings").ok()?;
    if global.contains("VRROptimizeEnable=1") {
        Some(true)
    } else if global.contains("VRROptimizeEnable=0") {
        Some(false)
    } else {
        None
    }
}

pub fn detect_active_overlays() -> Vec<OverlayInfo> {
    let mut seen_labels = std::collections::HashSet::new();
    let mut found = Vec::new();
    for proc_info in win_sys::enumerate_processes_nt() {
        let lower = proc_info.name.to_lowercase();
        for &(target, label) in KNOWN_OVERLAYS {
            if lower == target {
                if seen_labels.insert(label) {
                    found.push(OverlayInfo {
                        process_name: proc_info.name.clone(),
                        label: label.to_string(),
                        pid: proc_info.pid,
                    });
                }
                break;
            }
        }
    }
    found
}
