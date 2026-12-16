use serde::{Deserialize, Serialize};

/// Summary record for a single captured session (stored in `sessions`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub exe_name: String,
    pub game_title: Option<String>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub duration_ms: Option<i64>,
    pub gpu_name: Option<String>,
    pub is_igpu_warning: bool,
    pub avg_fps: Option<f64>,
    pub p99_fps: Option<f64>,
    pub p999_fps: Option<f64>,
    pub stutter_count: i64,
    pub self_cpu_pct: Option<f64>,
    pub self_ram_mb: Option<f64>,
}

/// One time-bucketed telemetry row (stored in `frame_buckets`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameBucket {
    pub session_id: String,
    pub t_offset_ms: i64,
    pub ft_median_ms: f64,
    pub ft_p99_ms: f64,
    pub ft_max_ms: f64,
    pub gpu_busy_ms: Option<f64>,
    pub cpu_util_pct: Option<f64>,
    pub gpu_util_pct: Option<f64>,
    pub vram_ded_mb: Option<f64>,
    pub vram_shared_mb: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub perf_limit_pct: Option<f64>,
    #[serde(default)]
    pub net_gateway_ms: Option<f64>,
    #[serde(default)]
    pub net_external_ms: Option<f64>,
    #[serde(default)]
    pub net_loss_pct: Option<f64>,
}

/// User-triggered in-game bookmark (`Alt+F11`) annotated with local ±1.5s FPS vs Network diagnosis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserBookmark {
    pub id: i64,
    pub session_id: String,
    pub t_offset_ms: i64,
    /// `'fps_hardware' | 'wifi_router' | 'isp_internet' | 'both' | 'clean'`
    pub verdict: String,
    pub fps_at_mark: Option<f64>,
    pub worst_ft_ms: Option<f64>,
    pub gateway_ms: Option<f64>,
    pub external_ms: Option<f64>,
    pub summary_key: String,
    pub params: serde_json::Value,
}

/// Aggregated dual-target passive ICMP network latency summary for a session.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NetworkSummary {
    pub probe_host: String,
    pub gateway_avg_ms: Option<f64>,
    pub gateway_peak_ms: Option<f64>,
    pub gateway_jitter_ms: Option<f64>,
    pub external_avg_ms: Option<f64>,
    pub external_peak_ms: Option<f64>,
    pub external_jitter_ms: Option<f64>,
    pub packet_loss_pct: f64,
    pub samples_count: usize,
}

/// Persisted user A/B measurement linking two recorded sessions to a specific game graphics setting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingAbMeasurement {
    pub game_exe: String,
    pub setting_id: String,
    pub before_session_id: String,
    pub after_session_id: String,
    pub note: String,
    pub avg_fps_delta: f64,
    pub avg_fps_delta_pct: f64,
    pub p99_fps_delta: f64,
    pub p99_fps_delta_pct: f64,
    pub stutter_delta: i64,
    pub measured_at: i64,
}

/// Detected stutter/spike event (stored in `spike_events`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpikeEvent {
    pub id: i64,
    pub session_id: String,
    pub t_offset_ms: i64,
    pub frame_time_ms: f64,
    pub baseline_ms: f64,
    /// `'minor' | 'major' | 'freeze'`
    pub severity: String,
    pub cause_tags: Vec<String>,
    pub evidence: serde_json::Value,
}

/// Deterministic diagnostic finding with Lift confidence and chart linkage (stored in `findings`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub id: i64,
    pub session_id: String,
    pub rule_id: String,
    /// `'hardware' | 'config' | 'driver' | 'background' | 'game'`
    pub category: String,
    /// `'critical' | 'warning' | 'info'`
    pub severity: String,
    /// `'high' | 'medium' | 'low'`
    pub confidence: String,
    pub affected_spikes: i64,
    pub lift_score: Option<f64>,
    pub title_key: String,
    pub params: serde_json::Value,
    pub remedy_key: String,
    pub spike_ids: Vec<i64>,
}

/// Active overlay process info.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayInfo {
    pub process_name: String,
    pub label: String,
    pub pid: u32,
}

/// GPU adapter metadata enumerated via DXGI + enriched with driver version & LUID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub luid_high: i32,
    pub luid_low: u32,
    pub dedicated_vram_mb: u64,
    pub shared_system_mb: u64,
    pub is_discrete: bool,
    pub is_software: bool,
    pub driver_version: Option<String>,
}

/// Live NVIDIA/GPU sensor snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveGpuMetrics {
    pub gpu_name: String,
    pub utilization_pct: f64,
    pub vram_used_mb: f64,
    pub vram_total_mb: f64,
    pub temp_c: f64,
    pub graphics_clock_mhz: u32,
    pub memory_clock_mhz: u32,
    pub power_watts: Option<f64>,
    pub fan_speed_pct: Option<u32>,
    pub throttle_reasons: Vec<String>,
}

/// System configuration snapshot persisted per session (stored in `config_snapshots`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSnapshot {
    pub session_id: String,
    /// `'ac' | 'battery'`
    pub power_source: String,
    /// `'best_performance' | 'balanced' | 'best_efficiency' | 'unknown'`
    pub power_mode: Option<String>,
    pub hags_enabled: Option<bool>,
    pub game_mode: Option<bool>,
    pub vrr_enabled: Option<bool>,
    pub overlays: Vec<OverlayInfo>,
    pub gpu_list: Vec<GpuAdapterInfo>,
}

/// Aggregated hardware/pacing bottleneck classification for a captured session.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BottleneckProfile {
    /// `'gpu_bound'` | `'cpu_bound'` | `'balanced_capped'` | `'stutter_bound'`
    pub bound_type: String,
    pub cpu_util_avg: f64,
    pub cpu_util_peak: f64,
    pub cpu_temp_peak_c: Option<f64>,
    pub gpu_util_avg: f64,
    pub gpu_util_peak: f64,
    pub gpu_temp_peak_c: Option<f64>,
    pub gpu_busy_ms_avg: Option<f64>,
    pub vram_peak_mb: Option<f64>,
    pub vram_total_mb: f64,
    pub vram_peak_pct: Option<f64>,
    pub min_free_ram_mb: Option<u64>,
    pub pacing_consistency_pct: f64,
    pub frame_gen_detected: bool,
    pub freeze_count: usize,
    pub max_freeze_ms: f64,
    pub top_background_apps: Vec<(String, f64)>,
}

/// Full session report returned to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionReport {
    pub session: SessionSummary,
    pub frame_buckets: Vec<FrameBucket>,
    pub spike_events: Vec<SpikeEvent>,
    pub findings: Vec<Finding>,
    pub config_snapshot: Option<ConfigSnapshot>,
    #[serde(default)]
    pub bottleneck: Option<BottleneckProfile>,
    #[serde(default)]
    pub bookmarks: Vec<UserBookmark>,
    #[serde(default)]
    pub network_summary: Option<NetworkSummary>,
}

/// Live system health audit result (also runnable without launching a game).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemHealthReport {
    pub scanned_at: i64,
    pub privilege_level: String,
    pub presentmon_available: bool,
    pub presentmon_sha256_ok: bool,
    pub hybrid_gpu_detected: bool,
    pub power_source: String,
    pub battery_pct: Option<u8>,
    pub power_mode: String,
    pub power_scheme_name: String,
    pub hags_enabled: Option<bool>,
    pub hags_supported: Option<bool>,
    pub game_mode_enabled: Option<bool>,
    pub vrr_enabled: Option<bool>,
    pub display_width: u32,
    pub display_height: u32,
    pub display_refresh_hz: u32,
    pub display_max_refresh_hz: u32,
    pub cpu_temp_c: Option<f64>,
    pub gpu_adapters: Vec<GpuAdapterInfo>,
    pub live_gpu_metrics: Option<LiveGpuMetrics>,
    pub overlays: Vec<OverlayInfo>,
    pub anticheat_detected: Vec<String>,
    pub system_ram_total_mb: u64,
    pub system_ram_available_mb: u64,
    pub top_cpu_process: Option<(String, f64)>,
    pub checks: Vec<HealthCheckItem>,
}

/// Individual check row inside SystemHealthReport.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheckItem {
    pub rule_id: String,
    pub status: String, // 'ok' | 'warning' | 'critical'
    pub title_key: String,
    pub summary_key: String,
    pub params: serde_json::Value,
}

/// Live telemetry snapshot polled by the Home Dashboard every ~1.5s.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveTelemetrySnapshot {
    pub timestamp_ms: i64,
    pub uptime_secs: u64,
    pub cpu_name: String,
    pub cpu_usage_pct: f64,
    pub cpu_temp_c: Option<f64>,
    pub cpu_clock_mhz: u32,
    pub cpu_cores: usize,
    pub cpu_threads: usize,
    pub gpu_name: String,
    pub gpu_usage_pct: f64,
    pub gpu_temp_c: Option<f64>,
    pub gpu_vram_used_mb: f64,
    pub gpu_vram_total_mb: f64,
    pub gpu_clock_mhz: u32,
    pub gpu_power_w: Option<f64>,
    pub fan_speed_pct: Option<u32>,
    /// `'nvml_pct'` | `'ec_auto'`
    pub fan_mode: String,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub ram_usage_pct: f64,
    pub disk_c_free_gb: f64,
    pub disk_c_total_gb: f64,
    pub disk_read_mb_s: f64,
    pub disk_write_mb_s: f64,
    pub dpc_pct: f64,
    pub power_source: String,
    pub battery_pct: Option<u8>,
    pub top_cpu_process: Option<(String, f64)>,
    pub anticheat_detected: Vec<String>,
    pub watcher_running: bool,
    pub self_cpu_pct: f64,
    pub self_ram_mb: f64,
    #[serde(default)]
    pub net_gateway_ms: Option<f64>,
    #[serde(default)]
    pub net_external_ms: Option<f64>,
    #[serde(default)]
    pub net_jitter_ms: Option<f64>,
    #[serde(default)]
    pub net_loss_pct: Option<f64>,
    #[serde(default)]
    pub net_probe_host: Option<String>,
}

/// Fixed drive capacity & free space metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskVolumeInfo {
    pub mount: String,
    pub total_gb: f64,
    pub free_gb: f64,
}

/// Complete hardware & OS specification inventory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub system_manufacturer: String,
    pub system_model: String,
    pub board_manufacturer: String,
    pub board_product: String,
    pub os_caption: String,
    pub os_build: String,
    pub cpu_name: String,
    pub cpu_cores: usize,
    pub cpu_threads: usize,
    pub cpu_max_mhz: u32,
    pub ram_total_gb: f64,
    pub ram_speed_mts: Option<u32>,
    pub ram_stick_count: usize,
    pub ram_manufacturer: Option<String>,
    pub gpus: Vec<GpuAdapterInfo>,
    pub display_width: u32,
    pub display_height: u32,
    pub display_refresh_hz: u32,
    pub display_max_refresh_hz: u32,
    pub disks: Vec<DiskVolumeInfo>,
    pub hags_enabled: Option<bool>,
    pub hags_supported: Option<bool>,
    pub game_mode_enabled: Option<bool>,
    pub vrr_enabled: Option<bool>,
    pub power_source: String,
    pub power_scheme_name: String,
    pub anticheat_detected: Vec<String>,
}

/// Tracked game registered in the `games` table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedGame {
    pub id: String,
    pub exe_name: String,
    pub display_name: String,
    pub exe_path: Option<String>,
    /// `'manual'` | `'directx_prefs'` | `'steam'` | `'riot'` | `'epic'`
    pub source: String,
    pub icon_data_url: Option<String>,
    /// `'high_performance'` | `'power_saving'` | `'default'`
    pub gpu_preference: String,
    pub added_at: i64,
}

/// Aggregated statistics and session history for a single tracked game.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamePerformanceStats {
    pub game: TrackedGame,
    pub session_count: i64,
    pub total_duration_ms: i64,
    pub avg_fps: Option<f64>,
    pub best_fps: Option<f64>,
    pub avg_p99_fps: Option<f64>,
    pub total_stutters: i64,
    pub smoothness_score: i32,
    pub sessions: Vec<SessionSummary>,
    pub top_findings: Vec<Finding>,
}

/// Running user application candidate that can be added as a tracked game.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningAppCandidate {
    pub pid: u32,
    pub exe_name: String,
    pub exe_path: Option<String>,
    pub cpu_pct: f64,
    pub ram_mb: f64,
}

/// Live status of the active (or just finished) frame capture session.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CaptureStatus {
    pub active: bool,
    pub session_id: Option<String>,
    pub target_exe: Option<String>,
    pub detected_exe: Option<String>,
    pub game_title: Option<String>,
    pub elapsed_ms: u64,
    pub duration_limit_sec: Option<u64>,
    pub captured_frames: u64,
    pub current_fps: Option<f64>,
    pub avg_fps_so_far: Option<f64>,
    pub p99_fps_so_far: Option<f64>,
    pub stutter_count_so_far: u64,
    pub in_warmup: bool,
    pub etw_active: bool,
    #[serde(default)]
    pub bookmark_count: u64,
    /// `"manual"` | `"watcher"`
    #[serde(default)]
    pub source: String,
    pub last_completed_session_id: Option<String>,
    pub last_error: Option<String>,
}

/// Service status & storage metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub version: String,
    pub privilege_level: String, // 'elevated' | 'limited'
    pub active_session: Option<String>,
    pub db_path: String,
    pub db_size_bytes: u64,
    pub session_count: i64,
    pub tracked_game_count: i64,
    pub presentmon_verified: bool,
    pub watcher_running: bool,
    pub tray_running: bool,
    pub startup_enabled: bool,
    pub self_cpu_pct: f64,
    pub self_ram_mb: f64,
}

fn default_ui_mode() -> String {
    "simple".to_string()
}

fn default_theme_mode() -> String {
    "dark".to_string()
}

fn default_color_palette() -> String {
    "pitwall_amber".to_string()
}

fn default_true() -> bool {
    true
}

fn default_probe_host() -> String {
    "1.1.1.1".to_string()
}

/// User-editable application settings persisted in `%LOCALAPPDATA%\FrameMD\settings.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub language: String, // 'en' | 'tr'
    #[serde(default = "default_ui_mode")]
    pub ui_mode: String, // 'simple' | 'detailed'
    pub toast_sensitivity: String, // 'critical_only' | 'balanced' | 'all'
    pub excluded_processes: Vec<String>,
    pub retention_days: u32,
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String, // 'dark' | 'light'
    #[serde(default = "default_color_palette")]
    pub color_palette: String, // one of 10 Pit Wall / accessible palettes
    #[serde(default = "default_true")]
    pub network_probe_enabled: bool,
    #[serde(default = "default_probe_host")]
    pub network_probe_host: String,
    #[serde(default = "default_true")]
    pub bookmark_sound_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            ui_mode: default_ui_mode(),
            toast_sensitivity: "critical_only".to_string(),
            excluded_processes: vec![
                "dwm.exe".to_string(),
                "explorer.exe".to_string(),
                "chrome.exe".to_string(),
                "msedge.exe".to_string(),
            ],
            retention_days: 90,
            theme_mode: default_theme_mode(),
            color_palette: default_color_palette(),
            network_probe_enabled: true,
            network_probe_host: default_probe_host(),
            bookmark_sound_enabled: true,
        }
    }
}
