<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { LiveTelemetrySnapshot, SystemHealthReport } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';
  import { readCanvasTheme } from '../theme';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    themeMode?: string;
    colorPalette?: string;
    snapshot: LiveTelemetrySnapshot | null;
    history: LiveTelemetrySnapshot[];
    health: SystemHealthReport | null;
    recording: boolean;
    selectedDurationSec: number | null;
    onChangeDuration: (sec: number | null) => void;
    onStartCapture: () => void;
    onStopCapture: () => void;
    onGoGames: () => void;
    onGoReport: () => void;
  }

  let {
    locale,
    uiMode,
    themeMode = 'dark',
    colorPalette = 'pitwall_amber',
    snapshot,
    history,
    health,
    recording,
    selectedDurationSec,
    onChangeDuration,
    onStartCapture,
    onStopCapture,
    onGoGames,
    onGoReport,
  }: Props = $props();

  let canvasEl: HTMLCanvasElement | undefined = $state();
  let wrapEl: HTMLDivElement | undefined = $state();
  let width = $state(700);
  const height = 165;

  function formatUptime(secs: number): string {
    const d = Math.floor(secs / 86400);
    const h = Math.floor((secs % 86400) / 3600);
    const m = Math.floor((secs % 3600) / 60);
    const s = secs % 60;
    const pad = (n: number) => String(n).padStart(2, '0');
    if (d > 0) return `${d}d ${pad(h)}:${pad(m)}:${pad(s)}`;
    return `${pad(h)}:${pad(m)}:${pad(s)}`;
  }

  function tempBadge(c: number | null | undefined): { cls: string; lbl: string } {
    if (c == null) return { cls: '', lbl: '—' };
    if (c >= 86) return { cls: 'critical', lbl: `${c.toFixed(0)}°C · ${t(locale, 'home.temp_hot')}` };
    if (c >= 72) return { cls: 'warn', lbl: `${c.toFixed(0)}°C · ${t(locale, 'home.temp_warm')}` };
    return { cls: 'ok', lbl: `${c.toFixed(0)}°C · ${t(locale, 'home.temp_cool')}` };
  }

  function drawStream() {
    if (!canvasEl) return;
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(width, 300);
    const h = height;
    if (canvasEl.width !== Math.round(w * dpr) || canvasEl.height !== Math.round(h * dpr)) {
      canvasEl.width = Math.round(w * dpr);
      canvasEl.height = Math.round(h * dpr);
    }
    const ctx = canvasEl.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, w, h);

    const padL = 42;
    const padR = 14;
    const padT = 12;
    const padB = 22;
    const plotW = Math.max(w - padL - padR, 40);
    const plotH = Math.max(h - padT - padB, 30);

    const theme = readCanvasTheme();
    ctx.fillStyle = theme.bg;
    ctx.fillRect(padL, padT, plotW, plotH);

    // Grid
    ctx.font = '10.5px "IBM Plex Mono", monospace';
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'right';
    for (const pct of [0, 50, 100]) {
      const py = padT + plotH - (pct / 100) * plotH;
      ctx.strokeStyle = theme.grid;
      ctx.beginPath();
      ctx.moveTo(padL, py);
      ctx.lineTo(padL + plotW, py);
      ctx.stroke();
      ctx.fillStyle = theme.axisText;
      ctx.fillText(`${pct}%`, padL - 6, py);
    }

    if (history.length >= 2) {
      const maxSlots = 40;
      const startSlot = Math.max(0, maxSlots - history.length);
      const toX = (i: number) => padL + ((startSlot + i) / (maxSlots - 1)) * plotW;
      const toY = (pct: number) => padT + plotH - (Math.max(0, Math.min(100, pct)) / 100) * plotH;

      // GPU curve (secondary)
      ctx.strokeStyle = theme.secondary;
      ctx.lineWidth = 2;
      ctx.beginPath();
      history.forEach((pt, idx) => {
        const px = toX(idx);
        const py = toY(pt.gpu_usage_pct);
        if (idx === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      });
      ctx.stroke();

      // CPU curve (active palette accent)
      ctx.strokeStyle = theme.accent;
      ctx.lineWidth = 2;
      ctx.beginPath();
      history.forEach((pt, idx) => {
        const px = toX(idx);
        const py = toY(pt.cpu_usage_pct);
        if (idx === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      });
      ctx.stroke();
    }

    ctx.strokeStyle = theme.grid;
    ctx.strokeRect(padL, padT, plotW, plotH);
    ctx.restore();
  }

  $effect(() => {
    void width;
    void history;
    void themeMode;
    void colorPalette;
    drawStream();
  });

  let ro: ResizeObserver | null = null;
  onMount(() => {
    if (wrapEl) {
      width = wrapEl.clientWidth || 700;
      ro = new ResizeObserver((entries) => {
        for (const e of entries) width = Math.max(300, Math.round(e.contentRect.width));
      });
      ro.observe(wrapEl);
    }
  });
  onDestroy(() => ro?.disconnect());
</script>

<section class="home-shell">
  {#if snapshot}
    <div class="live-banner panel">
      <div class="banner-left">
        <span class="badge ok">{t(locale, 'home.vanguard_safe')}</span>
        {#if snapshot.anticheat_detected.length > 0}
          <span class="mono muted-chip">
            {snapshot.anticheat_detected.join(' · ')}
          </span>
        {/if}
      </div>
      <div class="banner-right mono">
        <span class="muted-chip" title={t(locale, 'home.self_overhead')}>
          FrameMD: <strong>{snapshot.self_cpu_pct.toFixed(1)}% CPU</strong> · {snapshot.self_ram_mb.toFixed(0)} MB
        </span>
        <span>
          {t(locale, 'home.uptime')}: <strong>{formatUptime(snapshot.uptime_secs)}</strong>
        </span>
        <span class={`badge ${snapshot.power_source === 'battery' ? 'critical' : 'ok'}`}>
          {snapshot.power_source === 'battery'
            ? t(locale, 'home.power_bat', { pct: snapshot.battery_pct ?? '?' })
            : t(locale, 'home.power_ac')}
        </span>
      </div>
    </div>

    <div class="telemetry-grid">
      <!-- CPU Card -->
      <article class="metric-card panel">
        <div class="card-head">
          <span class="card-title">{t(locale, 'home.cpu')}</span>
          {#if snapshot.cpu_temp_c != null}
            {@const tb = tempBadge(snapshot.cpu_temp_c)}
            <span class={`badge mono ${tb.cls}`}>{tb.lbl}</span>
          {/if}
        </div>
        <div class="big-row">
          <strong class="mono big-num amber">{snapshot.cpu_usage_pct.toFixed(0)}%</strong>
          <span class="mono sub-val">{snapshot.cpu_clock_mhz} MHz</span>
        </div>
        <div class="bar-track"><div class="bar-fill amber" style="width: {Math.min(100, snapshot.cpu_usage_pct)}%"></div></div>
        <div class="card-foot">
          <span class="ellipsis">{snapshot.cpu_name}</span>
          <span class="mono">{snapshot.cpu_cores}C/{snapshot.cpu_threads}T</span>
        </div>
      </article>

      <!-- GPU Card -->
      <article class="metric-card panel">
        <div class="card-head">
          <span class="card-title">{t(locale, 'home.gpu')}</span>
          {#if snapshot.gpu_temp_c != null}
            {@const tb = tempBadge(snapshot.gpu_temp_c)}
            <span class={`badge mono ${tb.cls}`}>{tb.lbl}</span>
          {/if}
        </div>
        <div class="big-row">
          <strong class="mono big-num blue">{snapshot.gpu_usage_pct.toFixed(0)}%</strong>
          <span class="mono sub-val">
            VRAM {(snapshot.gpu_vram_used_mb / 1024).toFixed(1)} / {(snapshot.gpu_vram_total_mb / 1024).toFixed(1)} GB
          </span>
        </div>
        <div class="bar-track"><div class="bar-fill blue" style="width: {Math.min(100, snapshot.gpu_usage_pct)}%"></div></div>
        <div class="card-foot">
          <span class="ellipsis">{snapshot.gpu_name}</span>
          <span class="mono">
            {#if snapshot.gpu_power_w != null}{snapshot.gpu_power_w.toFixed(0)}W{/if}
            {#if uiMode === 'detailed' && snapshot.gpu_clock_mhz > 0} · {snapshot.gpu_clock_mhz} MHz{/if}
          </span>
        </div>
      </article>

      <!-- Fan & Cooling Card -->
      <article class="metric-card panel">
        <div class="card-head">
          <span class="card-title">{t(locale, 'home.fan')}</span>
          <span class="badge ok">{t(locale, 'home.passive_badge')}</span>
        </div>
        <div class="big-row">
          {#if snapshot.fan_speed_pct != null}
            <strong class="mono big-num">{snapshot.fan_speed_pct}%</strong>
            <span class="sub-val">{t(locale, 'home.fan_nvml_hint')}</span>
          {:else}
            <strong class="big-ec">{t(locale, 'home.fan_ec')}</strong>
          {/if}
        </div>
        <div class="card-foot">
          <span>
            {snapshot.fan_speed_pct != null
              ? t(locale, 'home.fan_nvml_hint')
              : t(locale, 'home.fan_ec_hint')}
          </span>
        </div>
      </article>

      <!-- RAM & Storage Card -->
      <article class="metric-card panel">
        <div class="card-head">
          <span class="card-title">{t(locale, 'home.ram_disk')}</span>
          <span class={`badge mono ${snapshot.ram_usage_pct > 88 ? 'warn' : 'ok'}`}>
            {snapshot.ram_usage_pct.toFixed(0)}% RAM
          </span>
        </div>
        <div class="big-row">
          <strong class="mono big-num">
            {(snapshot.ram_used_mb / 1024).toFixed(1)}
            <span class="dim">/ {(snapshot.ram_total_mb / 1024).toFixed(1)} GB</span>
          </strong>
        </div>
        <div class="bar-track"><div class="bar-fill ok" style="width: {Math.min(100, snapshot.ram_usage_pct)}%"></div></div>
        <div class="card-foot mono">
          <span>C: {snapshot.disk_c_free_gb.toFixed(0)} / {snapshot.disk_c_total_gb.toFixed(0)} GB free</span>
          {#if uiMode === 'detailed'}
            <span>R {snapshot.disk_read_mb_s.toFixed(1)} · W {snapshot.disk_write_mb_s.toFixed(1)} MB/s</span>
          {/if}
        </div>
      </article>

      <!-- 5th Card: Dual-Target Passive Network & Ping Card -->
      <article class="metric-card panel">
        <div class="card-head">
          <span class="card-title">{t(locale, 'home.net_title')}</span>
          {#if snapshot.net_probe_host}
            {@const badNet =
              (snapshot.net_gateway_ms != null && snapshot.net_gateway_ms >= 20) ||
              (snapshot.net_loss_pct != null && snapshot.net_loss_pct >= 2)}
            <span class={`badge mono ${badNet ? 'critical' : 'ok'}`}>
              {snapshot.net_probe_host}
            </span>
          {:else}
            <span class="badge">{t(locale, 'home.net_disabled')}</span>
          {/if}
        </div>
        {#if snapshot.net_probe_host}
          <div class="big-row">
            <strong class="mono big-num ping-col">
              {snapshot.net_external_ms != null ? `${snapshot.net_external_ms.toFixed(0)} ms` : '—'}
            </strong>
            <span class="mono sub-val">
              {t(locale, 'home.net_gateway')}:
              <strong>{snapshot.net_gateway_ms != null ? `${snapshot.net_gateway_ms.toFixed(1)} ms` : '—'}</strong>
            </span>
          </div>
          <div class="card-foot mono">
            <span>
              {t(locale, 'home.net_jitter')}:
              {snapshot.net_jitter_ms != null ? `${snapshot.net_jitter_ms.toFixed(1)} ms` : '—'}
            </span>
            <span class={(snapshot.net_loss_pct ?? 0) >= 2 ? 'crit-val' : ''}>
              {t(locale, 'home.net_loss')}:
              {snapshot.net_loss_pct != null ? `${snapshot.net_loss_pct.toFixed(1)}%` : '0.0%'}
            </span>
          </div>
        {:else}
          <div class="big-row">
            <span class="sub-val">{t(locale, 'home.net_disabled')}</span>
          </div>
        {/if}
      </article>
    </div>

    <div class="lower-grid">
      <div class="panel stream-card">
        <div class="stream-head">
          <h2 class="display-font">{t(locale, 'home.live_stream')}</h2>
          <div class="stream-legend mono">
            <span><i class="dot" style="background:var(--accent)"></i>CPU {snapshot.cpu_usage_pct.toFixed(0)}%</span>
            <span><i class="dot" style="background:var(--chart-secondary)"></i>GPU {snapshot.gpu_usage_pct.toFixed(0)}%</span>
            {#if uiMode === 'detailed'}
              <span class="muted">DPC {snapshot.dpc_pct.toFixed(2)}%</span>
            {/if}
          </div>
        </div>
        <div class="stream-wrap" bind:this={wrapEl}>
          <canvas bind:this={canvasEl} style="width: 100%; height: {height}px;"></canvas>
        </div>
      </div>

      <div class="panel ready-card">
        <h2 class="display-font">{t(locale, 'home.quick_checks')}</h2>
        {#if health}
          <div class="status-pills">
            <span class={`badge ${health.hags_enabled ? 'ok' : 'warn'}`}>
              {health.hags_enabled ? t(locale, 'home.hags_on') : t(locale, 'home.hags_off')}
            </span>
            <span class={`badge ${health.game_mode_enabled ? 'ok' : 'warn'}`}>
              {health.game_mode_enabled
                ? t(locale, 'home.gamemode_on')
                : t(locale, 'home.gamemode_off')}
            </span>
            {#if health.display_refresh_hz > 0}
              <span
                class={`badge ${
                  health.display_max_refresh_hz >= 100 &&
                  health.display_refresh_hz + 5 < health.display_max_refresh_hz
                    ? 'warn'
                    : 'ok'
                }`}
              >
                {t(locale, 'home.display_hz', { hz: health.display_refresh_hz })}
              </span>
            {/if}
            <span class={`badge ${snapshot.watcher_running ? 'ok' : ''}`}>
              {snapshot.watcher_running
                ? t(locale, 'home.watcher_on')
                : t(locale, 'home.watcher_off')}
            </span>
          </div>
        {/if}

        {#if snapshot.top_cpu_process}
          <div class="top-proc mono">
            <span>Top CPU:</span>
            <strong>{snapshot.top_cpu_process[0]} ({snapshot.top_cpu_process[1].toFixed(1)}%)</strong>
          </div>
        {/if}

        <div class="quick-actions">
          <select
            class="dur-select"
            aria-label="Capture Duration"
            value={selectedDurationSec == null ? 'manual' : String(selectedDurationSec)}
            onchange={(e) => {
              const v = (e.currentTarget as HTMLSelectElement).value;
              onChangeDuration(v === 'manual' ? null : Number(v));
            }}
          >
            <option value="manual">{t(locale, 'capture.dur_manual')}</option>
            <option value="30">{t(locale, 'capture.dur_30s')}</option>
            <option value="60">{t(locale, 'capture.dur_1m')}</option>
            <option value="180">{t(locale, 'capture.dur_3m')}</option>
            <option value="300">{t(locale, 'capture.dur_5m')}</option>
          </select>
          {#if recording}
            <button type="button" class="btn-danger" onclick={onStopCapture}>
              {t(locale, 'action.stop_capture')}
            </button>
          {:else}
            <button type="button" class="btn-primary" onclick={onStartCapture}>
              {t(locale, 'action.record_quick_simple')}
            </button>
          {/if}
          <button type="button" class="btn-secondary" onclick={onGoGames}>
            {t(locale, 'home.go_games')}
          </button>
          <button type="button" class="btn-secondary" onclick={onGoReport}>
            {t(locale, 'home.go_last_report')}
          </button>
        </div>
      </div>
    </div>
  {:else}
    <div class="panel loading-box">Loading live hardware telemetry...</div>
  {/if}
</section>

<style>
  .home-shell {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  .live-banner {
    padding: 10px 14px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .banner-left,
  .banner-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 12.5px;
  }

  .muted-chip {
    font-size: 11.5px;
    color: var(--ink-muted);
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 2px 8px;
  }

  .telemetry-grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 10px;
  }

  .metric-card {
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .card-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }

  .card-title {
    font-size: 11.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--ink-muted);
  }

  .big-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .big-num {
    font-size: 24px;
    font-weight: 700;
    line-height: 1.1;
  }

  .big-num.amber {
    color: var(--accent);
  }

  .big-num.blue {
    color: var(--chart-secondary);
  }

  .big-num.ping-col {
    color: var(--chart-ping);
  }

  .crit-val {
    color: var(--critical);
    font-weight: 700;
  }

  .big-ec {
    font-size: 16px;
    color: var(--ok);
  }

  .dim {
    font-size: 14px;
    color: var(--ink-muted);
    font-weight: 500;
  }

  .sub-val {
    font-size: 12px;
    color: var(--ink-muted);
  }

  .bar-track {
    width: 100%;
    height: 6px;
    background: var(--surface-0);
    border-radius: 3px;
    overflow: hidden;
  }

  .bar-fill {
    height: 100%;
    border-radius: 3px;
  }

  .bar-fill.amber {
    background: var(--accent);
  }

  .bar-fill.blue {
    background: var(--chart-secondary);
  }

  .bar-fill.ok {
    background: var(--ok);
  }

  .card-foot {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--ink-muted);
    margin-top: auto;
  }

  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .lower-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr);
    gap: 12px;
  }

  .stream-card,
  .ready-card {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .stream-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .stream-card h2,
  .ready-card h2 {
    margin: 0;
    font-size: 16px;
    text-transform: uppercase;
  }

  .stream-legend {
    display: flex;
    gap: 12px;
    font-size: 12px;
  }

  .stream-legend span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    display: inline-block;
  }

  .muted {
    color: var(--ink-muted);
  }

  .stream-wrap {
    width: 100%;
    min-width: 0;
  }

  canvas {
    display: block;
    border-radius: 4px;
  }

  .status-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .top-proc {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
    padding: 8px 10px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
  }

  .top-proc span {
    color: var(--ink-muted);
  }

  .quick-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: auto;
  }

  .btn-primary,
  .btn-secondary {
    border-radius: 5px;
    padding: 7px 13px;
    font-size: 12.5px;
    font-weight: 600;
  }

  .btn-primary {
    background: var(--accent);
    border: 1px solid var(--accent);
    color: var(--accent-ink);
  }

  .btn-danger {
    background: var(--critical);
    border: 1px solid var(--critical);
    color: #fff;
    border-radius: 5px;
    padding: 7px 13px;
    font-size: 12.5px;
    font-weight: 700;
  }

  .dur-select {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 6px 10px;
    font-size: 12.5px;
    color: var(--ink);
  }

  .btn-secondary {
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--ink);
  }

  .btn-secondary:hover {
    border-color: var(--accent);
  }

  .loading-box {
    padding: 24px;
    color: var(--ink-muted);
  }

  @media (max-width: 1240px) {
    .telemetry-grid {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }

  @media (max-width: 1080px) {
    .telemetry-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .lower-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 600px) {
    .telemetry-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
