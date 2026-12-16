use super::*;
use crate::models::{
    ConfigSnapshot, Finding, FrameBucket, SessionSummary, SettingAbMeasurement, SpikeEvent,
    TrackedGame, UserBookmark,
};
use serde_json::json;

#[test]
fn sqlite_wal_roundtrip_and_spike_link() {
    let mut db = FrameMdDb::open_in_memory().expect("in-memory sqlite");
    let sid = "01940000-0000-7000-8000-000000000001".to_string();
    let session = SessionSummary {
        id: sid.clone(),
        exe_name: "sample-game.exe".to_string(),
        game_title: Some("Sample Game".to_string()),
        started_at: 1_764_590_000_000,
        ended_at: Some(1_764_590_010_000),
        duration_ms: Some(10_000),
        gpu_name: Some("Discrete GPU".to_string()),
        is_igpu_warning: false,
        avg_fps: Some(118.4),
        p99_fps: Some(74.2),
        p999_fps: Some(31.5),
        stutter_count: 1,
        self_cpu_pct: Some(0.32),
        self_ram_mb: Some(24.5),
    };
    let buckets = vec![FrameBucket {
        session_id: sid.clone(),
        t_offset_ms: 1000,
        ft_median_ms: 8.4,
        ft_p99_ms: 11.2,
        ft_max_ms: 48.0,
        gpu_busy_ms: Some(6.1),
        cpu_util_pct: Some(34.0),
        gpu_util_pct: Some(82.0),
        vram_ded_mb: Some(4120.0),
        vram_shared_mb: Some(120.0),
        gpu_temp_c: Some(68.0),
        perf_limit_pct: Some(0.0),
        net_gateway_ms: Some(2.1),
        net_external_ms: Some(24.0),
        net_loss_pct: Some(0.0),
    }];
    let mut spikes = vec![SpikeEvent {
        id: 0,
        session_id: sid.clone(),
        t_offset_ms: 1200,
        frame_time_ms: 48.0,
        baseline_ms: 8.4,
        severity: "major".to_string(),
        cause_tags: vec!["vram_spill".to_string()],
        evidence: json!({ "vram_shared_mb": 420.0 }),
    }];
    let mut findings = vec![Finding {
        id: 0,
        session_id: sid.clone(),
        rule_id: "VRAM_OVERCOMMIT".to_string(),
        category: "hardware".to_string(),
        severity: "warning".to_string(),
        confidence: "medium".to_string(),
        affected_spikes: 1,
        lift_score: Some(2.4),
        title_key: "finding.vram_overcommit.title".to_string(),
        params: json!({ "count": 1 }),
        remedy_key: "finding.vram_overcommit.remedy".to_string(),
        spike_ids: vec![],
    }];
    let config = ConfigSnapshot {
        session_id: sid.clone(),
        power_source: "ac".to_string(),
        power_mode: Some("best_performance".to_string()),
        hags_enabled: Some(true),
        game_mode: Some(true),
        vrr_enabled: Some(true),
        overlays: vec![],
        gpu_list: vec![],
    };

    db.save_full_session(&session, &buckets, &mut spikes, &mut findings, &config)
        .expect("save session");

    let report = db
        .get_session_report(&sid)
        .expect("query")
        .expect("session exists");
    assert_eq!(report.frame_buckets.len(), 1);
    assert_eq!(report.spike_events.len(), 1);
    assert_eq!(report.findings.len(), 1);
    assert_eq!(
        report.findings[0].spike_ids,
        vec![report.spike_events[0].id]
    );
}

#[test]
fn games_crud_and_stats_aggregation() {
    let mut db = FrameMdDb::open_in_memory().expect("in-memory");
    let g = TrackedGame {
        id: "g-1".to_string(),
        exe_name: "demo-shooter.exe".to_string(),
        display_name: "Demo Shooter".to_string(),
        exe_path: None,
        source: "manual".to_string(),
        icon_data_url: None,
        gpu_preference: "high_performance".to_string(),
        added_at: 1000,
    };
    db.upsert_game(&g).expect("upsert");

    let s1 = SessionSummary {
        id: "s-1".to_string(),
        exe_name: "demo-shooter.exe".to_string(),
        game_title: Some("Demo Shooter".to_string()),
        started_at: 2000,
        ended_at: Some(12000),
        duration_ms: Some(10000),
        gpu_name: Some("RTX GPU".to_string()),
        is_igpu_warning: false,
        avg_fps: Some(140.0),
        p99_fps: Some(105.0),
        p999_fps: Some(80.0),
        stutter_count: 0,
        self_cpu_pct: Some(0.3),
        self_ram_mb: Some(25.0),
    };
    let cfg = ConfigSnapshot {
        session_id: "s-1".to_string(),
        power_source: "ac".to_string(),
        power_mode: Some("balanced".to_string()),
        hags_enabled: Some(true),
        game_mode: Some(true),
        vrr_enabled: Some(true),
        overlays: vec![],
        gpu_list: vec![],
    };
    db.save_full_session(&s1, &[], &mut [], &mut [], &cfg)
        .expect("save");

    let stats = db.get_game_stats("g-1").expect("query").expect("found");
    assert_eq!(stats.session_count, 1);
    assert_eq!(stats.avg_fps, Some(140.0));
    assert_eq!(stats.smoothness_score, 100);

    db.remove_game("g-1").expect("delete");
    assert_eq!(db.count_games().unwrap(), 0);
}

#[test]
fn reanalyze_all_sessions_prunes_fg_false_spikes_and_rebuilds_findings() {
    let mut db = FrameMdDb::open_in_memory().expect("in-memory");
    let sid = "01940000-0000-7000-8000-000000000099".to_string();
    let session = SessionSummary {
        id: sid.clone(),
        exe_name: "fg-game.exe".to_string(),
        game_title: Some("FG Test Game".to_string()),
        started_at: 1_764_590_000_000,
        ended_at: Some(1_764_590_060_000),
        duration_ms: Some(60_000),
        gpu_name: Some("RTX 4060".to_string()),
        is_igpu_warning: false,
        avg_fps: Some(180.0),
        p99_fps: Some(72.0),
        p999_fps: Some(35.0),
        stutter_count: 2,
        self_cpu_pct: Some(0.4),
        self_ram_mb: Some(25.0),
    };
    let buckets = vec![FrameBucket {
        session_id: sid.clone(),
        t_offset_ms: 1000,
        ft_median_ms: 0.41, // pre-fix uncoalesced Frame-Gen median
        ft_p99_ms: 14.0,
        ft_max_ms: 185.0,
        gpu_busy_ms: Some(4.5),
        cpu_util_pct: Some(50.0),
        gpu_util_pct: Some(95.0),
        vram_ded_mb: Some(7650.0), // > 93% of 8188 MB
        vram_shared_mb: Some(300.0),
        gpu_temp_c: Some(72.0),
        perf_limit_pct: Some(0.0),
        net_gateway_ms: None,
        net_external_ms: None,
        net_loss_pct: None,
    }];
    let mut spikes = vec![
        SpikeEvent {
            id: 0,
            session_id: sid.clone(),
            t_offset_ms: 1000,
            frame_time_ms: 11.2, // false FG minor spike
            baseline_ms: 0.41,
            severity: "minor".to_string(),
            cause_tags: vec![],
            evidence: json!({}),
        },
        SpikeEvent {
            id: 0,
            session_id: sid.clone(),
            t_offset_ms: 2000,
            frame_time_ms: 185.0, // genuine freeze
            baseline_ms: 5.5,
            severity: "freeze".to_string(),
            cause_tags: vec!["vram_spill".to_string()],
            evidence: json!({ "vram_pct": 93.4 }),
        },
    ];
    let mut findings = vec![];
    let cfg = ConfigSnapshot {
        session_id: sid.clone(),
        power_source: "ac".to_string(),
        power_mode: Some("balanced".to_string()),
        hags_enabled: Some(true),
        game_mode: Some(true),
        vrr_enabled: Some(true),
        overlays: vec![],
        gpu_list: vec![],
    };
    db.save_full_session(&session, &buckets, &mut spikes, &mut findings, &cfg)
        .expect("save");

    let updated = db.reanalyze_all_sessions(200, 200).expect("reanalyze");
    assert_eq!(updated, 1);

    let report = db.get_session_report(&sid).expect("load").expect("exists");
    assert_eq!(
        report.spike_events.len(),
        1,
        "false <21ms FG spike must be pruned"
    );
    assert!(
        report.frame_buckets[0].ft_median_ms >= 4.0,
        "sub-ms FG median must be repaired"
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule_id == "VRAM_OVERCOMMIT"),
        "reanalysis must rebuild VRAM_OVERCOMMIT finding"
    );
}

#[test]
fn bookmarks_network_summary_and_setting_measurements_roundtrip() {
    let mut db = FrameMdDb::open_in_memory().expect("in-memory");
    let sid = "01940000-0000-7000-8000-000000000077".to_string();
    let session = SessionSummary {
        id: sid.clone(),
        exe_name: "lol.exe".to_string(),
        game_title: Some("League of Legends".to_string()),
        started_at: 1_764_590_000_000,
        ended_at: Some(1_764_590_060_000),
        duration_ms: Some(60_000),
        gpu_name: Some("RTX 4060".to_string()),
        is_igpu_warning: false,
        avg_fps: Some(210.0),
        p99_fps: Some(145.0),
        p999_fps: Some(110.0),
        stutter_count: 1,
        self_cpu_pct: Some(0.3),
        self_ram_mb: Some(26.0),
    };
    let buckets = vec![
        FrameBucket {
            session_id: sid.clone(),
            t_offset_ms: 1000,
            ft_median_ms: 4.8,
            ft_p99_ms: 6.5,
            ft_max_ms: 9.0,
            gpu_busy_ms: Some(3.0),
            cpu_util_pct: Some(42.0),
            gpu_util_pct: Some(55.0),
            vram_ded_mb: Some(1800.0),
            vram_shared_mb: Some(0.0),
            gpu_temp_c: Some(60.0),
            perf_limit_pct: Some(0.0),
            net_gateway_ms: Some(1.5),
            net_external_ms: Some(28.0),
            net_loss_pct: Some(0.0),
        },
        FrameBucket {
            session_id: sid.clone(),
            t_offset_ms: 2000,
            ft_median_ms: 4.9,
            ft_p99_ms: 7.0,
            ft_max_ms: 9.2,
            gpu_busy_ms: Some(3.1),
            cpu_util_pct: Some(44.0),
            gpu_util_pct: Some(56.0),
            vram_ded_mb: Some(1820.0),
            vram_shared_mb: Some(0.0),
            gpu_temp_c: Some(61.0),
            perf_limit_pct: Some(0.0),
            net_gateway_ms: Some(2.0),
            net_external_ms: Some(132.0),
            net_loss_pct: Some(0.0),
        },
    ];
    let mut bookmarks = vec![UserBookmark {
        id: 0,
        session_id: sid.clone(),
        t_offset_ms: 2000,
        verdict: "isp_internet".to_string(),
        fps_at_mark: Some(204.1),
        worst_ft_ms: None,
        gateway_ms: Some(2.0),
        external_ms: Some(132.0),
        summary_key: "bookmark.verdict.isp_internet".to_string(),
        params: json!({ "sec": "2.0", "ext_ms": "132" }),
    }];
    let cfg = ConfigSnapshot {
        session_id: sid.clone(),
        power_source: "ac".to_string(),
        power_mode: Some("best_performance".to_string()),
        hags_enabled: Some(true),
        game_mode: Some(true),
        vrr_enabled: Some(true),
        overlays: vec![],
        gpu_list: vec![],
    };

    db.save_full_session_with_bookmarks(&session, &buckets, &mut [], &mut [], &cfg, &mut bookmarks)
        .expect("save session with bookmarks");

    let report = db.get_session_report(&sid).expect("load").expect("exists");
    assert_eq!(report.bookmarks.len(), 1);
    assert_eq!(report.bookmarks[0].verdict, "isp_internet");
    assert_eq!(report.bookmarks[0].external_ms, Some(132.0));
    let net = report.network_summary.expect("network_summary populated");
    assert_eq!(net.samples_count, 2);
    assert_eq!(net.external_peak_ms, Some(132.0));

    let m = SettingAbMeasurement {
        game_exe: "lol.exe".to_string(),
        setting_id: "shadows".to_string(),
        before_session_id: sid.clone(),
        after_session_id: "s-after".to_string(),
        avg_fps_delta: 24.5,
        avg_fps_delta_pct: 12.1,
        p99_fps_delta: 18.0,
        p99_fps_delta_pct: 14.2,
        stutter_delta: -2,
        note: "High -> Low".to_string(),
        measured_at: 1_764_591_000_000,
    };
    db.upsert_setting_measurement(&m)
        .expect("upsert measurement");
    let listed = db
        .list_setting_measurements("lol.exe")
        .expect("list measurements");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].setting_id, "shadows");
    assert!((listed[0].avg_fps_delta - 24.5).abs() < 0.01);

    db.delete_setting_measurement("lol.exe", "shadows")
        .expect("delete measurement");
    assert!(db
        .list_setting_measurements("lol.exe")
        .expect("list empty")
        .is_empty());
}
