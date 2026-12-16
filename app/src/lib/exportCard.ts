import type { HardwareProfile, SessionReport } from './types';
import { t, type Locale } from './i18n';

function computeScore(rep: SessionReport): number {
  let score = 100;
  const avg = rep.session.avg_fps ?? 60;
  const low = rep.session.p99_fps ?? avg;
  if (avg < 30) score -= 35;
  else if (avg < 55) score -= 18;
  if (avg > 0 && low / avg < 0.5) score -= 18;
  else if (avg > 0 && low / avg < 0.75) score -= 8;
  score -= Math.min(30, rep.session.stutter_count * 4);
  if (rep.session.is_igpu_warning) score -= 40;
  if (rep.findings.some((f) => f.severity === 'critical')) score -= 20;
  if (rep.findings.some((f) => f.severity === 'warning')) score -= 6;
  return Math.max(12, Math.min(100, Math.round(score)));
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + r);
  ctx.lineTo(x + w, y + h - r);
  ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  ctx.lineTo(x + r, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - r);
  ctx.lineTo(x, y + r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

/**
 * Renders a crisp 1200x675 (16:9) PII-free shareable PNG telemetry card using FrameMD's
 * loaded Pit Wall typography and returns a PNG data URL (`data:image/png;base64,...`).
 */
export function renderShareablePngCard(
  report: SessionReport,
  hw: HardwareProfile | null,
  locale: Locale,
): string {
  const W = 1200;
  const H = 675;
  const canvas = document.createElement('canvas');
  canvas.width = W;
  canvas.height = H;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    throw new Error('2D canvas context unavailable');
  }

  // Surface background
  ctx.fillStyle = '#0d0e11';
  ctx.fillRect(0, 0, W, H);

  // Subtle top amber hairline accent
  ctx.fillStyle = '#f59e0b';
  ctx.fillRect(0, 0, W, 4);

  // Header panel
  drawRoundedRect(ctx, 32, 24, W - 64, 118, 12);
  ctx.fillStyle = '#15171c';
  ctx.fill();
  ctx.strokeStyle = '#292d38';
  ctx.lineWidth = 1.5;
  ctx.stroke();

  // Brand tag
  ctx.fillStyle = '#f59e0b';
  ctx.font = '700 14px "IBM Plex Mono", Consolas, monospace';
  ctx.fillText('FRAMEMD · PIT WALL TELEMETRY CARD', 56, 54);

  // Game title
  const gameTitle = (report.session.game_title || report.session.exe_name).slice(0, 44);
  ctx.fillStyle = '#f3f4f6';
  ctx.font = '700 32px "IBM Plex Sans Condensed", "Segoe UI", sans-serif';
  ctx.fillText(gameTitle, 56, 94);

  // Anonymized hardware line (strictly PII-free)
  const durSecs = Math.round((report.session.duration_ms ?? 0) / 1000);
  const durLabel = durSecs >= 60 ? `${Math.floor(durSecs / 60)}m ${durSecs % 60}s` : `${durSecs}s`;
  const hwParts = [
    hw?.cpu_name || null,
    report.session.gpu_name || null,
    hw ? `${Math.round(hw.ram_total_gb)} GB RAM` : null,
    hw ? `${hw.display_width}x${hw.display_height}@${hw.display_refresh_hz}Hz` : null,
    durLabel,
  ].filter(Boolean);
  ctx.fillStyle = '#9ca3af';
  ctx.font = '400 13px "IBM Plex Mono", Consolas, monospace';
  ctx.fillText(hwParts.join(' · ').slice(0, 108), 56, 122);

  // Smoothness Score gauge ring on right side of header
  const score = computeScore(report);
  const scoreColor =
    score >= 85 && !report.session.is_igpu_warning
      ? '#22c55e'
      : score >= 60 && !report.session.is_igpu_warning
        ? '#f59e0b'
        : '#ef4444';

  const cx = W - 98;
  const cy = 83;
  ctx.beginPath();
  ctx.arc(cx, cy, 42, 0, Math.PI * 2);
  ctx.fillStyle = '#0f1116';
  ctx.fill();
  ctx.lineWidth = 6;
  ctx.strokeStyle = '#252932';
  ctx.stroke();

  ctx.beginPath();
  ctx.arc(cx, cy, 42, -Math.PI / 2, -Math.PI / 2 + (Math.PI * 2 * score) / 100);
  ctx.strokeStyle = scoreColor;
  ctx.lineCap = 'round';
  ctx.stroke();

  ctx.fillStyle = '#f3f4f6';
  ctx.font = '700 28px "IBM Plex Mono", Consolas, monospace';
  ctx.textAlign = 'center';
  ctx.fillText(String(score), cx, cy + 7);
  ctx.fillStyle = '#9ca3af';
  ctx.font = '500 10px "IBM Plex Mono", Consolas, monospace';
  ctx.fillText('/100', cx, cy + 23);
  ctx.textAlign = 'left';

  // KPI strip (4 boxes)
  const kpis = [
    {
      label: t(locale, 'kpi.avg_fps'),
      val: `${report.session.avg_fps != null ? report.session.avg_fps.toFixed(1) : '—'} FPS`,
      color: '#f59e0b',
    },
    {
      label: t(locale, 'kpi.p99_fps'),
      val: `${report.session.p99_fps != null ? report.session.p99_fps.toFixed(1) : '—'} FPS`,
      color: '#f3f4f6',
    },
    {
      label: t(locale, 'kpi.p999_fps'),
      val: `${report.session.p999_fps != null ? report.session.p999_fps.toFixed(1) : '—'} FPS`,
      color: '#f3f4f6',
    },
    {
      label: t(locale, 'kpi.stutters'),
      val: String(report.session.stutter_count),
      color: report.session.stutter_count > 3 ? '#ef4444' : '#22c55e',
    },
  ];
  const cardW = (W - 64 - 36) / 4;
  kpis.forEach((k, idx) => {
    const x = 32 + idx * (cardW + 12);
    const y = 158;
    drawRoundedRect(ctx, x, y, cardW, 88, 10);
    ctx.fillStyle = '#15171c';
    ctx.fill();
    ctx.strokeStyle = '#292d38';
    ctx.lineWidth = 1.2;
    ctx.stroke();

    ctx.fillStyle = '#9ca3af';
    ctx.font = '600 12px "IBM Plex Sans", "Segoe UI", sans-serif';
    ctx.fillText(k.label.toUpperCase(), x + 18, y + 28);

    ctx.fillStyle = k.color;
    ctx.font = '700 30px "IBM Plex Mono", Consolas, monospace';
    ctx.fillText(k.val, x + 18, y + 68);
  });

  // Mini FPS Timeline Panel (left 720px) + Findings Panel (right 396px)
  const midY = 262;
  const midH = 270;
  const chartBoxW = 724;
  drawRoundedRect(ctx, 32, midY, chartBoxW, midH, 10);
  ctx.fillStyle = '#15171c';
  ctx.fill();
  ctx.strokeStyle = '#292d38';
  ctx.stroke();

  ctx.fillStyle = '#9ca3af';
  ctx.font = '600 12px "IBM Plex Sans", "Segoe UI", sans-serif';
  ctx.fillText(t(locale, 'chart.title_simple').toUpperCase(), 52, midY + 26);

  const plotX = 76;
  const plotY = midY + 42;
  const plotW = chartBoxW - 64;
  const plotH = midH - 68;
  ctx.fillStyle = '#0f1116';
  ctx.fillRect(plotX, plotY, plotW, plotH);
  ctx.strokeStyle = '#242834';
  ctx.strokeRect(plotX, plotY, plotW, plotH);

  const buckets = report.frame_buckets;
  if (buckets.length > 1) {
    const step = Math.max(1, Math.floor(buckets.length / 220));
    const pts: { t: number; fps: number }[] = [];
    for (let i = 0; i < buckets.length; i += step) {
      const b = buckets[i];
      const fps = Math.min(400, 1000 / Math.max(0.5, b.ft_median_ms));
      pts.push({ t: b.t_offset_ms, fps });
    }
    const maxT = Math.max(1, pts[pts.length - 1].t);
    const maxFps = Math.max(60, ...pts.map((p) => p.fps)) * 1.12;

    // 60 FPS reference dashed line
    const y60 = plotY + plotH - (Math.min(1, 60 / maxFps) * plotH);
    ctx.save();
    ctx.setLineDash([5, 5]);
    ctx.strokeStyle = '#3f4554';
    ctx.beginPath();
    ctx.moveTo(plotX, y60);
    ctx.lineTo(plotX + plotW, y60);
    ctx.stroke();
    ctx.restore();

    ctx.fillStyle = '#7b8294';
    ctx.font = '500 11px "IBM Plex Mono", Consolas, monospace';
    ctx.fillText(`${Math.round(maxFps)}`, 40, plotY + 11);
    ctx.fillText('60', 48, y60 + 4);
    ctx.fillText('0', 54, plotY + plotH);

    ctx.beginPath();
    pts.forEach((p, idx) => {
      const px = plotX + (p.t / maxT) * plotW;
      const py = plotY + plotH - (p.fps / maxFps) * plotH;
      if (idx === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    ctx.strokeStyle = '#f59e0b';
    ctx.lineWidth = 2.4;
    ctx.stroke();

    // Freeze markers
    report.spike_events
      .filter((s) => s.severity === 'freeze')
      .slice(0, 24)
      .forEach((sp) => {
        const px = plotX + (Math.min(maxT, Math.max(0, sp.t_offset_ms)) / maxT) * plotW;
        ctx.beginPath();
        ctx.arc(px, plotY + plotH - 6, 4, 0, Math.PI * 2);
        ctx.fillStyle = '#ef4444';
        ctx.fill();
      });
  }

  // Right panel: Diagnostic Findings summary
  const rightX = 32 + chartBoxW + 14;
  const rightW = W - 32 - rightX;
  drawRoundedRect(ctx, rightX, midY, rightW, midH, 10);
  ctx.fillStyle = '#15171c';
  ctx.fill();
  ctx.strokeStyle = '#292d38';
  ctx.stroke();

  ctx.fillStyle = '#9ca3af';
  ctx.font = '600 12px "IBM Plex Sans", "Segoe UI", sans-serif';
  ctx.fillText(t(locale, 'findings.title').toUpperCase(), rightX + 18, midY + 26);

  if (report.findings.length === 0) {
    ctx.fillStyle = '#22c55e';
    ctx.font = '700 16px "IBM Plex Sans", "Segoe UI", sans-serif';
    ctx.fillText(t(locale, 'findings.empty_title'), rightX + 18, midY + 66);
    ctx.fillStyle = '#9ca3af';
    ctx.font = '400 13px "IBM Plex Sans", "Segoe UI", sans-serif';
    ctx.fillText(t(locale, 'findings.empty_desc_simple').slice(0, 48), rightX + 18, midY + 92);
  } else {
    report.findings.slice(0, 3).forEach((f, idx) => {
      const fy = midY + 42 + idx * 72;
      drawRoundedRect(ctx, rightX + 14, fy, rightW - 28, 62, 7);
      ctx.fillStyle = '#1d2028';
      ctx.fill();
      const sevCol =
        f.severity === 'critical' ? '#ef4444' : f.severity === 'warning' ? '#f59e0b' : '#38bdf8';
      ctx.fillStyle = sevCol;
      ctx.fillRect(rightX + 14, fy + 6, 4, 50);

      ctx.fillStyle = sevCol;
      ctx.font = '700 11px "IBM Plex Mono", Consolas, monospace';
      ctx.fillText(`${f.severity.toUpperCase()} · ${f.rule_id}`, rightX + 28, fy + 22);

      const resolvedTitle = t(locale, f.title_key, f.params).slice(0, 42);
      ctx.fillStyle = '#f3f4f6';
      ctx.font = '600 13.5px "IBM Plex Sans", "Segoe UI", sans-serif';
      ctx.fillText(resolvedTitle, rightX + 28, fy + 45);
    });
  }

  // Bottom Hardware Bottleneck Strip
  const botY = 548;
  drawRoundedRect(ctx, 32, botY, W - 64, 72, 10);
  ctx.fillStyle = '#15171c';
  ctx.fill();
  ctx.strokeStyle = '#292d38';
  ctx.stroke();

  const bn = report.bottleneck;
  const bnItems = bn
    ? [
        `${t(locale, `bn.${bn.bound_type}`)}`,
        `CPU ${bn.cpu_util_avg.toFixed(0)}%${bn.cpu_temp_peak_c != null ? ` (${bn.cpu_temp_peak_c.toFixed(0)}°C)` : ''}`,
        `GPU ${bn.gpu_util_avg.toFixed(0)}%${bn.gpu_temp_peak_c != null ? ` (${bn.gpu_temp_peak_c.toFixed(0)}°C)` : ''}`,
        bn.vram_peak_pct != null ? `VRAM ${bn.vram_peak_pct.toFixed(0)}%` : 'VRAM —',
        bn.min_free_ram_mb != null ? `Min RAM ${bn.min_free_ram_mb} MB` : 'Min RAM —',
      ]
    : [t(locale, 'home.vanguard_safe')];

  ctx.fillStyle = '#9ca3af';
  ctx.font = '600 11px "IBM Plex Sans", "Segoe UI", sans-serif';
  ctx.fillText(t(locale, 'bn.title').toUpperCase(), 52, botY + 24);
  ctx.fillStyle = '#f3f4f6';
  ctx.font = '600 15px "IBM Plex Mono", Consolas, monospace';
  ctx.fillText(bnItems.join('   ·   ').slice(0, 96), 52, botY + 52);

  // Footer
  ctx.fillStyle = '#6b7280';
  ctx.font = '500 12px "IBM Plex Mono", Consolas, monospace';
  ctx.fillText(
    'FrameMD v0.1.0 · Passive Zero-Injection Telemetry · Correlation != Causation · PII-Free Shareable Card',
    32,
    H - 22,
  );

  return canvas.toDataURL('image/png');
}
