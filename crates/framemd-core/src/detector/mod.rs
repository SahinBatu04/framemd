pub mod bottleneck;
pub mod network;
pub mod rules;
pub mod spikes;
#[cfg(test)]
mod tests;

pub use bottleneck::build_bottleneck_profile;
pub use network::{analyze_network_rules, build_network_summary, evaluate_user_bookmarks};
pub use rules::{analyze_session, analyze_session_deep};
pub use spikes::{coalesce_frame_gen_samples, detect_spikes, median_f64, percentile_f64};

use crate::thresholds::{MAX_SIGNAL_SAMPLES, MIN_RING_FRAME_SAMPLES};
use std::collections::VecDeque;

/// Raw frame/sample measurement fed into the ring buffer and spike detector.
#[derive(Debug, Clone)]
pub struct RawFrameSample {
    pub t_offset_ms: i64,
    pub frame_time_ms: f64,
    pub gpu_busy_ms: Option<f64>,
}

/// System telemetry signals sampled at ~250ms–1000ms cadence for +/-600ms spike correlation.
#[derive(Debug, Clone)]
pub struct TelemetrySignalWindow {
    pub t_offset_ms: i64,
    pub vram_spill_mb: f64,
    pub vram_pct: f64,
    /// Dedicated GPU thermal or hardware power-brake slowdown (NOT normal laptop Dynamic Boost cap).
    pub thermal_or_power_throttle: bool,
    pub bg_cpu_proc: Option<(String, f64)>,
    pub dpc_pct: f64,
    pub interrupt_pct: f64,
    pub disk_latency_ms: f64,
    pub shader_burst_hint: bool,
    pub cpu_temp_c: Option<f64>,
    pub ram_available_mb: u64,
}

impl Default for TelemetrySignalWindow {
    fn default() -> Self {
        Self {
            t_offset_ms: 0,
            vram_spill_mb: 0.0,
            vram_pct: 0.0,
            thermal_or_power_throttle: false,
            bg_cpu_proc: None,
            dpc_pct: 0.0,
            interrupt_pct: 0.0,
            disk_latency_ms: 0.0,
            shader_burst_hint: false,
            cpu_temp_c: None,
            ram_available_mb: 8192,
        }
    }
}

/// Bounded in-memory ring buffer storing up to 4 hours of 1 Hz signals alongside raw frames.
pub struct SessionRingBuffer {
    max_samples: usize,
    frames: VecDeque<RawFrameSample>,
    signals: VecDeque<TelemetrySignalWindow>,
}

impl SessionRingBuffer {
    pub fn new(max_samples: usize) -> Self {
        Self {
            max_samples: max_samples.max(MIN_RING_FRAME_SAMPLES),
            frames: VecDeque::with_capacity(max_samples.min(16_384)),
            signals: VecDeque::with_capacity(1024),
        }
    }

    pub fn push_frame(&mut self, sample: RawFrameSample) {
        if self.frames.len() >= self.max_samples {
            self.frames.pop_front();
        }
        self.frames.push_back(sample);
    }

    pub fn push_signal(&mut self, sig: TelemetrySignalWindow) {
        if self.signals.len() >= MAX_SIGNAL_SAMPLES {
            self.signals.pop_front();
        }
        self.signals.push_back(sig);
    }

    pub fn frames_len(&self) -> usize {
        self.frames.len()
    }

    pub fn snapshot(&self) -> (Vec<RawFrameSample>, Vec<TelemetrySignalWindow>) {
        (
            self.frames.iter().cloned().collect(),
            self.signals.iter().cloned().collect(),
        )
    }
}

/// Returns `true` for kernel, OS broker, anti-cheat, or FrameMD's own processes that should
/// never be blamed as closable background bloat.
pub fn is_unclosable_system_or_ac_proc(lower: &str) -> bool {
    matches!(
        lower,
        "system"
            | "system idle process"
            | "idle"
            | "registry"
            | "memcompression"
            | "memory compression"
            | "svchost.exe"
            | "dwm.exe"
            | "csrss.exe"
            | "lsass.exe"
            | "services.exe"
            | "wininit.exe"
            | "sihost.exe"
            | "taskhostw.exe"
            | "audiodg.exe"
            | "explorer.exe"
            | "runtimebroker.exe"
            | "searchhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "ctfmon.exe"
            | "conhost.exe"
            | "vgc.exe"
            | "vgm.exe"
            | "vgtray.exe"
            | "easyanticheat.exe"
            | "easyanticheat_eos.exe"
            | "beservice.exe"
            | "beclient.exe"
            | "framemd.exe"
            | "framemd-ui.exe"
            | "framemd-service.exe"
            | "framemd-tray.exe"
            | "presentmon-2.6.0-x64.exe"
    )
}
