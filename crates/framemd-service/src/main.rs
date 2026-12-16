use framemd_core::{AppSettings, SessionReport};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("status");

    let db_override = flag_value(&args, "--db").map(PathBuf::from);

    if cmd == "daemon" {
        if let Err(err) = framemd_service::daemon::run_daemon() {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }

    let res: Result<serde_json::Value, String> = match cmd {
        "audit" => {
            let report = framemd_service::run_health_audit();
            serde_json::to_value(report).map_err(|e| e.to_string())
        }
        "hw-profile" => {
            let prof = framemd_service::get_hardware_profile();
            serde_json::to_value(prof).map_err(|e| e.to_string())
        }
        "live-snapshot" => {
            let mut mon = framemd_service::live_monitor::LiveMonitorState::new();
            std::thread::sleep(std::time::Duration::from_millis(200));
            let snap = mon.sample(framemd_service::is_watcher_running());
            serde_json::to_value(snap).map_err(|e| e.to_string())
        }
        "status" => framemd_service::get_service_status(db_override)
            .and_then(|s| serde_json::to_value(s).map_err(|e| e.to_string())),
        "session-list" => {
            let game = flag_value(&args, "--game");
            framemd_service::list_sessions(game, db_override)
                .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
        }
        "session-get" => {
            let id = flag_value(&args, "--id").unwrap_or_default();
            if id.is_empty() {
                Err("Missing --id <session_id>".to_string())
            } else {
                framemd_service::get_session_report(&id, db_override).and_then(
                    |r: Option<SessionReport>| serde_json::to_value(r).map_err(|e| e.to_string()),
                )
            }
        }
        "games-list" => framemd_service::list_games(db_override)
            .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string())),
        "games-discover" => framemd_service::discover_and_save_games(db_override)
            .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string())),
        "clean-legacy" => framemd_service::clean_legacy_and_sync(db_override),
        "reanalyze-sessions" => framemd_service::reanalyze_all_sessions(db_override)
            .map(|count| serde_json::json!({ "reanalyzed_sessions": count })),
        "session-delete" => {
            let id = flag_value(&args, "--id").unwrap_or_default();
            if id.is_empty() {
                Err("Missing --id <session_id>".to_string())
            } else {
                framemd_service::delete_session(&id, db_override)
                    .map(|deleted| serde_json::json!({ "deleted": deleted }))
            }
        }
        "games-add" => {
            let path = flag_value(&args, "--exe").unwrap_or_default();
            let title = flag_value(&args, "--name");
            if path.is_empty() {
                Err("Missing --exe <path>".to_string())
            } else {
                framemd_service::add_game(&path, title, Some("manual".to_string()), db_override)
                    .and_then(|g| serde_json::to_value(g).map_err(|e| e.to_string()))
            }
        }
        "record" => {
            let dur = flag_value(&args, "--duration-sec")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(15);
            let exe = flag_value(&args, "--exe");
            framemd_service::recorder::record_live_session(dur, exe, db_override)
                .and_then(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
        }
        "benchmark-10k" => framemd_service::recorder::run_10k_benchmark(db_override)
            .and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string())),
        "settings-get" => {
            let s = framemd_service::load_settings();
            serde_json::to_value(s).map_err(|e| e.to_string())
        }
        "settings-set" => {
            let payload = flag_value(&args, "--payload").unwrap_or_default();
            serde_json::from_str::<AppSettings>(&payload)
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    framemd_service::save_settings(&s)?;
                    serde_json::to_value(s).map_err(|e| e.to_string())
                })
        }
        "sync-docs" => {
            let root = flag_value(&args, "--root")
                .map(PathBuf::from)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            sync_docs_from_thresholds(&root)
        }
        "run-validation" => {
            let report = framemd_service::validation::run_full_validation_suite();
            serde_json::to_value(report).map_err(|e| e.to_string())
        }
        "verify-presentmon-csv" => {
            let csv = flag_value(&args, "--csv").unwrap_or_default();
            let exe = flag_value(&args, "--exe");
            if csv.is_empty() {
                Err("Missing --csv <path>".to_string())
            } else {
                framemd_service::validation::verify_presentmon_csv_file(
                    std::path::Path::new(&csv),
                    exe.as_deref(),
                )
            }
        }
        "export-diag" => Ok(framemd_service::validation::build_pii_free_diagnostic_bundle()),
        "compare" => {
            let before = flag_value(&args, "--before").unwrap_or_default();
            let after = flag_value(&args, "--after").unwrap_or_default();
            if before.is_empty() || after.is_empty() {
                Err("Missing --before <id> and --after <id>".to_string())
            } else {
                framemd_service::compare_sessions(&before, &after, db_override)
                    .and_then(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
            }
        }
        "export-html" => {
            let id = flag_value(&args, "--id").unwrap_or_default();
            let out = flag_value(&args, "--out").unwrap_or_default();
            let locale = flag_value(&args, "--lang").unwrap_or_else(|| "tr".to_string());
            if id.is_empty() || out.is_empty() {
                Err("Missing --id <session_id> and --out <path.html>".to_string())
            } else {
                framemd_service::get_session_report(&id, db_override).and_then(|opt| {
                    let rep = opt.ok_or_else(|| format!("Session not found: {id}"))?;
                    framemd_service::exporter::write_session_html_to_path(
                        &rep,
                        std::path::Path::new(&out),
                        &locale,
                    )?;
                    Ok(serde_json::json!({ "exported_html": out }))
                })
            }
        }
        other => Err(format!("Unknown subcommand: {other}")),
    };

    match res {
        Ok(val) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string())
            );
        }
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn sync_docs_from_thresholds(root: &std::path::Path) -> Result<serde_json::Value, String> {
    let cfg_dir = root.join("config");
    let docs_dir = root.join("docs");
    std::fs::create_dir_all(&cfg_dir)
        .and_then(|_| std::fs::create_dir_all(&docs_dir))
        .map_err(|e| e.to_string())?;
    let cfg_json = serde_json::to_string_pretty(&framemd_core::canonical_config())
        .map_err(|e| e.to_string())?
        + "\n";
    let rules_md = framemd_core::render_diagnostic_rules_markdown();
    let cfg_path = cfg_dir.join("thresholds.json");
    let rules_path = docs_dir.join("DIAGNOSTIC_RULES.md");
    std::fs::write(&cfg_path, cfg_json).map_err(|e| e.to_string())?;
    std::fs::write(&rules_path, rules_md).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "thresholds_json": cfg_path.display().to_string(),
        "diagnostic_rules_md": rules_path.display().to_string(),
    }))
}
