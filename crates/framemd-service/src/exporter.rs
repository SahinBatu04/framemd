use crate::{games, hw_profile};
use base64::Engine;
use chrono::{DateTime, Utc};
use framemd_core::{compute_session_smoothness_score, FrameBucket, HardwareProfile, SessionReport};
use std::path::Path;

/// Builds a strictly PII-free, completely offline single-file HTML report (with inline SVG chart).
/// Never embeds usernames, hostnames, or local file paths.
pub fn render_session_html_report(
    report: &SessionReport,
    hw: &HardwareProfile,
    locale: &str,
) -> String {
    let is_tr = locale.eq_ignore_ascii_case("tr");
    let score = compute_session_smoothness_score(report);
    let score_color = if score >= 85 && !report.session.is_igpu_warning {
        "#22c55e"
    } else if score >= 60 && !report.session.is_igpu_warning {
        "#f59e0b"
    } else {
        "#ef4444"
    };

    let title_raw = report
        .session
        .game_title
        .as_deref()
        .unwrap_or(&report.session.exe_name);
    let game_title = html_escape(title_raw);
    let exe_name = html_escape(&report.session.exe_name);
    let gpu_name = html_escape(report.session.gpu_name.as_deref().unwrap_or("GPU"));
    let cpu_name = html_escape(&hw.cpu_name);

    let date_str = DateTime::<Utc>::from_timestamp_millis(report.session.started_at)
        .map(|dt| dt.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|| "—".to_string());
    let dur_secs = report.session.duration_ms.unwrap_or(0) / 1000;
    let dur_str = if dur_secs >= 60 {
        format!("{}m {}s", dur_secs / 60, dur_secs % 60)
    } else {
        format!("{dur_secs}s")
    };

    let avg_fps = fmt_opt(report.session.avg_fps, 1);
    let low1_fps = fmt_opt(report.session.p99_fps, 1);
    let low01_fps = fmt_opt(report.session.p999_fps, 1);
    let stutters = report.session.stutter_count;

    let svg_chart = build_inline_fps_svg(&report.frame_buckets, report);

    let bn_html = if let Some(ref bn) = report.bottleneck {
        let bound_lbl = match (bn.bound_type.as_str(), is_tr) {
            ("gpu_bound", true) => "GPU Limitli (Normal)",
            ("gpu_bound", false) => "GPU-Bound (Balanced)",
            ("cpu_bound", true) => "CPU / Tek Çekirdek Limitli",
            ("cpu_bound", false) => "CPU / Single-Thread Limited",
            ("stutter_bound", true) => "Anlık Donma Baskılı",
            ("stutter_bound", false) => "Stutter / Freeze Limited",
            (_, true) => "Dengeli / FPS Sınırlı",
            (_, false) => "Balanced / Frame-Capped",
        };
        let cpu_t = bn
            .cpu_temp_peak_c
            .map(|c| format!("{c:.1}°C"))
            .unwrap_or_else(|| "—".to_string());
        let gpu_t = bn
            .gpu_temp_peak_c
            .map(|c| format!("{c:.0}°C"))
            .unwrap_or_else(|| "—".to_string());
        let vram_s = match (bn.vram_peak_mb, bn.vram_peak_pct) {
            (Some(u), Some(p)) => {
                format!(
                    "{:.1} / {:.1} GB ({p:.0}%)",
                    u / 1024.0,
                    bn.vram_total_mb / 1024.0
                )
            }
            _ => "—".to_string(),
        };
        let ram_s = bn
            .min_free_ram_mb
            .map(|m| format!("{m} MB"))
            .unwrap_or_else(|| "—".to_string());

        format!(
            r#"<section class="card">
  <h2>{}</h2>
  <div class="grid4">
    <div class="pill"><span>{}</span><strong>{}</strong></div>
    <div class="pill"><span>{}</span><strong>CPU {}% ({}) · GPU {}% ({})</strong></div>
    <div class="pill"><span>{}</span><strong>{}</strong></div>
    <div class="pill"><span>{}</span><strong>{}</strong></div>
  </div>
</section>"#,
            if is_tr {
                "Donanım Darboğazı ve Sistem Özeti"
            } else {
                "Hardware Bottleneck & Envelope Summary"
            },
            if is_tr { "Profil" } else { "Profile" },
            html_escape(bound_lbl),
            if is_tr {
                "Yük & Tepe Sıcaklık"
            } else {
                "Load & Peak Temp"
            },
            bn.cpu_util_avg.round() as i32,
            cpu_t,
            bn.gpu_util_avg.round() as i32,
            gpu_t,
            if is_tr { "Tepe VRAM" } else { "Peak VRAM" },
            vram_s,
            if is_tr {
                "En Düşük Boş RAM"
            } else {
                "Lowest Free RAM"
            },
            ram_s,
        )
    } else {
        String::new()
    };

    let findings_rows = if report.findings.is_empty() {
        format!(
            r#"<p class="muted">{}</p>"#,
            if is_tr {
                "Bu oturumda korelasyon eşiğini aşan bir darboğaz veya ayar çakışması tespit edilmedi."
            } else {
                "No bottlenecks, throttling, or configuration conflicts exceeded correlation thresholds."
            }
        )
    } else {
        let mut rows = String::new();
        for f in &report.findings {
            let sev_cls = match f.severity.as_str() {
                "critical" => "crit",
                "warning" => "warn",
                _ => "info",
            };
            let lift_s = f
                .lift_score
                .map(|l| format!(" · Lift {l:.2}"))
                .unwrap_or_default();
            let params_summary = summarize_finding_params(&f.params);
            rows.push_str(&format!(
                r#"<div class="finding {sev_cls}">
  <div class="f-head">
    <span class="tag {sev_cls}">{}</span>
    <strong>{}</strong>
    <span class="meta">{} {} · {}{}</span>
  </div>
  {}
</div>"#,
                html_escape(&f.severity.to_uppercase()),
                html_escape(&f.rule_id),
                f.affected_spikes,
                if is_tr { "takılma" } else { "spikes" },
                html_escape(&f.confidence),
                lift_s,
                if params_summary.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<div class="f-params">{}</div>"#,
                        html_escape(&params_summary)
                    )
                }
            ));
        }
        rows
    };

    let lbl_score = if is_tr {
        "Akıcılık Puanı"
    } else {
        "Smoothness Score"
    };
    let lbl_avg = if is_tr { "Ort. FPS" } else { "Avg FPS" };
    let lbl_low1 = if is_tr { "%1 Low" } else { "1% Low" };
    let lbl_low01 = if is_tr { "%0.1 Low" } else { "0.1% Low" };
    let lbl_stut = if is_tr { "Takılma" } else { "Stutters" };
    let lbl_chart = if is_tr {
        "Zaman İçinde FPS Akıcılığı"
    } else {
        "FPS Smoothness Timeline"
    };
    let lbl_find = if is_tr {
        "Teşhis Bulguları (Korelasyon ≠ Nedensellik)"
    } else {
        "Diagnostic Findings (Correlation != Causation)"
    };
    let footer_note = if is_tr {
        "FrameMD v0.1.0 tarafından üretildi · Pasif ve Sıfır Enjeksiyonlu Telemetri · Kişisel Bilgi İçermez (PII-Free)"
    } else {
        "Generated by FrameMD v0.1.0 · Passive Zero-Injection Telemetry · PII-Free Shareable Report"
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="{locale}">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>FrameMD Report — {game_title}</title>
<style>
  :root {{ --bg:#0d0e11; --s1:#16181d; --s2:#1d2027; --border:#2b2f3a; --ink:#f3f4f6; --muted:#9ca3af; --amber:#f59e0b; --ok:#22c55e; --crit:#ef4444; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; background:var(--bg); color:var(--ink); font-family:system-ui,-apple-system,"Segoe UI",sans-serif; padding:28px 18px; }}
  .wrap {{ max-width:1040px; margin:0 auto; display:flex; flex-direction:column; gap:14px; }}
  .card {{ background:var(--s1); border:1px solid var(--border); border-radius:10px; padding:16px 18px; }}
  .hero {{ display:flex; justify-content:space-between; align-items:center; gap:16px; flex-wrap:wrap; }}
  .brand {{ font-size:12px; letter-spacing:.08em; text-transform:uppercase; color:var(--amber); font-weight:700; }}
  h1 {{ margin:4px 0 6px; font-size:26px; }}
  h2 {{ margin:0 0 12px; font-size:14px; text-transform:uppercase; letter-spacing:.05em; color:var(--muted); }}
  .sub {{ color:var(--muted); font-size:13px; font-family:ui-monospace,Consolas,monospace; }}
  .score {{ width:78px; height:78px; border-radius:50%; border:4px solid {score_color}; display:flex; flex-direction:column; align-items:center; justify-content:center; flex-shrink:0; }}
  .score strong {{ font-size:26px; line-height:1; }}
  .score span {{ font-size:10px; color:var(--muted); }}
  .grid4 {{ display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); gap:10px; }}
  .kpi {{ background:var(--s2); border:1px solid var(--border); border-radius:8px; padding:12px; }}
  .kpi span {{ display:block; font-size:11px; text-transform:uppercase; color:var(--muted); }}
  .kpi strong {{ display:block; margin-top:4px; font-size:22px; font-family:ui-monospace,Consolas,monospace; }}
  .kpi strong.amber {{ color:var(--amber); }}
  .pill {{ background:var(--s2); border:1px solid var(--border); border-radius:6px; padding:10px; }}
  .pill span {{ display:block; font-size:10.5px; text-transform:uppercase; color:var(--muted); }}
  .pill strong {{ display:block; margin-top:4px; font-size:13px; font-family:ui-monospace,Consolas,monospace; }}
  .finding {{ background:var(--s2); border:1px solid var(--border); border-left:4px solid var(--amber); border-radius:6px; padding:10px 12px; margin-bottom:8px; }}
  .finding.crit {{ border-left-color:var(--crit); }}
  .finding.info {{ border-left-color:#38bdf8; }}
  .f-head {{ display:flex; align-items:center; gap:8px; flex-wrap:wrap; }}
  .tag {{ font-size:10px; font-weight:700; padding:2px 6px; border-radius:4px; background:rgba(245,158,11,.15); color:var(--amber); }}
  .tag.crit {{ background:rgba(239,68,68,.18); color:var(--crit); }}
  .tag.info {{ background:rgba(56,189,248,.16); color:#38bdf8; }}
  .meta {{ font-size:12px; color:var(--muted); font-family:ui-monospace,Consolas,monospace; margin-left:auto; }}
  .f-params {{ margin-top:6px; font-size:12px; color:var(--muted); font-family:ui-monospace,Consolas,monospace; }}
  .muted {{ color:var(--muted); font-size:13px; margin:0; }}
  footer {{ text-align:center; font-size:11.5px; color:var(--muted); margin-top:6px; }}
  @media (max-width:720px) {{ .grid4 {{ grid-template-columns:repeat(2,minmax(0,1fr)); }} }}
</style>
</head>
<body>
<div class="wrap">
  <header class="card hero">
    <div>
      <div class="brand">FRAMEMD · {lbl_score}</div>
      <h1>{game_title}</h1>
      <div class="sub">{exe_name} · {date_str} · {dur_str}</div>
      <div class="sub" style="margin-top:4px">{cpu_name} · {gpu_name} · {ram_gb:.0} GB RAM · {disp_w}×{disp_h}@{disp_hz}Hz</div>
    </div>
    <div class="score"><strong>{score}</strong><span>/100</span></div>
  </header>

  <section class="grid4">
    <div class="kpi"><span>{lbl_avg}</span><strong class="amber">{avg_fps} FPS</strong></div>
    <div class="kpi"><span>{lbl_low1}</span><strong>{low1_fps} FPS</strong></div>
    <div class="kpi"><span>{lbl_low01}</span><strong>{low01_fps} FPS</strong></div>
    <div class="kpi"><span>{lbl_stut}</span><strong>{stutters}</strong></div>
  </section>

  {bn_html}

  <section class="card">
    <h2>{lbl_chart}</h2>
    {svg_chart}
  </section>

  <section class="card">
    <h2>{lbl_find}</h2>
    {findings_rows}
  </section>

  <footer>{footer_note}</footer>
</div>
</body>
</html>
"#,
        ram_gb = hw.ram_total_gb,
        disp_w = hw.display_width,
        disp_h = hw.display_height,
        disp_hz = hw.display_refresh_hz,
    )
}

/// Saves a PII-free standalone HTML report for `report` via native Windows Save File dialog.
pub fn export_session_html_with_dialog(
    report: &SessionReport,
    locale: &str,
) -> Result<Option<String>, String> {
    let hw = hw_profile::collect_hardware_profile();
    let html = render_session_html_report(report, &hw, locale);
    let slug = sanitize_filename(
        report
            .session
            .game_title
            .as_deref()
            .unwrap_or(&report.session.exe_name),
    );
    let default_name = format!("FrameMD_{slug}.html");
    let Some(path) = games::dialogs::pick_save_file_dialog(
        &default_name,
        "HTML Report (*.html)",
        "*.html",
        "html",
    ) else {
        return Ok(None);
    };
    std::fs::write(&path, html).map_err(|e| format!("Failed writing HTML report: {e}"))?;
    Ok(Some(path))
}

/// Validates base64-encoded PNG bytes (from the UI's HiDPI card canvas) and saves via native
/// Windows Save File dialog.
pub fn save_png_card_with_dialog(
    default_slug: &str,
    png_base64: &str,
) -> Result<Option<String>, String> {
    let raw_b64 = png_base64
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(png_base64);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw_b64.trim())
        .map_err(|e| format!("Invalid PNG base64 payload: {e}"))?;
    validate_png_magic(&bytes)?;

    let slug = sanitize_filename(default_slug);
    let default_name = format!("FrameMD_{slug}.png");
    let Some(path) =
        games::dialogs::pick_save_file_dialog(&default_name, "PNG Image (*.png)", "*.png", "png")
    else {
        return Ok(None);
    };
    std::fs::write(&path, bytes).map_err(|e| format!("Failed writing PNG card: {e}"))?;
    Ok(Some(path))
}

/// Writes an HTML report directly to `out_path` (used by CLI `export-html`).
pub fn write_session_html_to_path(
    report: &SessionReport,
    out_path: &Path,
    locale: &str,
) -> Result<(), String> {
    let hw = hw_profile::collect_hardware_profile();
    let html = render_session_html_report(report, &hw, locale);
    std::fs::write(out_path, html).map_err(|e| format!("Failed writing HTML report: {e}"))
}

pub fn validate_png_magic(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 16 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("Invalid PNG header magic".to_string());
    }
    Ok(())
}

fn build_inline_fps_svg(buckets: &[FrameBucket], report: &SessionReport) -> String {
    if buckets.is_empty() {
        return r#"<p class="muted">No frame buckets available.</p>"#.to_string();
    }
    let w = 960.0_f64;
    let h = 210.0_f64;
    let pad_l = 46.0_f64;
    let pad_r = 16.0_f64;
    let pad_t = 16.0_f64;
    let pad_b = 26.0_f64;
    let plot_w = w - pad_l - pad_r;
    let plot_h = h - pad_t - pad_b;

    let step = (buckets.len() / 200).max(1);
    let sampled: Vec<(i64, f64)> = buckets
        .iter()
        .step_by(step)
        .map(|b| (b.t_offset_ms, (1000.0 / b.ft_median_ms.max(0.5)).min(500.0)))
        .collect();

    let max_t = sampled.last().map(|p| p.0).unwrap_or(1000).max(1) as f64;
    let max_fps = sampled
        .iter()
        .map(|p| p.1)
        .fold(60.0_f64, f64::max)
        .max(60.0)
        * 1.12;

    let mut pts = String::new();
    for (t_ms, fps) in &sampled {
        let x = pad_l + ((*t_ms as f64 / max_t) * plot_w);
        let y = pad_t + plot_h - ((fps / max_fps) * plot_h);
        pts.push_str(&format!("{x:.1},{y:.1} "));
    }

    let mut freeze_dots = String::new();
    for sp in report
        .spike_events
        .iter()
        .filter(|s| s.severity == "freeze")
        .take(30)
    {
        let x = pad_l + (((sp.t_offset_ms as f64).clamp(0.0, max_t) / max_t) * plot_w);
        freeze_dots.push_str(&format!(
            r##"<circle cx="{x:.1}" cy="{:.1}" r="4" fill="#ef4444" />"##,
            pad_t + plot_h - 6.0
        ));
    }

    let y_60 = pad_t + plot_h - ((60.0 / max_fps).min(1.0) * plot_h);
    format!(
        r##"<svg viewBox="0 0 {w} {h}" width="100%" height="210" role="img" aria-label="FPS Timeline">
  <rect x="{pad_l}" y="{pad_t}" width="{plot_w}" height="{plot_h}" fill="#121318" stroke="#2b2f3a" />
  <line x1="{pad_l}" y1="{y_60:.1}" x2="{:.1}" y2="{y_60:.1}" stroke="#3f4452" stroke-dasharray="4 4" />
  <text x="6" y="{:.1}" fill="#9ca3af" font-size="11" font-family="monospace">{:.0}</text>
  <text x="6" y="{:.1}" fill="#9ca3af" font-size="11" font-family="monospace">60</text>
  <text x="6" y="{:.1}" fill="#9ca3af" font-size="11" font-family="monospace">0</text>
  <polyline fill="none" stroke="#f59e0b" stroke-width="2" points="{pts}" />
  {freeze_dots}
</svg>"##,
        pad_l + plot_w,
        pad_t + 10.0,
        max_fps,
        y_60 + 4.0,
        pad_t + plot_h,
    )
}

fn summarize_finding_params(params: &serde_json::Value) -> String {
    let Some(obj) = params.as_object() else {
        return String::new();
    };
    let mut parts = Vec::new();
    for (k, v) in obj {
        let val = match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        parts.push(format!("{k}={val}"));
    }
    parts.join(" · ")
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "Session".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn fmt_opt(v: Option<f64>, digits: usize) -> String {
    v.map(|x| format!("{x:.digits$}"))
        .unwrap_or_else(|| "—".to_string())
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use framemd_core::{SessionSummary, SpikeEvent};
    use serde_json::json;

    #[test]
    fn html_export_is_self_contained_escapes_xss_and_has_zero_pii() {
        let rep = SessionReport {
            session: SessionSummary {
                id: "s-exp".to_string(),
                exe_name: "game<script>.exe".to_string(),
                game_title: Some("Cyber <img onerror=alert(1)> Game".to_string()),
                started_at: 1_765_000_000_000,
                ended_at: Some(1_765_000_060_000),
                duration_ms: Some(60_000),
                gpu_name: Some("RTX 4060".to_string()),
                is_igpu_warning: false,
                avg_fps: Some(144.2),
                p99_fps: Some(102.5),
                p999_fps: Some(81.0),
                stutter_count: 1,
                self_cpu_pct: Some(0.4),
                self_ram_mb: Some(28.0),
            },
            frame_buckets: vec![FrameBucket {
                session_id: "s-exp".to_string(),
                t_offset_ms: 1000,
                ft_median_ms: 6.9,
                ft_p99_ms: 9.8,
                ft_max_ms: 120.0,
                gpu_busy_ms: Some(5.2),
                cpu_util_pct: Some(40.0),
                gpu_util_pct: Some(92.0),
                vram_ded_mb: Some(5100.0),
                vram_shared_mb: Some(0.0),
                gpu_temp_c: Some(70.0),
                perf_limit_pct: Some(0.0),
                net_gateway_ms: None,
                net_external_ms: None,
                net_loss_pct: None,
            }],
            spike_events: vec![SpikeEvent {
                id: 1,
                session_id: "s-exp".to_string(),
                t_offset_ms: 1000,
                frame_time_ms: 120.0,
                baseline_ms: 6.9,
                severity: "freeze".to_string(),
                cause_tags: vec![],
                evidence: json!({}),
            }],
            findings: vec![],
            config_snapshot: None,
            bottleneck: None,
            bookmarks: vec![],
            network_summary: None,
        };
        let hw = HardwareProfile {
            system_manufacturer: "OEM".to_string(),
            system_model: "TestPC".to_string(),
            board_manufacturer: "OEM".to_string(),
            board_product: "Board".to_string(),
            os_caption: "Windows 11".to_string(),
            os_build: "26200".to_string(),
            cpu_name: "Test Ryzen 6C".to_string(),
            cpu_cores: 6,
            cpu_threads: 12,
            cpu_max_mhz: 4300,
            ram_total_gb: 16.0,
            ram_speed_mts: Some(5600),
            ram_stick_count: 2,
            ram_manufacturer: None,
            gpus: vec![],
            display_width: 1920,
            display_height: 1080,
            display_refresh_hz: 144,
            display_max_refresh_hz: 144,
            disks: vec![],
            hags_enabled: Some(true),
            hags_supported: Some(true),
            game_mode_enabled: Some(true),
            vrr_enabled: Some(true),
            power_source: "ac".to_string(),
            power_scheme_name: "Balanced".to_string(),
            anticheat_detected: vec![],
        };

        let html = render_session_html_report(&rep, &hw, "tr");
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("<svg viewBox="));
        assert!(html.contains("144.2 FPS"));
        assert!(!html.contains("<script>"), "raw HTML tags must be escaped");
        assert!(
            !html.contains("<img onerror="),
            "raw img tags must be escaped"
        );
        assert!(
            !html.contains("http://") && !html.contains("https://"),
            "must be 100% offline self-contained"
        );
    }

    #[test]
    fn png_magic_validation_accepts_png_and_rejects_corrupt_bytes() {
        assert!(validate_png_magic(b"not-a-png-file-at-all").is_err());
        let mut fake_png = b"\x89PNG\r\n\x1a\n".to_vec();
        fake_png.extend_from_slice(&[0u8; 16]);
        assert!(validate_png_magic(&fake_png).is_ok());
    }
}
