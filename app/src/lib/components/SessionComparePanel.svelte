<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { MetricDelta, SessionComparison, SessionSummary } from '../types';
  import { t, type Locale } from '../i18n';
  import { readCanvasTheme } from '../theme';

  interface Props {
    locale: Locale;
    themeMode?: string;
    colorPalette?: string;
    sessions: SessionSummary[];
    beforeId: string;
    afterId: string;
    comparison: SessionComparison | null;
    loading: boolean;
    onChangeBefore: (id: string) => void;
    onChangeAfter: (id: string) => void;
    onSwap: () => void;
    onClose: () => void;
  }

  let {
    locale,
    themeMode = 'dark',
    colorPalette = 'pitwall_amber',
    sessions,
    beforeId,
    afterId,
    comparison,
    loading,
    onChangeBefore,
    onChangeAfter,
    onSwap,
    onClose,
  }: Props = $props();

  let wrapEl = $state<HTMLDivElement | null>(null);
  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let width = $state(800);
  let hoverIdx = $state<number | null>(null);
  let ro: ResizeObserver | null = null;

  function fmtVal(key: string, v: number | null): string {
    if (v == null || Number.isNaN(v)) return '—';
    if (key === 'stutter_count' || key === 'freeze_count' || key === 'min_free_ram_mb') {
      return Math.round(v).toString();
    }
    if (key === 'max_freeze_ms' || key === 'gpu_temp_peak_c' || key === 'vram_peak_pct') {
      return v.toFixed(0);
    }
    return v.toFixed(1);
  }

  function fmtDelta(m: MetricDelta): string {
    if (m.delta == null) return '—';
    const sign = m.delta > 0 ? '+' : '';
    const base =
      m.key === 'stutter_count' || m.key === 'freeze_count' || m.key === 'min_free_ram_mb'
        ? `${sign}${Math.round(m.delta)}`
        : `${sign}${m.delta.toFixed(1)}`;
    if (m.delta_pct != null && Math.abs(m.delta_pct) <= 999) {
      const ps = m.delta_pct > 0 ? '+' : '';
      return `${base} (${ps}${m.delta_pct.toFixed(1)}%)`;
    }
    return base;
  }

  function verdictTone(v: string): 'ok' | 'critical' | 'warn' | 'muted' {
    if (v === 'improved') return 'ok';
    if (v === 'regressed') return 'critical';
    if (v === 'mixed') return 'warn';
    return 'muted';
  }

  function drawOverlay() {
    if (!canvasEl || !comparison || comparison.overlay_points.length === 0) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const h = 210;
    canvasEl.width = Math.round(width * dpr);
    canvasEl.height = Math.round(h * dpr);
    canvasEl.style.width = `${width}px`;
    canvasEl.style.height = `${h}px`;

    const ctx = canvasEl.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, h);

    const padL = 48;
    const padR = 16;
    const padT = 16;
    const padB = 26;
    const pw = Math.max(80, width - padL - padR);
    const ph = h - padT - padB;

    const pts = comparison.overlay_points;
    let maxFps = 60;
    for (const p of pts) {
      if (p.before_fps != null) maxFps = Math.max(maxFps, p.before_fps);
      if (p.after_fps != null) maxFps = Math.max(maxFps, p.after_fps);
    }
    maxFps = Math.ceil((maxFps * 1.12) / 10) * 10;

    const theme = readCanvasTheme();
    // Grid lines
    ctx.strokeStyle = theme.grid;
    ctx.fillStyle = theme.axisText;
    ctx.font = '11px "IBM Plex Mono", monospace';
    for (let g = 0; g <= 3; g++) {
      const frac = g / 3;
      const y = padT + ph - frac * ph;
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();
      ctx.fillText(`${Math.round(maxFps * frac)}`, 8, y + 4);
    }

    const toX = (i: number) => padL + (i / Math.max(1, pts.length - 1)) * pw;
    const toY = (fps: number) => padT + ph - Math.min(1, fps / maxFps) * ph;

    // Before curve (dashed muted)
    ctx.save();
    ctx.setLineDash([6, 4]);
    ctx.strokeStyle = theme.axisText;
    ctx.lineWidth = 2;
    ctx.beginPath();
    let started = false;
    pts.forEach((p, i) => {
      if (p.before_fps == null) return;
      const x = toX(i);
      const y = toY(p.before_fps);
      if (!started) {
        ctx.moveTo(x, y);
        started = true;
      } else {
        ctx.lineTo(x, y);
      }
    });
    ctx.stroke();
    ctx.restore();

    // After curve (solid palette accent or critical)
    ctx.strokeStyle = comparison.verdict === 'regressed' ? theme.critical : theme.accent;
    ctx.lineWidth = 2.4;
    ctx.beginPath();
    started = false;
    pts.forEach((p, i) => {
      if (p.after_fps == null) return;
      const x = toX(i);
      const y = toY(p.after_fps);
      if (!started) {
        ctx.moveTo(x, y);
        started = true;
      } else {
        ctx.lineTo(x, y);
      }
    });
    ctx.stroke();

    // Hover crosshair
    if (hoverIdx != null && hoverIdx >= 0 && hoverIdx < pts.length) {
      const p = pts[hoverIdx];
      const hx = toX(hoverIdx);
      ctx.strokeStyle = theme.accent;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(hx, padT);
      ctx.lineTo(hx, padT + ph);
      ctx.stroke();

      const label = `${p.progress_pct.toFixed(0)}% · A: ${p.before_fps?.toFixed(0) ?? '—'} FPS → B: ${p.after_fps?.toFixed(0) ?? '—'} FPS`;
      const tw = ctx.measureText(label).width + 16;
      const bx = Math.min(padL + pw - tw, Math.max(padL, hx - tw / 2));
      ctx.fillStyle = theme.surface;
      ctx.fillRect(bx, padT + 4, tw, 22);
      ctx.strokeStyle = theme.accent;
      ctx.strokeRect(bx, padT + 4, tw, 22);
      ctx.fillStyle = theme.ink;
      ctx.fillText(label, bx + 8, padT + 19);
    }

    // X axis labels
    ctx.fillStyle = theme.axisText;
    ctx.fillText('0%', padL, h - 6);
    ctx.fillText('50%', padL + pw / 2 - 10, h - 6);
    ctx.fillText('100%', padL + pw - 28, h - 6);
  }

  function handleMove(e: MouseEvent) {
    if (!canvasEl || !comparison || comparison.overlay_points.length === 0) return;
    const rect = canvasEl.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const padL = 48;
    const pw = Math.max(80, width - padL - 16);
    const frac = Math.max(0, Math.min(1, (x - padL) / pw));
    hoverIdx = Math.round(frac * (comparison.overlay_points.length - 1));
  }

  $effect(() => {
    void comparison;
    void width;
    void hoverIdx;
    void themeMode;
    void colorPalette;
    drawOverlay();
  });

  onMount(() => {
    if (wrapEl) {
      width = Math.max(320, Math.round(wrapEl.clientWidth));
      ro = new ResizeObserver((entries) => {
        for (const e of entries) width = Math.max(320, Math.round(e.contentRect.width));
      });
      ro.observe(wrapEl);
    }
  });

  onDestroy(() => ro?.disconnect());
</script>

<section class="cmp-shell panel">
  <div class="cmp-header">
    <div class="cmp-title-row">
      <strong class="display-font cmp-title">{t(locale, 'compare.title')}</strong>
      <button type="button" class="btn-secondary" onclick={onClose}>
        {t(locale, 'action.close_compare')}
      </button>
    </div>

    <div class="cmp-selectors">
      <label class="sel-group">
        <span>{t(locale, 'compare.before')}</span>
        <select value={beforeId} onchange={(e) => onChangeBefore((e.currentTarget as HTMLSelectElement).value)}>
          {#each sessions as s (s.id)}
            <option value={s.id}>
              {s.game_title || s.exe_name} — {s.avg_fps?.toFixed(0) ?? '?'} FPS ({new Date(s.started_at).toLocaleString()})
            </option>
          {/each}
        </select>
      </label>

      <button type="button" class="btn-secondary swap-btn" onclick={onSwap}>
        ⇄ {t(locale, 'compare.swap')}
      </button>

      <label class="sel-group">
        <span>{t(locale, 'compare.after')}</span>
        <select value={afterId} onchange={(e) => onChangeAfter((e.currentTarget as HTMLSelectElement).value)}>
          {#each sessions as s (s.id)}
            <option value={s.id}>
              {s.game_title || s.exe_name} — {s.avg_fps?.toFixed(0) ?? '?'} FPS ({new Date(s.started_at).toLocaleString()})
            </option>
          {/each}
        </select>
      </label>
    </div>
  </div>

  {#if loading}
    <p class="muted-note">...</p>
  {:else if comparison}
    {#if !comparison.same_game}
      <div class="warn-strip">{t(locale, 'compare.diff_game_warn')}</div>
    {/if}

    <div class={`verdict-bar ${verdictTone(comparison.verdict)}`}>
      <div>
        <strong class="display-font verdict-head">
          {t(locale, `compare.verdict.${comparison.verdict}`)}
        </strong>
        <div class="mono verdict-sub">
          {comparison.before.game_title || comparison.before.exe_name} → {comparison.after.game_title || comparison.after.exe_name}
        </div>
      </div>
      <div class="score-delta mono">
        <span>{t(locale, 'compare.score_change')}:</span>
        <strong>
          {comparison.before_score} → {comparison.after_score}
          ({comparison.score_delta > 0 ? '+' : ''}{comparison.score_delta})
        </strong>
      </div>
    </div>

    <div class="delta-grid">
      {#each comparison.metrics.filter((m) => m.before != null || m.after != null) as m (m.key)}
        <div class="delta-card">
          <span class="d-label">{t(locale, `compare.metric.${m.key}`)}</span>
          <div class="d-pair mono">
            <span class="d-before">{fmtVal(m.key, m.before)}</span>
            <span class="d-arrow">→</span>
            <strong class="d-after">{fmtVal(m.key, m.after)}</strong>
          </div>
          <span
            class="d-change mono"
            class:pos={m.improved === true}
            class:neg={m.improved === false}
          >
            {fmtDelta(m)}
          </span>
        </div>
      {/each}
    </div>

    {#if comparison.overlay_points.length > 0}
      <div class="overlay-box" bind:this={wrapEl}>
        <div class="overlay-head">
          <span class="d-label">{t(locale, 'compare.chart_title')}</span>
          <div class="legend mono">
            <span class="leg-a">--- {t(locale, 'compare.legend_before')}</span>
            <span class="leg-b">━━ {t(locale, 'compare.legend_after')}</span>
          </div>
        </div>
        <canvas
          bind:this={canvasEl}
          onmousemove={handleMove}
          onmouseleave={() => (hoverIdx = null)}
        ></canvas>
      </div>
    {/if}

    <div class="findings-diff">
      <div class="diff-col ok">
        <h4>{t(locale, 'compare.findings.resolved')} ({comparison.resolved_findings.length})</h4>
        {#if comparison.resolved_findings.length === 0}
          <span class="muted-note">{t(locale, 'compare.findings.none')}</span>
        {:else}
          {#each comparison.resolved_findings as f}
            <div class="diff-item">✓ {t(locale, f.title_key, f.params)}</div>
          {/each}
        {/if}
      </div>

      <div class="diff-col critical">
        <h4>{t(locale, 'compare.findings.new')} ({comparison.new_findings.length})</h4>
        {#if comparison.new_findings.length === 0}
          <span class="muted-note">{t(locale, 'compare.findings.none')}</span>
        {:else}
          {#each comparison.new_findings as f}
            <div class="diff-item">! {t(locale, f.title_key, f.params)}</div>
          {/each}
        {/if}
      </div>

      <div class="diff-col neutral">
        <h4>{t(locale, 'compare.findings.persisting')} ({comparison.persisting_findings.length})</h4>
        {#if comparison.persisting_findings.length === 0}
          <span class="muted-note">{t(locale, 'compare.findings.none')}</span>
        {:else}
          {#each comparison.persisting_findings as f}
            <div class="diff-item">• {t(locale, f.title_key, f.params)}</div>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .cmp-shell {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  .cmp-header {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .cmp-title-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .cmp-title {
    font-size: 17px;
    text-transform: uppercase;
    color: var(--ink);
  }

  .cmp-selectors {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    gap: 10px;
    align-items: end;
  }

  .sel-group {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 11.5px;
    color: var(--ink-muted);
    min-width: 0;
  }

  .sel-group select {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 7px 10px;
    font-size: 12.5px;
    color: var(--ink);
    min-width: 0;
  }

  .btn-secondary {
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 7px 12px;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink);
  }

  .btn-secondary:hover {
    border-color: var(--accent);
  }

  .warn-strip {
    padding: 8px 12px;
    border-radius: 5px;
    border: 1px solid var(--accent);
    background: var(--accent-dim);
    font-size: 12.5px;
    color: var(--ink);
  }

  .verdict-bar {
    padding: 12px 14px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface-0);
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .verdict-bar.ok {
    border-color: var(--ok);
    background: var(--ok-dim);
  }

  .verdict-bar.critical {
    border-color: var(--critical);
    background: var(--critical-dim);
  }

  .verdict-bar.warn {
    border-color: var(--accent);
    background: var(--accent-dim);
  }

  .verdict-head {
    font-size: 18px;
    color: var(--ink);
  }

  .verdict-sub {
    font-size: 12px;
    color: var(--ink-muted);
    margin-top: 2px;
  }

  .score-delta {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    color: var(--ink);
  }

  .delta-grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 8px;
  }

  .delta-card {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 9px 11px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .d-label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--ink-muted);
  }

  .d-pair {
    display: flex;
    align-items: baseline;
    gap: 6px;
    font-size: 14px;
  }

  .d-before {
    color: var(--ink-muted);
  }

  .d-arrow {
    color: var(--ink-muted);
    font-size: 11px;
  }

  .d-after {
    color: var(--ink);
    font-size: 16px;
  }

  .d-change {
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .d-change.pos {
    color: var(--ok);
    font-weight: 600;
  }

  .d-change.neg {
    color: var(--critical);
    font-weight: 600;
  }

  .overlay-box {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 10px 12px;
    min-width: 0;
  }

  .overlay-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    margin-bottom: 6px;
    flex-wrap: wrap;
  }

  .legend {
    display: flex;
    gap: 14px;
    font-size: 11.5px;
  }

  .leg-a {
    color: #94a3b8;
  }

  .leg-b {
    color: var(--accent);
  }

  .findings-diff {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }

  .diff-col {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .diff-col.ok {
    border-top: 3px solid var(--ok);
  }

  .diff-col.critical {
    border-top: 3px solid var(--critical);
  }

  .diff-col.neutral {
    border-top: 3px solid var(--border);
  }

  .diff-col h4 {
    margin: 0;
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--ink-muted);
  }

  .diff-item {
    font-size: 12.5px;
    color: var(--ink);
    line-height: 1.35;
  }

  .muted-note {
    font-size: 12px;
    color: var(--ink-muted);
    margin: 0;
  }

  @media (max-width: 1040px) {
    .cmp-selectors {
      grid-template-columns: minmax(0, 1fr);
    }

    .delta-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .findings-diff {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
