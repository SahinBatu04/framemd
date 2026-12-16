use crate::{dxgi, nvml};
use framemd_core::{GpuAdapterInfo, LiveGpuMetrics};
use std::ffi::{c_void, CStr};
use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterA, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayA,
    PdhOpenQueryA, PDH_FMT_COUNTERVALUE_ITEM_A, PDH_FMT_DOUBLE,
};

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

/// WDDM 2.4+ `D3DKMT_ADAPTER_PERFDATA` (`KMTQAITYPE_ADAPTERPERFDATA = 62`).
/// Supported passively across AMD Radeon, Intel Arc/UHD/Iris, and NVIDIA WDDM drivers.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct D3dkmtAdapterPerfData {
    pub physical_adapter_index: u32,
    pub memory_frequency: u64,
    pub max_memory_frequency: u64,
    pub max_memory_frequency_oc: u64,
    pub memory_bandwidth: u64,
    pub pcie_bandwidth: u64,
    pub fan_rpm: u32,
    pub power: u32,       // tenths of a percent of rated TDP
    pub temperature: u32, // tenths of a degree Celsius (e.g. 645 = 64.5°C)
    pub power_state_override: u8,
}

#[link(name = "gdi32")]
extern "system" {
    fn D3DKMTOpenAdapterFromLuid(p_data: *mut D3dkmtOpenAdapterFromLuid) -> i32;
    fn D3DKMTQueryAdapterInfo(p_data: *mut D3dkmtQueryAdapterInfo) -> i32;
    fn D3DKMTCloseAdapter(p_data: *const D3dkmtCloseAdapter) -> i32;
}

const KMTQAITYPE_ADAPTERPERFDATA: u32 = 62;

/// Queries WDDM 2.4+ `D3DKMT_ADAPTER_PERFDATA` (temperature, fan RPM, memory clock) for any
/// DXGI hardware adapter LUID (AMD, Intel, or NVIDIA) with zero kernel drivers or DLL injection.
pub fn query_wddm_adapter_perfdata(luid_low: u32, luid_high: i32) -> Option<D3dkmtAdapterPerfData> {
    let mut open = D3dkmtOpenAdapterFromLuid {
        adapter_luid: LUID {
            LowPart: luid_low,
            HighPart: luid_high,
        },
        h_adapter: 0,
    };
    let status = unsafe { D3DKMTOpenAdapterFromLuid(&mut open) };
    if status != 0 || open.h_adapter == 0 {
        return None;
    }

    let mut data = D3dkmtAdapterPerfData::default();
    let mut query = D3dkmtQueryAdapterInfo {
        h_adapter: open.h_adapter,
        query_type: KMTQAITYPE_ADAPTERPERFDATA,
        p_private_driver_data: (&mut data as *mut D3dkmtAdapterPerfData).cast::<c_void>(),
        private_driver_data_size: std::mem::size_of::<D3dkmtAdapterPerfData>() as u32,
    };
    let q_status = unsafe { D3DKMTQueryAdapterInfo(&mut query) };
    let close = D3dkmtCloseAdapter {
        h_adapter: open.h_adapter,
    };
    unsafe {
        let _ = D3DKMTCloseAdapter(&close);
    }

    if q_status == 0 {
        Some(data)
    } else {
        None
    }
}

/// Real-time DXGI 1.4 video memory usage `(local_used_mb, local_budget_mb, shared_used_mb)`
/// for a specific adapter LUID. Works across AMD, Intel, and NVIDIA GPUs.
pub fn query_dxgi_vram_usage(luid_low: u32, luid_high: i32) -> Option<(f64, f64, f64)> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut index = 0u32;
    while let Ok(adapter1) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let Ok(desc) = (unsafe { adapter1.GetDesc1() }) else {
            continue;
        };
        if desc.AdapterLuid.LowPart == luid_low && desc.AdapterLuid.HighPart == luid_high {
            let adapter3: IDXGIAdapter3 = adapter1.cast().ok()?;
            let mut local_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            let mut non_local_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            let ok_local = unsafe {
                adapter3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut local_info)
            }
            .is_ok();
            let ok_shared = unsafe {
                adapter3.QueryVideoMemoryInfo(
                    0,
                    DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
                    &mut non_local_info,
                )
            }
            .is_ok();
            if ok_local {
                let used_mb = (local_info.CurrentUsage as f64) / (1024.0 * 1024.0);
                let budget_mb = (local_info.Budget as f64) / (1024.0 * 1024.0);
                let shared_mb = if ok_shared {
                    (non_local_info.CurrentUsage as f64) / (1024.0 * 1024.0)
                } else {
                    0.0
                };
                return Some((round1(used_mb), round1(budget_mb), round1(shared_mb)));
            }
        }
    }
    None
}

/// Universal cross-vendor GPU telemetry monitor:
/// - **NVIDIA:** Official dynamically loaded `nvml.dll` (full util, VRAM, temp, clocks, watts, fan, throttle flags)
/// - **AMD & Intel (or NVML unavailable):** Windows WDDM `PDH \GPU Engine(*)\Utilization Percentage` +
///   `PDH \GPU Adapter Memory(*)\Dedicated Usage` + `DXGI 1.4 QueryVideoMemoryInfo` +
///   WDDM 2.4 `D3DKMTQueryAdapterInfo(ADAPTERPERFDATA)` for GPU temp, memory clock, and fan RPM.
pub struct GpuTelemetryMonitor {
    nvml: Option<nvml::NvmlMonitor>,
    primary_adapter: Option<GpuAdapterInfo>,
    pdh_query: isize,
    gpu_eng_counter: isize,
    gpu_mem_ded_counter: isize,
    luid_token_lower: Option<String>,
}

impl GpuTelemetryMonitor {
    pub fn new() -> Self {
        let adapters = dxgi::enumerate_dxgi_adapters();
        let primary_adapter = adapters
            .iter()
            .find(|g| g.is_discrete)
            .or_else(|| adapters.iter().find(|g| !g.is_software))
            .cloned();

        let primary_is_nvidia = primary_adapter
            .as_ref()
            .map(|a| a.vendor_id == 0x10DE)
            .unwrap_or(true);
        let nvml = if primary_is_nvidia {
            nvml::NvmlMonitor::try_init()
        } else {
            None
        };

        let luid_token_lower = primary_adapter
            .as_ref()
            .map(|a| format!("luid_0x{:08x}_0x{:08x}", a.luid_high as u32, a.luid_low));

        let mut pdh_query: isize = 0;
        let mut gpu_eng_counter: isize = 0;
        let mut gpu_mem_ded_counter: isize = 0;

        // Open cross-vendor WDDM PDH counters (used on AMD/Intel or if NVML is absent)
        if nvml.is_none() {
            unsafe {
                if PdhOpenQueryA(PCSTR::null(), 0, &mut pdh_query) == 0 {
                    gpu_eng_counter = add_english_counter(
                        pdh_query,
                        b"\\GPU Engine(*)\\Utilization Percentage\0",
                    );
                    gpu_mem_ded_counter = add_english_counter(
                        pdh_query,
                        b"\\GPU Adapter Memory(*)\\Dedicated Usage\0",
                    );
                    let _ = PdhCollectQueryData(pdh_query);
                }
            }
        }

        Self {
            nvml,
            primary_adapter,
            pdh_query,
            gpu_eng_counter,
            gpu_mem_ded_counter,
            luid_token_lower,
        }
    }

    pub fn backend_name(&self) -> &'static str {
        if self.nvml.is_some() {
            "nvml"
        } else if let Some(ref a) = self.primary_adapter {
            match a.vendor_id {
                0x1002 => "amd_wddm_dxgi_pdh",
                0x8086 => "intel_wddm_dxgi_pdh",
                0x10DE => "nvidia_wddm_dxgi_pdh",
                _ => "wddm_dxgi_pdh",
            }
        } else {
            "none"
        }
    }

    pub fn is_nvml_active(&self) -> bool {
        self.nvml.is_some()
    }

    /// Samples the primary hardware GPU using NVML (NVIDIA) or WDDM/DXGI/PDH (AMD, Intel, fallback).
    pub fn sample_primary(&mut self) -> Option<LiveGpuMetrics> {
        if let Some(ref nv) = self.nvml {
            if let Some(m) = nv.sample_primary() {
                return Some(m);
            }
        }

        let adapter = self.primary_adapter.as_ref()?;
        self.sample_wddm_adapter(adapter)
    }

    /// Samples any specific DXGI adapter via WDDM/DXGI/PDH (used both for primary non-NVIDIA GPUs
    /// and in cross-vendor diagnostics/unit tests).
    pub fn sample_wddm_adapter(&self, adapter: &GpuAdapterInfo) -> Option<LiveGpuMetrics> {
        let mut util_pct = 0.0_f64;
        let mut pdh_vram_used_mb: Option<f64> = None;

        if self.pdh_query != 0 {
            let luid_tok = format!(
                "luid_0x{:08x}_0x{:08x}",
                adapter.luid_high as u32, adapter.luid_low
            );
            let target_tok = self.luid_token_lower.as_deref().unwrap_or(&luid_tok);
            unsafe {
                if PdhCollectQueryData(self.pdh_query) == 0 {
                    if self.gpu_eng_counter != 0 {
                        util_pct = read_gpu_engine_max_util(self.gpu_eng_counter, target_tok);
                    }
                    if self.gpu_mem_ded_counter != 0 {
                        pdh_vram_used_mb =
                            read_gpu_adapter_dedicated_mb(self.gpu_mem_ded_counter, target_tok);
                    }
                }
            }
        }

        let (dxgi_used_mb, dxgi_budget_mb, _shared_mb) = query_dxgi_vram_usage(
            adapter.luid_low,
            adapter.luid_high,
        )
        .unwrap_or((0.0, adapter.dedicated_vram_mb as f64, 0.0));

        let vram_used_mb = pdh_vram_used_mb
            .map(|p| p.max(dxgi_used_mb))
            .unwrap_or(dxgi_used_mb);
        let vram_total_mb = (adapter.dedicated_vram_mb as f64)
            .max(dxgi_budget_mb)
            .max(512.0);

        let perf = query_wddm_adapter_perfdata(adapter.luid_low, adapter.luid_high);
        let temp_c = perf
            .map(|p| (p.temperature as f64) / 10.0)
            .filter(|&t| (5.0..=125.0).contains(&t))
            .unwrap_or(0.0);
        let memory_clock_mhz = perf
            .map(|p| (p.memory_frequency / 1_000_000) as u32)
            .unwrap_or(0);
        let fan_speed_pct = None; // WDDM reports FanRPM rather than percentage

        let mut throttle_reasons = Vec::new();
        if temp_c >= framemd_core::thresholds::GPU_THERMAL_WARN_C {
            throttle_reasons.push("wddm_thermal_high".to_string());
        }

        Some(LiveGpuMetrics {
            gpu_name: adapter.name.clone(),
            utilization_pct: round1(util_pct.clamp(0.0, 100.0)),
            vram_used_mb: round1(vram_used_mb),
            vram_total_mb: round1(vram_total_mb),
            temp_c: round1(temp_c),
            graphics_clock_mhz: 0,
            memory_clock_mhz,
            power_watts: None,
            fan_speed_pct,
            throttle_reasons,
        })
    }
}

impl Default for GpuTelemetryMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for GpuTelemetryMonitor {
    fn drop(&mut self) {
        if self.pdh_query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.pdh_query);
            }
            self.pdh_query = 0;
        }
    }
}

/// One-shot cross-vendor GPU query (used by `config_audit`).
pub fn query_primary_gpu_once() -> Option<LiveGpuMetrics> {
    let mut mon = GpuTelemetryMonitor::new();
    if !mon.is_nvml_active() {
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    mon.sample_primary()
}

unsafe fn add_english_counter(query: isize, path: &[u8]) -> isize {
    let mut counter: isize = 0;
    if PdhAddEnglishCounterA(query, PCSTR(path.as_ptr()), 0, &mut counter) == 0 {
        counter
    } else {
        0
    }
}

unsafe fn read_gpu_engine_max_util(counter: isize, luid_token_lower: &str) -> f64 {
    let items = read_pdh_array(counter);
    // Sum utilization per engine type (3D, Compute, VideoDecode, Copy) for this adapter LUID,
    // then return the highest engine utilization — matching Windows Task Manager GPU %.
    let mut by_engine: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for (name, val) in items {
        let lower = name.to_lowercase();
        if !lower.contains(luid_token_lower) || !val.is_finite() || val < 0.0 {
            continue;
        }
        let eng_key = lower
            .split("engtype_")
            .nth(1)
            .unwrap_or("other")
            .to_string();
        let entry = by_engine.entry(eng_key).or_insert(0.0);
        *entry += val;
    }
    by_engine
        .into_values()
        .fold(0.0_f64, f64::max)
        .clamp(0.0, 100.0)
}

unsafe fn read_gpu_adapter_dedicated_mb(counter: isize, luid_token_lower: &str) -> Option<f64> {
    let items = read_pdh_array(counter);
    let mut best_bytes: Option<f64> = None;
    for (name, val) in items {
        if name.to_lowercase().contains(luid_token_lower) && val.is_finite() && val >= 0.0 {
            best_bytes = Some(best_bytes.map(|p| p.max(val)).unwrap_or(val));
        }
    }
    best_bytes.map(|b| b / (1024.0 * 1024.0))
}

unsafe fn read_pdh_array(counter: isize) -> Vec<(String, f64)> {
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
        return Vec::new();
    }
    let mut raw = vec![0u8; buf_size as usize];
    let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_A;
    if PdhGetFormattedCounterArrayA(
        counter,
        PDH_FMT_DOUBLE,
        &mut buf_size,
        &mut item_count,
        Some(items_ptr),
    ) != 0
    {
        return Vec::new();
    }
    let slice = std::slice::from_raw_parts(items_ptr, item_count as usize);
    let mut out = Vec::with_capacity(slice.len());
    for item in slice {
        if item.FmtValue.CStatus == 0 && !item.szName.is_null() {
            if let Ok(name) = CStr::from_ptr(item.szName.0 as *const i8).to_str() {
                out.push((name.to_string(), item.FmtValue.Anonymous.doubleValue));
            }
        }
    }
    out
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_vendor_wddm_and_dxgi_vram_work_on_every_hardware_adapter() {
        let adapters = dxgi::enumerate_dxgi_adapters();
        assert!(!adapters.is_empty(), "expected at least one DXGI adapter");
        let hw_adapters: Vec<&GpuAdapterInfo> =
            adapters.iter().filter(|a| !a.is_software).collect();

        let mut mon = GpuTelemetryMonitor::new();
        let primary = mon.sample_primary();

        // Headless CI VMs (e.g. GitHub Actions windows-latest) only expose Microsoft Basic Render
        // Driver (`is_software == true`); verify zero panics there and enforce full hardware checks
        // whenever a physical GPU is present.
        if hw_adapters.is_empty() {
            return;
        }

        assert!(primary.is_some(), "primary GPU telemetry must succeed");

        // Exercise WDDM/DXGI/PDH fallback explicitly across every non-software adapter
        // (including AMD Radeon iGPU on hybrid laptops!)
        for adapter in hw_adapters {
            let vram = query_dxgi_vram_usage(adapter.luid_low, adapter.luid_high);
            assert!(
                vram.is_some(),
                "DXGI 1.4 QueryVideoMemoryInfo must work on {}",
                adapter.name
            );
            let sample = mon
                .sample_wddm_adapter(adapter)
                .expect("WDDM fallback must produce valid metrics");
            assert!((0.0..=100.0).contains(&sample.utilization_pct));
            assert!(sample.vram_total_mb >= 512.0);
        }
    }
}
