use framemd_core::LiveGpuMetrics;
use nvml_wrapper::bitmasks::device::ThrottleReasons;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;

/// Wrapper holding an initialized NVML handle when `nvml.dll` and an NVIDIA GPU are available.
pub struct NvmlMonitor {
    nvml: Nvml,
}

impl NvmlMonitor {
    pub fn try_init() -> Option<Self> {
        Nvml::init().ok().map(|nvml| Self { nvml })
    }

    pub fn sample_primary(&self) -> Option<LiveGpuMetrics> {
        let count = self.nvml.device_count().ok()?;
        if count == 0 {
            return None;
        }
        let device = self.nvml.device_by_index(0).ok()?;
        let gpu_name = device.name().unwrap_or_else(|_| "NVIDIA GPU".to_string());
        let util = device
            .utilization_rates()
            .ok()
            .map(|u| u.gpu as f64)
            .unwrap_or(0.0);
        let mem = device.memory_info().ok();
        let vram_used_mb = mem
            .as_ref()
            .map(|m| (m.used as f64) / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        let vram_total_mb = mem
            .as_ref()
            .map(|m| (m.total as f64) / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        let temp_c = device
            .temperature(TemperatureSensor::Gpu)
            .map(|t| t as f64)
            .unwrap_or(0.0);
        let graphics_clock_mhz = device.clock_info(Clock::Graphics).unwrap_or(0);
        let memory_clock_mhz = device.clock_info(Clock::Memory).unwrap_or(0);
        let power_watts = device.power_usage().ok().map(|mw| (mw as f64) / 1000.0);
        let fan_speed_pct = device.fan_speed(0).ok();

        let mut throttle_reasons = Vec::new();
        if let Ok(reasons) = device.current_throttle_reasons() {
            if reasons.contains(ThrottleReasons::HW_SLOWDOWN) {
                throttle_reasons.push("hw_slowdown".to_string());
            }
            if reasons.contains(ThrottleReasons::HW_THERMAL_SLOWDOWN) {
                throttle_reasons.push("hw_thermal_slowdown".to_string());
            }
            if reasons.contains(ThrottleReasons::SW_THERMAL_SLOWDOWN) {
                throttle_reasons.push("sw_thermal_slowdown".to_string());
            }
            if reasons.contains(ThrottleReasons::HW_POWER_BRAKE_SLOWDOWN) {
                throttle_reasons.push("hw_power_brake".to_string());
            }
        }

        Some(LiveGpuMetrics {
            gpu_name,
            utilization_pct: (util * 10.0).round() / 10.0,
            vram_used_mb: (vram_used_mb * 10.0).round() / 10.0,
            vram_total_mb: (vram_total_mb * 10.0).round() / 10.0,
            temp_c,
            graphics_clock_mhz,
            memory_clock_mhz,
            power_watts: power_watts.map(|w| (w * 10.0).round() / 10.0),
            fan_speed_pct,
            throttle_reasons,
        })
    }
}

pub fn query_nvml_once() -> Option<LiveGpuMetrics> {
    NvmlMonitor::try_init().and_then(|m| m.sample_primary())
}
