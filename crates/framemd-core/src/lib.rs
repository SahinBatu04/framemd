pub mod compare;
pub mod db;
pub mod detector;
pub mod game_settings;
pub mod models;
pub mod thresholds;

pub use compare::{
    compare_session_reports, compute_session_smoothness_score, FindingDiffItem, MetricDelta,
    OverlaySamplePoint, SessionComparison,
};
pub use db::FrameMdDb;
pub use detector::{
    analyze_network_rules, analyze_session, analyze_session_deep, build_bottleneck_profile,
    build_network_summary, coalesce_frame_gen_samples, detect_spikes, evaluate_user_bookmarks,
    RawFrameSample, SessionRingBuffer, TelemetrySignalWindow,
};
pub use game_settings::{
    load_game_settings_db, resolve_game_settings_guide, AnnotatedGraphicsSetting,
    GameSettingsDatabase, GameSettingsGuideResponse, GameSettingsProfile, GraphicsSettingEntry,
};
pub use models::*;
pub use thresholds::{canonical_config, render_diagnostic_rules_markdown, ThresholdConfig};
