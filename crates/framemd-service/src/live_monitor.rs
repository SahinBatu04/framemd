use crate::{config_audit, dxgi, gpu_telemetry, net_probe, pdh_sys, self_telemetry, win_sys};
use chrono::Utc;
use framemd_core::LiveTelemetrySnapshot;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

/// Persistent live sensor sampler reused across 1.5s Home Dashboard polls (<0.15% CPU overhead).
pub struct LiveMonitorState {
    sampler: pdh_sys::SystemSampler,
    gpu: gpu_telemetry::GpuTelemetryMonitor,
    self_tel: self_telemetry::SelfTelemetry,
    net_worker: net_probe::NetworkProbeWorker,
    cpu_name: String,
    fallback_gpu_name: String,
    anticheat_detected: Vec<String>,
}

impl LiveMonitorState {
    pub fn new() -> Self {
        let sampler = pdh_sys::SystemSampler::new();
        let gpu = gpu_telemetry::GpuTelemetryMonitor::new();
        let self_tel = self_telemetry::SelfTelemetry::new();
        let settings = crate::load_settings();
        let net_worker = net_probe::NetworkProbeWorker::spawn(
            settings.network_probe_enabled,
            &settings.network_probe_host,
        );

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let cpu_name = hklm
            .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
            .and_then(|k| k.get_value::<String, _>("ProcessorNameString"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "CPU".to_string());

        let adapters = dxgi::enumerate_dxgi_adapters();
        let fallback_gpu_name = adapters
            .iter()
            .find(|g| g.is_discrete)
            .or_else(|| adapters.iter().find(|g| !g.is_software))
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "GPU".to_string());

        let anticheat_detected = pdh_sys::detect_anticheat_present();

        Self {
            sampler,
            gpu,
            self_tel,
            net_worker,
            cpu_name,
            fallback_gpu_name,
            anticheat_detected,
        }
    }

    pub fn update_network_config(&self, enabled: bool, host: &str) {
        self.net_worker.update_config(enabled, host);
    }

    pub fn sample(&mut self, watcher_running: bool) -> LiveTelemetrySnapshot {
        let sys_sample = self.sampler.sample(None);
        let gpu_metrics = self.gpu.sample_primary();
        let (self_cpu_pct, self_ram_mb) = self.self_tel.sample();
        let (power_source, battery_pct) = config_audit::read_power_status();
        let net_snap = self.net_worker.snapshot();

        let ram_used_mb = sys_sample
            .ram_total_mb
            .saturating_sub(sys_sample.ram_available_mb);
        let ram_usage_pct = if sys_sample.ram_total_mb > 0 {
            (ram_used_mb as f64 / sys_sample.ram_total_mb as f64 * 1000.0).round() / 10.0
        } else {
            0.0
        };

        let disks = pdh_sys::read_fixed_disks();
        let c_disk = disks
            .iter()
            .find(|d| d.mount.to_uppercase().starts_with('C'))
            .or_else(|| disks.first());
        let disk_c_free_gb = c_disk.map(|d| d.free_gb).unwrap_or(0.0);
        let disk_c_total_gb = c_disk.map(|d| d.total_gb).unwrap_or(0.0);

        let (
            gpu_name,
            gpu_usage_pct,
            gpu_temp_c,
            gpu_vram_used_mb,
            gpu_vram_total_mb,
            gpu_clock_mhz,
            gpu_power_w,
            fan_speed_pct,
            fan_mode,
        ) = if let Some(gm) = gpu_metrics {
            let mode = if gm.fan_speed_pct.is_some() {
                "nvml_pct"
            } else {
                "ec_auto"
            };
            (
                gm.gpu_name,
                gm.utilization_pct,
                if gm.temp_c > 0.0 {
                    Some(gm.temp_c)
                } else {
                    None
                },
                gm.vram_used_mb,
                gm.vram_total_mb,
                gm.graphics_clock_mhz,
                gm.power_watts,
                gm.fan_speed_pct,
                mode.to_string(),
            )
        } else {
            (
                self.fallback_gpu_name.clone(),
                0.0,
                None,
                0.0,
                0.0,
                0,
                None,
                None,
                "ec_auto".to_string(),
            )
        };

        LiveTelemetrySnapshot {
            timestamp_ms: Utc::now().timestamp_millis(),
            uptime_secs: win_sys::uptime_seconds(),
            cpu_name: self.cpu_name.clone(),
            cpu_usage_pct: sys_sample.cpu_total_pct,
            cpu_temp_c: sys_sample.cpu_temp_c,
            cpu_clock_mhz: sys_sample.cpu_clock_mhz,
            cpu_cores: sys_sample.cpu_cores,
            cpu_threads: sys_sample.cpu_threads,
            gpu_name,
            gpu_usage_pct,
            gpu_temp_c,
            gpu_vram_used_mb,
            gpu_vram_total_mb,
            gpu_clock_mhz,
            gpu_power_w,
            fan_speed_pct,
            fan_mode,
            ram_used_mb,
            ram_total_mb: sys_sample.ram_total_mb,
            ram_usage_pct,
            disk_c_free_gb,
            disk_c_total_gb,
            disk_read_mb_s: sys_sample.disk_read_mb_s,
            disk_write_mb_s: sys_sample.disk_write_mb_s,
            dpc_pct: sys_sample.dpc_pct,
            power_source,
            battery_pct,
            top_cpu_process: sys_sample.top_cpu_process,
            anticheat_detected: self.anticheat_detected.clone(),
            watcher_running,
            self_cpu_pct,
            self_ram_mb,
            net_gateway_ms: net_snap.gateway_ms,
            net_external_ms: net_snap.external_ms,
            net_jitter_ms: net_snap.jitter_ms,
            net_loss_pct: net_snap.loss_pct,
            net_probe_host: if net_snap.enabled {
                Some(net_snap.probe_host)
            } else {
                None
            },
        }
    }
}

impl Default for LiveMonitorState {
    fn default() -> Self {
        Self::new()
    }
}
