export interface SessionSummary {
  id: string;
  exe_name: string;
  game_title: string | null;
  started_at: number;
  ended_at: number | null;
  duration_ms: number | null;
  gpu_name: string | null;
  is_igpu_warning: boolean;
  avg_fps: number | null;
  p99_fps: number | null;
  p999_fps: number | null;
  stutter_count: number;
  self_cpu_pct: number | null;
  self_ram_mb: number | null;
}

export interface FrameBucket {
  session_id: string;
  t_offset_ms: number;
  ft_median_ms: number;
  ft_p99_ms: number;
  ft_max_ms: number;
  gpu_busy_ms: number | null;
  cpu_util_pct: number | null;
  gpu_util_pct: number | null;
  vram_ded_mb: number | null;
  vram_shared_mb: number | null;
  gpu_temp_c: number | null;
  perf_limit_pct: number | null;
  net_gateway_ms?: number | null;
  net_external_ms?: number | null;
  net_loss_pct?: number | null;
}

export interface UserBookmark {
  id: number;
  session_id: string;
  t_offset_ms: number;
  verdict: 'fps_hardware' | 'wifi_router' | 'isp_internet' | 'both' | 'clean' | string;
  fps_at_mark: number | null;
  worst_ft_ms: number | null;
  gateway_ms: number | null;
  external_ms: number | null;
  summary_key: string;
  params: Record<string, unknown>;
}

export interface NetworkSummary {
  probe_host: string;
  gateway_avg_ms: number | null;
  gateway_peak_ms: number | null;
  gateway_jitter_ms: number | null;
  external_avg_ms: number | null;
  external_peak_ms: number | null;
  external_jitter_ms: number | null;
  packet_loss_pct: number;
  samples_count: number;
}

export interface SettingAbMeasurement {
  game_exe: string;
  setting_id: string;
  before_session_id: string;
  after_session_id: string;
  avg_fps_delta: number;
  avg_fps_delta_pct: number;
  p99_fps_delta: number;
  p99_fps_delta_pct: number;
  stutter_delta: number;
  note: string;
  measured_at: number;
}

export interface AnnotatedGraphicsSetting {
  id: string;
  name_tr: string;
  name_en: string;
  cpu_impact: 'low' | 'medium' | 'high' | string;
  gpu_impact: 'low' | 'medium' | 'high' | string;
  vram_impact: 'low' | 'medium' | 'high' | string;
  visual_loss: 'minimal' | 'low' | 'medium' | 'high' | string;
  fps_gain_gpu_bound_pct: [number, number];
  fps_gain_cpu_bound_pct: [number, number];
  recommended_tr: string;
  recommended_en: string;
  note_tr: string;
  note_en: string;
  bottleneck_relevance: 'vram_priority' | 'high_impact' | 'balanced' | 'low_effect_wrong_bound' | string;
  bottleneck_advice_tr: string | null;
  bottleneck_advice_en: string | null;
  personal_measurement: SettingAbMeasurement | null;
}

export interface GameSettingsGuideResponse {
  profile_id: string;
  display_name: string;
  is_universal_fallback: boolean;
  engine_note_tr: string;
  engine_note_en: string;
  active_bound_type: string | null;
  active_vram_peak_pct: number | null;
  settings: AnnotatedGraphicsSetting[];
}

export interface SpikeEvent {
  id: number;
  session_id: string;
  t_offset_ms: number;
  frame_time_ms: number;
  baseline_ms: number;
  severity: 'minor' | 'major' | 'freeze' | string;
  cause_tags: string[];
  evidence: Record<string, unknown>;
}

export interface Finding {
  id: number;
  session_id: string;
  rule_id: string;
  category: string;
  severity: 'critical' | 'warning' | 'info' | string;
  confidence: 'high' | 'medium' | 'low' | string;
  affected_spikes: number;
  lift_score: number | null;
  title_key: string;
  params: Record<string, unknown>;
  remedy_key: string;
  spike_ids: number[];
}

export interface OverlayInfo {
  process_name: string;
  label: string;
  pid: number;
}

export interface GpuAdapterInfo {
  name: string;
  vendor_id: number;
  device_id: number;
  luid_high: number;
  luid_low: number;
  dedicated_vram_mb: number;
  shared_system_mb: number;
  is_discrete: boolean;
  is_software: boolean;
  driver_version: string | null;
}

export interface LiveGpuMetrics {
  gpu_name: string;
  utilization_pct: number;
  vram_used_mb: number;
  vram_total_mb: number;
  temp_c: number;
  graphics_clock_mhz: number;
  memory_clock_mhz: number;
  power_watts: number | null;
  fan_speed_pct: number | null;
  throttle_reasons: string[];
}

export interface ConfigSnapshot {
  session_id: string;
  power_source: string;
  power_mode: string | null;
  hags_enabled: boolean | null;
  game_mode: boolean | null;
  vrr_enabled: boolean | null;
  overlays: OverlayInfo[];
  gpu_list: GpuAdapterInfo[];
}

export interface BottleneckProfile {
  bound_type: 'gpu_bound' | 'cpu_bound' | 'balanced_capped' | 'stutter_bound' | string;
  cpu_util_avg: number;
  cpu_util_peak: number;
  cpu_temp_peak_c: number | null;
  gpu_util_avg: number;
  gpu_util_peak: number;
  gpu_temp_peak_c: number | null;
  gpu_busy_ms_avg: number | null;
  vram_peak_mb: number | null;
  vram_total_mb: number;
  vram_peak_pct: number | null;
  min_free_ram_mb: number | null;
  pacing_consistency_pct: number;
  frame_gen_detected: boolean;
  freeze_count: number;
  max_freeze_ms: number;
  top_background_apps: [string, number][];
}

export interface SessionReport {
  session: SessionSummary;
  frame_buckets: FrameBucket[];
  spike_events: SpikeEvent[];
  findings: Finding[];
  config_snapshot: ConfigSnapshot | null;
  bottleneck?: BottleneckProfile | null;
  bookmarks?: UserBookmark[];
  network_summary?: NetworkSummary | null;
}

export interface HealthCheckItem {
  rule_id: string;
  status: 'ok' | 'warning' | 'critical' | string;
  title_key: string;
  summary_key: string;
  params: Record<string, unknown>;
}

export interface SystemHealthReport {
  scanned_at: number;
  privilege_level: string;
  presentmon_available: boolean;
  presentmon_sha256_ok: boolean;
  hybrid_gpu_detected: boolean;
  power_source: string;
  battery_pct: number | null;
  power_mode: string;
  power_scheme_name: string;
  hags_enabled: boolean | null;
  hags_supported: boolean | null;
  game_mode_enabled: boolean | null;
  vrr_enabled: boolean | null;
  display_width: number;
  display_height: number;
  display_refresh_hz: number;
  display_max_refresh_hz: number;
  cpu_temp_c: number | null;
  gpu_adapters: GpuAdapterInfo[];
  live_gpu_metrics: LiveGpuMetrics | null;
  overlays: OverlayInfo[];
  anticheat_detected: string[];
  system_ram_total_mb: number;
  system_ram_available_mb: number;
  top_cpu_process: [string, number] | null;
  checks: HealthCheckItem[];
}

export interface LiveTelemetrySnapshot {
  timestamp_ms: number;
  uptime_secs: number;
  cpu_name: string;
  cpu_usage_pct: number;
  cpu_temp_c: number | null;
  cpu_clock_mhz: number;
  cpu_cores: number;
  cpu_threads: number;
  gpu_name: string;
  gpu_usage_pct: number;
  gpu_temp_c: number | null;
  gpu_vram_used_mb: number;
  gpu_vram_total_mb: number;
  gpu_clock_mhz: number;
  gpu_power_w: number | null;
  fan_speed_pct: number | null;
  fan_mode: 'nvml_pct' | 'ec_auto' | string;
  ram_used_mb: number;
  ram_total_mb: number;
  ram_usage_pct: number;
  disk_c_free_gb: number;
  disk_c_total_gb: number;
  disk_read_mb_s: number;
  disk_write_mb_s: number;
  dpc_pct: number;
  power_source: string;
  battery_pct: number | null;
  top_cpu_process: [string, number] | null;
  anticheat_detected: string[];
  watcher_running: boolean;
  self_cpu_pct: number;
  self_ram_mb: number;
  net_gateway_ms?: number | null;
  net_external_ms?: number | null;
  net_jitter_ms?: number | null;
  net_loss_pct?: number | null;
  net_probe_host?: string | null;
}

export interface DiskVolumeInfo {
  mount: string;
  total_gb: number;
  free_gb: number;
}

export interface HardwareProfile {
  system_manufacturer: string;
  system_model: string;
  board_manufacturer: string;
  board_product: string;
  os_caption: string;
  os_build: string;
  cpu_name: string;
  cpu_cores: number;
  cpu_threads: number;
  cpu_max_mhz: number;
  ram_total_gb: number;
  ram_speed_mts: number | null;
  ram_stick_count: number;
  ram_manufacturer: string | null;
  gpus: GpuAdapterInfo[];
  display_width: number;
  display_height: number;
  display_refresh_hz: number;
  display_max_refresh_hz: number;
  disks: DiskVolumeInfo[];
  hags_enabled: boolean | null;
  hags_supported: boolean | null;
  game_mode_enabled: boolean | null;
  vrr_enabled: boolean | null;
  power_source: string;
  power_scheme_name: string;
  anticheat_detected: string[];
}

export interface TrackedGame {
  id: string;
  exe_name: string;
  display_name: string;
  exe_path: string | null;
  source: string;
  icon_data_url: string | null;
  gpu_preference: string;
  added_at: number;
}

export interface GamePerformanceStats {
  game: TrackedGame;
  session_count: number;
  total_duration_ms: number;
  avg_fps: number | null;
  best_fps: number | null;
  avg_p99_fps: number | null;
  total_stutters: number;
  smoothness_score: number;
  sessions: SessionSummary[];
  top_findings: Finding[];
}

export interface RunningAppCandidate {
  pid: number;
  exe_name: string;
  exe_path: string | null;
  cpu_pct: number;
  ram_mb: number;
}

export interface CaptureStatus {
  active: boolean;
  session_id: string | null;
  target_exe: string | null;
  detected_exe: string | null;
  game_title: string | null;
  elapsed_ms: number;
  duration_limit_sec: number | null;
  captured_frames: number;
  current_fps: number | null;
  avg_fps_so_far: number | null;
  p99_fps_so_far: number | null;
  stutter_count_so_far: number;
  bookmark_count?: number;
  in_warmup: boolean;
  etw_active: boolean;
  source?: 'manual' | 'watcher' | string;
  last_completed_session_id: string | null;
  last_error: string | null;
}

export interface ServiceStatus {
  version: string;
  privilege_level: string;
  active_session: string | null;
  db_path: string;
  db_size_bytes: number;
  session_count: number;
  tracked_game_count: number;
  presentmon_verified: boolean;
  watcher_running: boolean;
  tray_running: boolean;
  startup_enabled: boolean;
  self_cpu_pct: number;
  self_ram_mb: number;
}

export interface AppSettings {
  language: 'en' | 'tr' | string;
  ui_mode: 'simple' | 'detailed' | string;
  toast_sensitivity: 'critical_only' | 'balanced' | 'all' | string;
  excluded_processes: string[];
  retention_days: number;
  theme_mode?: 'dark' | 'light' | string;
  color_palette?: string;
  network_probe_enabled?: boolean;
  network_probe_host?: string;
  bookmark_sound_enabled?: boolean;
}

export interface MetricDelta {
  key: string;
  before: number | null;
  after: number | null;
  delta: number | null;
  delta_pct: number | null;
  improved: boolean | null;
}

export interface FindingDiffItem {
  rule_id: string;
  severity: string;
  title_key: string;
  params: Record<string, unknown>;
}

export interface OverlaySamplePoint {
  progress_pct: number;
  before_fps: number | null;
  after_fps: number | null;
}

export interface SessionComparison {
  before: SessionSummary;
  after: SessionSummary;
  same_game: boolean;
  before_score: number;
  after_score: number;
  score_delta: number;
  verdict: 'improved' | 'regressed' | 'mixed' | 'neutral' | string;
  metrics: MetricDelta[];
  resolved_findings: FindingDiffItem[];
  new_findings: FindingDiffItem[];
  persisting_findings: FindingDiffItem[];
  overlay_points: OverlaySamplePoint[];
}
