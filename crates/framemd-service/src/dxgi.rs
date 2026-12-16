use framemd_core::GpuAdapterInfo;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

#[repr(C)]
struct D3dkmtOpenAdapterFromLuid {
    adapter_luid: LUID,
    h_adapter: u32,
}

#[repr(C)]
struct D3dkmtCloseAdapter {
    h_adapter: u32,
}

#[repr(C)]
struct D3dkmtQueryAdapterInfo {
    h_adapter: u32,
    query_type: u32,
    p_private_driver_data: *mut c_void,
    private_driver_data_size: u32,
}

#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTOpenAdapterFromLuid(p_data: *mut D3dkmtOpenAdapterFromLuid) -> i32;
    fn D3DKMTQueryAdapterInfo(p_data: *mut D3dkmtQueryAdapterInfo) -> i32;
    fn D3DKMTCloseAdapter(p_data: *const D3dkmtCloseAdapter) -> i32;
}

const KMTQAITYPE_WDDM_2_7_CAPS: u32 = 70;

/// Queries Windows kernel WDDM 2.7+ capabilities for Hardware-Accelerated GPU Scheduling (HAGS).
/// Returns `(supported, enabled)`.
pub fn query_d3dkmt_hags(luid_low: u32, luid_high: i32) -> (Option<bool>, Option<bool>) {
    let mut open = D3dkmtOpenAdapterFromLuid {
        adapter_luid: LUID {
            LowPart: luid_low,
            HighPart: luid_high,
        },
        h_adapter: 0,
    };
    let status = unsafe { D3DKMTOpenAdapterFromLuid(&mut open) };
    if status != 0 || open.h_adapter == 0 {
        return (None, None);
    }

    let mut caps: u32 = 0;
    let mut query = D3dkmtQueryAdapterInfo {
        h_adapter: open.h_adapter,
        query_type: KMTQAITYPE_WDDM_2_7_CAPS,
        p_private_driver_data: (&mut caps as *mut u32).cast::<c_void>(),
        private_driver_data_size: std::mem::size_of::<u32>() as u32,
    };
    let q_status = unsafe { D3DKMTQueryAdapterInfo(&mut query) };
    let close = D3dkmtCloseAdapter {
        h_adapter: open.h_adapter,
    };
    unsafe {
        let _ = D3DKMTCloseAdapter(&close);
    }

    if q_status != 0 {
        return (None, None);
    }

    // D3DKMT_WDDM_2_7_CAPS bit 0 = HwSchSupported, bit 1 = HwSchEnabled
    let supported = (caps & 1) != 0;
    let enabled = (caps & 2) != 0;
    (Some(supported), Some(enabled))
}

/// Queries primary display `(width, height, current_hz, max_hz_at_current_res)`.
pub fn query_primary_display_refresh() -> (u32, u32, u32, u32) {
    let mut current = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe {
        EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut current).as_bool()
    };
    if !ok {
        return (0, 0, 0, 0);
    }

    let width = current.dmPelsWidth;
    let height = current.dmPelsHeight;
    let current_hz = current.dmDisplayFrequency;
    let mut max_hz = current_hz;

    let mut mode_idx = 0u32;
    loop {
        let mut mode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let has_next = unsafe {
            EnumDisplaySettingsW(
                PCWSTR::null(),
                ENUM_DISPLAY_SETTINGS_MODE(mode_idx),
                &mut mode,
            )
            .as_bool()
        };
        if !has_next {
            break;
        }
        mode_idx += 1;
        if mode.dmPelsWidth == width
            && mode.dmPelsHeight == height
            && mode.dmDisplayFrequency > max_hz
        {
            max_hz = mode.dmDisplayFrequency;
        }
    }

    (width, height, current_hz, max_hz)
}

fn read_gpu_driver_versions() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(class_key) = hklm.open_subkey(
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
    ) else {
        return map;
    };

    for sub_name in class_key.enum_keys().flatten() {
        if sub_name.len() != 4 || !sub_name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(sub) = class_key.open_subkey(&sub_name) {
            let desc: Result<String, _> = sub.get_value("DriverDesc");
            let ver: Result<String, _> = sub.get_value("DriverVersion");
            if let (Ok(d), Ok(v)) = (desc, ver) {
                map.insert(d.trim().to_lowercase(), v.trim().to_string());
            }
        }
    }
    map
}

/// Enumerates all DXGI display adapters (iGPU, dGPU, and software fallback) enriched with driver versions.
pub fn enumerate_dxgi_adapters() -> Vec<GpuAdapterInfo> {
    let mut adapters = Vec::new();
    let factory: IDXGIFactory1 = match unsafe { CreateDXGIFactory1() } {
        Ok(f) => f,
        Err(_) => return adapters,
    };
    let driver_versions = read_gpu_driver_versions();

    let mut index = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };

        let raw_name = &desc.Description;
        let end = raw_name
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(raw_name.len());
        let name = String::from_utf16_lossy(&raw_name[..end])
            .trim()
            .to_string();

        let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0
            || name.to_lowercase().contains("microsoft basic render");
        let dedicated_vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
        let shared_system_mb = (desc.SharedSystemMemory as u64) / (1024 * 1024);

        let is_discrete = !is_software
            && ((desc.VendorId == 0x10DE && dedicated_vram_mb >= 1536)
                || (desc.VendorId == 0x1002 && dedicated_vram_mb >= 2048)
                || (desc.VendorId == 0x8086 && dedicated_vram_mb >= 3072)
                || (desc.VendorId != 0x8086 && dedicated_vram_mb >= 2048));

        let driver_version = driver_versions.get(&name.to_lowercase()).cloned();

        adapters.push(GpuAdapterInfo {
            name,
            vendor_id: desc.VendorId,
            device_id: desc.DeviceId,
            luid_high: desc.AdapterLuid.HighPart,
            luid_low: desc.AdapterLuid.LowPart,
            dedicated_vram_mb,
            shared_system_mb,
            is_discrete,
            is_software,
            driver_version,
        });
    }

    adapters
}
