<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { FrameBucket, SpikeEvent, UserBookmark } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';
  import { readCanvasTheme } from '../theme';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    themeMode?: string;
    colorPalette?: string;
    buckets: FrameBucket[];
    spikes: SpikeEvent[];
    bookmarks?: UserBookmark[];
    highlightedSpikeIds: number[];
    focusRangeSec: [number, number] | null;
    onSelectSpike?: (spike: SpikeEvent) => void;
    onSelectBookmark?: (bm: UserBookmark) => void;
    onRequestDetailedMode?: () => void;
  }

  let {
    locale,
    uiMode,
    themeMode = 'dark',
    colorPalette = 'pitwall_amber',
    buckets,
    spikes,
    bookmarks = [],
    highlightedSpikeIds,
    focusRangeSec,
    onSelectSpike,
    onSelectBookmark,
    onRequestDetailedMode,
  }: Props = $props();

  let canvasEl: HTMLCanvasElement | undefined = $state();
  let wrapEl: HTMLDivElement | undefined = $state();
  let width = $state(680);
  const height = 270;

  let showPeakBand = $state(true);
  let showGpuBusy = $state(true);
  let showPingOverlay = $state(true);

  let hasPingData = $derived(
    buckets.some((b) => b.net_external_ms != null || b.net_gateway_ms != null),
  );

  let fullMin = $derived(buckets.length > 0 ? buckets[0].t_offset_ms / 1000 : 0);
  let fullMax = $derived(
    buckets.length > 1 ? buckets[buckets.length - 1].t_offset_ms / 1000 : fullMin + 1
  );

  let viewStart = $state(0);
  let viewEnd = $state(10);
  let hoverIdx = $state<number | null>(null);
  let hoverPos = $state<{ x: number; y: number } | null>(null);
  let isPanning = $state(false);
  let panStartX = 0;
  let panStartViewStart = 0;
  let panStartViewEnd = 0;
  let activeSpikeCursor = $state(0);

  let zoomRatio = $derived.by(() => {
    const total = Math.max(fullMax - fullMin, 0.1);
    const vis = Math.max(viewEnd - viewStart, 0.1);
    return total / vis;
  });

  $effect(() => {
    // Reset viewport when dataset changes
    viewStart = fullMin;
    viewEnd = fullMax;
    hoverIdx = null;
    hoverPos = null;
    activeSpikeCursor = 0;
  });

  $effect(() => {
    if (focusRangeSec) {
      const [s, e] = focusRangeSec;
      const total = Math.max(fullMax - fullMin, 1);
      const span = Math.max(Math.min(e - s, total), Math.min(total, 4));
      let ns = Math.max(fullMin, s);
      let ne = ns + span;
      if (ne > fullMax) {
        ne = fullMax;
        ns = Math.max(fullMin, ne - span);
      }
      viewStart = ns;
      viewEnd = ne;
    }
  });

  function minVisibleSpan(): number {
    const total = Math.max(fullMax - fullMin, 1);
    const avgStep = buckets.length > 1 ? total / (buckets.length - 1) : 1;
    return Math.min(total, Math.max(avgStep * 4, 2.0));
  }

  function applyZoom(factor: number, anchorRatio = 0.5) {
    const total = Math.max(fullMax - fullMin, 0.1);
    const curSpan = Math.max(viewEnd - viewStart, 0.1);
    const minSpan = minVisibleSpan();
    const nextSpan = Math.max(minSpan, Math.min(total, curSpan * factor));
    const anchorTime = viewStart + curSpan * anchorRatio;
    let ns = anchorTime - nextSpan * anchorRatio;
    let ne = ns + nextSpan;
    if (ns < fullMin) {
      ns = fullMin;
      ne = Math.min(fullMax, ns + nextSpan);
    }
    if (ne > fullMax) {
      ne = fullMax;
      ns = Math.max(fullMin, ne - nextSpan);
    }
    viewStart = ns;
    viewEnd = ne;
  }

  export function resetZoom() {
    viewStart = fullMin;
    viewEnd = fullMax;
  }

  function jumpToNextSpike() {
    if (spikes.length === 0) return;
    const sp = spikes[activeSpikeCursor % spikes.length];
    activeSpikeCursor = (activeSpikeCursor + 1) % spikes.length;
    const center = sp.t_offset_ms / 1000;
    const total = Math.max(fullMax - fullMin, 2);
    const half = Math.min(total * 0.2, 10);
    let ns = Math.max(fullMin, center - half);
    let ne = Math.min(fullMax, center + half);
    if (ne - ns < minVisibleSpan()) {
      ne = Math.min(fullMax, ns + minVisibleSpan());
    }
    viewStart = ns;
    viewEnd = ne;
    onSelectSpike?.(sp);
  }

  function handleWheel(e: WheelEvent) {
    e.preventDefault();
    if (!canvasEl) return;
    const rect = canvasEl.getBoundingClientRect();
    const padL = 56;
    const padR = 16;
    const plotW = Math.max(rect.width - padL - padR, 1);
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left - padL) / plotW));
    const factor = e.deltaY < 0 ? 0.78 : 1.28;
    applyZoom(factor, ratio);
  }

  function handlePointerDown(e: PointerEvent) {
    if (e.button !== 0 || !canvasEl) return;
    isPanning = true;
    panStartX = e.clientX;
    panStartViewStart = viewStart;
    panStartViewEnd = viewEnd;
    canvasEl.setPointerCapture(e.pointerId);
  }

  function handlePointerMove(e: PointerEvent) {
    if (!canvasEl || buckets.length === 0) return;
    const rect = canvasEl.getBoundingClientRect();
    const padL = 56;
    const padR = 16;
    const plotW = Math.max(rect.width - padL - padR, 1);

    if (isPanning) {
      const dx = e.clientX - panStartX;
      const span = panStartViewEnd - panStartViewStart;
      const dt = -(dx / plotW) * span;
      let ns = panStartViewStart + dt;
      let ne = panStartViewEnd + dt;
      if (ns < fullMin) {
        ns = fullMin;
        ne = fullMin + span;
      }
      if (ne > fullMax) {
        ne = fullMax;
        ns = Math.max(fullMin, fullMax - span);
      }
      viewStart = ns;
      viewEnd = ne;
    }

    // Nearest sample lookup via binary search
    const relX = e.clientX - rect.left - padL;
    if (relX < 0 || relX > plotW) {
      hoverIdx = null;
      hoverPos = null;
      return;
    }
    const targetSec = viewStart + (relX / plotW) * Math.max(viewEnd - viewStart, 0.01);
    let lo = 0;
    let hi = buckets.length - 1;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (buckets[mid].t_offset_ms / 1000 < targetSec) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    if (lo > 0) {
      const d1 = Math.abs(buckets[lo].t_offset_ms / 1000 - targetSec);
      const d0 = Math.abs(buckets[lo - 1].t_offset_ms / 1000 - targetSec);
      if (d0 < d1) lo = lo - 1;
    }
    hoverIdx = lo;
    hoverPos = { x: e.clientX - rect.left, y: e.clientY - rect.top };
  }

  function handlePointerUp(e: PointerEvent) {
    if (isPanning && canvasEl) {
      isPanning = false;
      try {
        canvasEl.releasePointerCapture(e.pointerId);
      } catch {
        // ignore if not captured
      }
    }
  }

  function handleMinimapClick(e: MouseEvent) {
    const el = e.currentTarget as HTMLDivElement;
    const rect = el.getBoundingClientRect();
    const frac = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(rect.width, 1)));
    const total = Math.max(fullMax - fullMin, 0.1);
    const span = Math.max(viewEnd - viewStart, minVisibleSpan());
    const center = fullMin + frac * total;
    let ns = Math.max(fullMin, center - span * 0.5);
    let ne = ns + span;
    if (ne > fullMax) {
      ne = fullMax;
      ns = Math.max(fullMin, ne - span);
    }
    viewStart = ns;
    viewEnd = ne;
  }

  function bucketFps(b: FrameBucket): number {
    return Math.min(360, 1000 / Math.max(b.ft_max_ms, 2.7));
  }

  function drawCanvas() {
    if (!canvasEl) return;
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(width, 320);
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

    const theme = readCanvasTheme();
    const padL = 56;
    const padR = uiMode === 'detailed' && showPingOverlay && hasPingData ? 46 : 16;
    const padT = 16;
    const padB = 28;
    const plotW = Math.max(w - padL - padR, 40);
    const plotH = Math.max(h - padT - padB, 40);

    // Background plot area
    ctx.fillStyle = theme.bg;
    ctx.fillRect(padL, padT, plotW, plotH);

    if (buckets.length === 0) {
      ctx.restore();
      return;
    }

    const span = Math.max(viewEnd - viewStart, 0.05);

    // Slice visible buckets (plus 1 neighbor on each side for edge continuity)
    let startIdx = 0;
    while (startIdx + 1 < buckets.length && buckets[startIdx + 1].t_offset_ms / 1000 < viewStart) {
      startIdx++;
    }
    let endIdx = startIdx;
    while (endIdx < buckets.length - 1 && buckets[endIdx].t_offset_ms / 1000 <= viewEnd) {
      endIdx++;
    }

    // Y range
    let yMax = uiMode === 'simple' ? 80 : 28;
    for (let i = startIdx; i <= endIdx; i++) {
      const b = buckets[i];
      if (uiMode === 'simple') {
        const fps = bucketFps(b);
        if (fps > yMax) yMax = fps;
      } else {
        const v = showPeakBand ? Math.max(b.ft_median_ms, b.ft_max_ms) : b.ft_median_ms;
        if (v > yMax) yMax = v;
      }
    }
    yMax = uiMode === 'simple' ? Math.ceil((yMax * 1.15) / 10) * 10 : Math.ceil((yMax * 1.15) / 5) * 5;

    const toX = (sec: number) => padL + ((sec - viewStart) / span) * plotW;
    const toY = (val: number) => padT + plotH - (Math.max(0, Math.min(val, yMax)) / yMax) * plotH;

    // Horizontal grid & Y labels
    ctx.font = '11px "IBM Plex Mono", monospace';
    ctx.textBaseline = 'middle';
    const yTicks = 4;
    for (let tIdx = 0; tIdx <= yTicks; tIdx++) {
      const v = (yMax / yTicks) * tIdx;
      const py = toY(v);
      ctx.strokeStyle = theme.grid;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(padL, py);
      ctx.lineTo(padL + plotW, py);
      ctx.stroke();

      ctx.fillStyle = theme.axisText;
      ctx.textAlign = 'right';
      ctx.fillText(uiMode === 'simple' ? `${Math.round(v)} FPS` : `${Math.round(v)} ms`, padL - 7, py);
    }

    // Vertical grid & X labels
    const xTicks = 6;
    ctx.textBaseline = 'top';
    ctx.textAlign = 'center';
    for (let xIdx = 0; xIdx <= xTicks; xIdx++) {
      const sec = viewStart + (span / xTicks) * xIdx;
      const px = toX(sec);
      ctx.strokeStyle = theme.grid;
      ctx.beginPath();
      ctx.moveTo(px, padT);
      ctx.lineTo(px, padT + plotH);
      ctx.stroke();

      ctx.fillStyle = theme.axisText;
      ctx.fillText(`${sec.toFixed(span < 15 ? 1 : 0)}s`, px, padT + plotH + 7);
    }

    ctx.save();
    ctx.beginPath();
    ctx.rect(padL, padT, plotW, plotH);
    ctx.clip();

    // Reference guides
    const drawGuide = (val: number, label: string, color: string) => {
      if (val > yMax) return;
      const py = toY(val);
      ctx.strokeStyle = color;
      ctx.lineWidth = 1;
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(padL, py);
      ctx.lineTo(padL + plotW, py);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = color;
      ctx.textAlign = 'right';
      ctx.textBaseline = 'bottom';
      ctx.font = '10px "IBM Plex Mono", monospace';
      ctx.fillText(label, padL + plotW - 6, py - 3);
    };

    if (uiMode === 'simple') {
      drawGuide(
        60,
        locale === 'tr' ? '60 FPS · Akıcı Sınır' : '60 FPS · Smooth Target',
        'rgba(104, 185, 132, 0.72)'
      );
    } else {
      drawGuide(16.67, '16.7ms · 60 FPS', 'rgba(159, 164, 179, 0.55)');
      drawGuide(8.33, '8.3ms · 120 FPS', 'rgba(104, 185, 132, 0.45)');
    }

    // Spike vertical markers
    const hiSet = new Set(highlightedSpikeIds);
    const hasSel = hiSet.size > 0;
    for (const sp of spikes) {
      const px = toX(sp.t_offset_ms / 1000);
      if (px < padL - 2 || px > padL + plotW + 2) continue;
      const isHi = hiSet.has(sp.id);
      ctx.strokeStyle =
        hasSel && !isHi
          ? 'rgba(239, 90, 71, 0.2)'
          : isHi || sp.severity === 'freeze'
            ? '#ef5a47'
            : 'rgba(240, 166, 58, 0.75)';
      ctx.lineWidth = isHi ? 2.4 : 1.3;
      ctx.beginPath();
      ctx.moveTo(px, padT);
      ctx.lineTo(px, padT + plotH);
      ctx.stroke();
    }

    // User Alt+F11 Bookmark Vertical Guides
    for (const bm of bookmarks) {
      const px = toX(bm.t_offset_ms / 1000);
      if (px < padL - 2 || px > padL + plotW + 2) continue;
      ctx.save();
      ctx.setLineDash([4, 3]);
      ctx.strokeStyle =
        bm.verdict === 'wifi_router' || bm.verdict === 'isp_internet'
          ? theme.ping
          : bm.verdict === 'fps_hardware' || bm.verdict === 'both'
            ? theme.critical
            : theme.bookmark;
      ctx.lineWidth = 1.6;
      ctx.beginPath();
      ctx.moveTo(px, padT);
      ctx.lineTo(px, padT + plotH);
      ctx.stroke();
      ctx.restore();
    }

    // Spatial decimation if > plotW * 2 samples
    const visibleCount = endIdx - startIdx + 1;
    const step = Math.max(1, Math.floor(visibleCount / Math.max(plotW * 1.5, 200)));

    // Secondary series in Detailed Mode
    if (uiMode === 'detailed' && showGpuBusy) {
      ctx.strokeStyle = theme.secondary;
      ctx.lineWidth = 1.35;
      ctx.beginPath();
      let started = false;
      for (let i = startIdx; i <= endIdx; i += step) {
        const b = buckets[i];
        if (b.gpu_busy_ms == null) continue;
        const px = toX(b.t_offset_ms / 1000);
        const py = toY(b.gpu_busy_ms);
        if (!started) {
          ctx.moveTo(px, py);
          started = true;
        } else {
          ctx.lineTo(px, py);
        }
      }
      ctx.stroke();
    }

    // Optional Dual-Target Ping Overlay in Detailed Mode (independent right-side scale)
    let pingMax = 80;
    if (uiMode === 'detailed' && showPingOverlay && hasPingData) {
      for (let i = startIdx; i <= endIdx; i++) {
        const ext = buckets[i].net_external_ms ?? 0;
        const gw = buckets[i].net_gateway_ms ?? 0;
        if (ext > pingMax) pingMax = ext;
        if (gw > pingMax) pingMax = gw;
      }
      pingMax = Math.ceil((pingMax * 1.15) / 20) * 20;
      const toPingY = (ms: number) =>
        padT + plotH - (Math.max(0, Math.min(ms, pingMax)) / pingMax) * plotH;

      // External Ping (cyan)
      ctx.strokeStyle = theme.ping;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      let startedPing = false;
      for (let i = startIdx; i <= endIdx; i += step) {
        const ext = buckets[i].net_external_ms;
        if (ext == null) continue;
        const px = toX(buckets[i].t_offset_ms / 1000);
        const py = toPingY(ext);
        if (!startedPing) {
          ctx.moveTo(px, py);
          startedPing = true;
        } else {
          ctx.lineTo(px, py);
        }
      }
      ctx.stroke();

      // Local Gateway Ping (dashed violet)
      ctx.save();
      ctx.setLineDash([2, 3]);
      ctx.strokeStyle = theme.gateway;
      ctx.lineWidth = 1.1;
      ctx.beginPath();
      let startedGw = false;
      for (let i = startIdx; i <= endIdx; i += step) {
        const gw = buckets[i].net_gateway_ms;
        if (gw == null) continue;
        const px = toX(buckets[i].t_offset_ms / 1000);
        const py = toPingY(gw);
        if (!startedGw) {
          ctx.moveTo(px, py);
          startedGw = true;
        } else {
          ctx.lineTo(px, py);
        }
      }
      ctx.stroke();
      ctx.restore();
    }

    if (uiMode === 'detailed' && showPeakBand) {
      ctx.strokeStyle = 'rgba(217, 119, 87, 0.78)';
      ctx.lineWidth = 1.1;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      for (let i = startIdx; i <= endIdx; i += step) {
        // Pick peak within stride so narrow spikes remain crisp even at 12k samples
        let peakVal = buckets[i].ft_max_ms;
        let peakSec = buckets[i].t_offset_ms / 1000;
        for (let k = i + 1; k < Math.min(i + step, endIdx + 1); k++) {
          if (buckets[k].ft_max_ms > peakVal) {
            peakVal = buckets[k].ft_max_ms;
            peakSec = buckets[k].t_offset_ms / 1000;
          }
        }
        const px = toX(peakSec);
        const py = toY(peakVal);
        if (i === startIdx) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.stroke();
      ctx.setLineDash([]);
    }

    // Primary Palette-Accent Line + Soft Area Fill
    ctx.strokeStyle = theme.accent;
    ctx.lineWidth = uiMode === 'simple' ? 2.2 : 1.85;
    ctx.beginPath();
    let firstX = padL;
    let lastX = padL;
    for (let i = startIdx; i <= endIdx; i += step) {
      const b = buckets[i];
      const val = uiMode === 'simple' ? bucketFps(b) : b.ft_median_ms;
      const px = toX(b.t_offset_ms / 1000);
      const py = toY(val);
      if (i === startIdx) {
        firstX = px;
        ctx.moveTo(px, py);
      } else {
        ctx.lineTo(px, py);
      }
      lastX = px;
    }
    ctx.stroke();

    ctx.lineTo(lastX, padT + plotH);
    ctx.lineTo(firstX, padT + plotH);
    ctx.closePath();
    ctx.fillStyle = theme.accentFill;
    ctx.fill();

    // Hover crosshair & highlight dot
    if (hoverIdx != null && buckets[hoverIdx]) {
      const hb = buckets[hoverIdx];
      const hx = toX(hb.t_offset_ms / 1000);
      const hVal = uiMode === 'simple' ? bucketFps(hb) : hb.ft_median_ms;
      const hy = toY(hVal);

      if (hx >= padL && hx <= padL + plotW) {
        ctx.strokeStyle = theme.axisText;
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(hx, padT);
        ctx.lineTo(hx, padT + plotH);
        ctx.stroke();

        ctx.fillStyle = theme.accent;
        ctx.beginPath();
        ctx.arc(hx, hy, 4, 0, Math.PI * 2);
        ctx.fill();
        ctx.strokeStyle = theme.bg;
        ctx.lineWidth = 1.5;
        ctx.stroke();
      }
    }

    ctx.restore();

    // Right-side Ping axis ticks if enabled
    if (uiMode === 'detailed' && showPingOverlay && hasPingData) {
      ctx.font = '10px "IBM Plex Mono", monospace';
      ctx.fillStyle = theme.ping;
      ctx.textAlign = 'left';
      ctx.textBaseline = 'middle';
      ctx.fillText(`${pingMax}ms`, padL + plotW + 5, padT + 4);
      ctx.fillText(`${Math.round(pingMax / 2)}ms`, padL + plotW + 5, padT + plotH / 2);
      ctx.fillText('0ms', padL + plotW + 5, padT + plotH - 4);
    }

    // Plot border
    ctx.strokeStyle = theme.grid;
    ctx.lineWidth = 1;
    ctx.strokeRect(padL, padT, plotW, plotH);

    ctx.restore();
  }

  $effect(() => {
    void width;
    void buckets;
    void spikes;
    void bookmarks;
    void highlightedSpikeIds;
    void viewStart;
    void viewEnd;
    void hoverIdx;
    void uiMode;
    void showPeakBand;
    void showGpuBusy;
    void showPingOverlay;
    void themeMode;
    void colorPalette;
    void locale;
    drawCanvas();
  });

  let resizeObserver: ResizeObserver | null = null;
  onMount(() => {
    if (wrapEl) {
      width = wrapEl.clientWidth || 680;
      resizeObserver = new ResizeObserver((entries) => {
        for (const entry of entries) {
          width = Math.max(320, Math.round(entry.contentRect.width));
        }
      });
      resizeObserver.observe(wrapEl);
    }
  });

  onDestroy(() => {
    resizeObserver?.disconnect();
  });

  function spikeLaneColor(sp: SpikeEvent): string {
    if (sp.cause_tags.some((tag) => tag.includes('vram'))) return '#e08b36';
    if (sp.cause_tags.some((tag) => tag.includes('throttle'))) return '#ef5a47';
    if (sp.cause_tags.some((tag) => tag.includes('bg_cpu'))) return '#6ca0dc';
    return '#b69f5c';
  }

  function spikeLeftPct(tOffsetMs: number): number {
    const span = Math.max(viewEnd - viewStart, 0.1);
    return ((tOffsetMs / 1000.0 - viewStart) / span) * 100.0;
  }

  let hoveredBucket = $derived(hoverIdx != null ? buckets[hoverIdx] ?? null : null);
  let minimapLeftPct = $derived.by(() => {
    const total = Math.max(fullMax - fullMin, 0.1);
    return ((viewStart - fullMin) / total) * 100;
  });
  let minimapWidthPct = $derived.by(() => {
    const total = Math.max(fullMax - fullMin, 0.1);
    return Math.max(4, ((viewEnd - viewStart) / total) * 100);
  });
</script>

<div class="chart-card panel">
  <div class="chart-toolbar">
    <div class="chart-title-group">
      <h2 class="display-font chart-title">
        {uiMode === 'simple' ? t(locale, 'chart.title_simple') : t(locale, 'chart.title')}
      </h2>
      <span class="chart-hint">
        {uiMode === 'simple' ? t(locale, 'chart.hint_simple') : t(locale, 'chart.hint')}
      </span>
    </div>

    <div class="chart-controls">
      {#if uiMode === 'detailed'}
        <label class="toggle-chip">
          <input type="checkbox" bind:checked={showPeakBand} />
          <span class="swatch peak"></span>
          <span>{t(locale, 'chart.series_max')}</span>
        </label>
        <label class="toggle-chip">
          <input type="checkbox" bind:checked={showGpuBusy} />
          <span class="swatch gpu"></span>
          <span>{t(locale, 'chart.overlay_gpu')}</span>
        </label>
        {#if hasPingData}
          <label class="toggle-chip">
            <input type="checkbox" bind:checked={showPingOverlay} />
            <span class="swatch ping"></span>
            <span>{t(locale, 'chart.ping_overlay')}</span>
          </label>
        {/if}
      {/if}

      <div class="zoom-group" role="group" aria-label="Zoom Controls">
        <button type="button" class="btn-zoom" title="Zoom Out" onclick={() => applyZoom(1.4)}>−</button>
        <span class="mono zoom-pill">{zoomRatio.toFixed(1)}×</span>
        <button type="button" class="btn-zoom" title="Zoom In" onclick={() => applyZoom(0.7)}>+</button>
        <button type="button" class="btn-subtle" onclick={resetZoom}>
          {t(locale, 'action.reset_zoom')}
        </button>
      </div>

      {#if spikes.length > 0}
        <button type="button" class="btn-spike-jump" onclick={jumpToNextSpike}>
          {t(locale, 'action.next_spike')} ({spikes.length})
        </button>
      {/if}

      {#if uiMode === 'simple' && onRequestDetailedMode}
        <button type="button" class="btn-link-detail" onclick={onRequestDetailedMode}>
          {t(locale, 'chart.open_detailed')}
        </button>
      {/if}
    </div>
  </div>

  <div class="canvas-wrap" bind:this={wrapEl}>
    {#if bookmarks.length > 0}
      <div class="bm-pin-bar" aria-label={t(locale, 'bookmark.section_title')}>
        {#each bookmarks as bm (bm.id)}
          {@const leftPct = spikeLeftPct(bm.t_offset_ms)}
          {#if leftPct >= 0 && leftPct <= 100}
            <button
              type="button"
              class={`bm-pin ${bm.verdict}`}
              style="left: {leftPct.toFixed(2)}%;"
              title={`Alt+F11 · ${(bm.t_offset_ms / 1000).toFixed(1)}s · ${t(locale, `bookmark.badge.${bm.verdict}`)}`}
              onclick={() => onSelectBookmark?.(bm)}
            >
              ⚑
            </button>
          {/if}
        {/each}
      </div>
    {/if}
    <canvas
      bind:this={canvasEl}
      style="width: 100%; height: {height}px; cursor: {isPanning ? 'grabbing' : 'grab'};"
      onwheel={handleWheel}
      onpointerdown={handlePointerDown}
      onpointermove={handlePointerMove}
      onpointerup={handlePointerUp}
      onpointerleave={() => {
        hoverIdx = null;
        hoverPos = null;
        isPanning = false;
      }}
    ></canvas>

    {#if hoveredBucket && hoverPos}
      <div
        class="chart-tooltip mono"
        style="left: {Math.min(Math.max(hoverPos.x + 14, 62), Math.max(62, width - 195))}px; top: 14px;"
      >
        <div class="tt-time">{(hoveredBucket.t_offset_ms / 1000).toFixed(1)}s</div>
        {#if uiMode === 'simple'}
          <div class="tt-main">{bucketFps(hoveredBucket).toFixed(0)} FPS</div>
          {#if hoveredBucket.gpu_temp_c != null}
            <div class="tt-sub">GPU: {hoveredBucket.gpu_temp_c.toFixed(0)}°C</div>
          {/if}
        {:else}
          <div class="tt-main">Med {hoveredBucket.ft_median_ms.toFixed(2)} ms</div>
          <div class="tt-sub">Peak {hoveredBucket.ft_max_ms.toFixed(2)} ms</div>
          {#if hoveredBucket.gpu_busy_ms != null}
            <div class="tt-sub">GPU {hoveredBucket.gpu_busy_ms.toFixed(2)} ms</div>
          {/if}
          {#if hoveredBucket.vram_ded_mb != null}
            <div class="tt-sub">VRAM {Math.round(hoveredBucket.vram_ded_mb)} MB</div>
          {/if}
        {/if}
        {#if hoveredBucket.net_external_ms != null || hoveredBucket.net_gateway_ms != null}
          <div class="tt-sub ping-tt">
            Ping {hoveredBucket.net_external_ms?.toFixed(0) ?? '—'} ms
            (Modem {hoveredBucket.net_gateway_ms?.toFixed(1) ?? '—'} ms)
          </div>
        {/if}
      </div>
    {/if}
  </div>

  {#if zoomRatio > 1.03}
    <div
      class="minimap-bar"
      role="slider"
      tabindex="0"
      aria-label="Timeline Scrollbar"
      aria-valuemin={fullMin}
      aria-valuemax={fullMax}
      aria-valuenow={viewStart}
      onclick={handleMinimapClick}
      onkeydown={(e) => {
        if (e.key === 'ArrowRight') applyZoom(1, 0.8);
      }}
    >
      <div
        class="minimap-thumb"
        style="left: {minimapLeftPct.toFixed(2)}%; width: {minimapWidthPct.toFixed(2)}%;"
      ></div>
    </div>
  {/if}

  {#if uiMode === 'detailed'}
    <div class="event-strip-wrap">
      <div class="event-strip-header">
        <span class="strip-label">{t(locale, 'chart.events_strip')}</span>
        <div class="strip-legend">
          <span><i class="dot" style="background:#ef5a47"></i>Throttle / Freeze</span>
          <span><i class="dot" style="background:#e08b36"></i>VRAM</span>
          <span><i class="dot" style="background:#6ca0dc"></i>CPU</span>
        </div>
      </div>
      <div class="event-strip-track" role="region" aria-label={t(locale, 'chart.events_strip')}>
        {#if spikes.length === 0}
          <span class="strip-empty">{t(locale, 'chart.no_events')}</span>
        {:else}
          {#each spikes as sp (sp.id)}
            {@const leftPct = spikeLeftPct(sp.t_offset_ms)}
            {#if leftPct >= 0 && leftPct <= 100}
              <button
                type="button"
                class="event-tick"
                class:active={highlightedSpikeIds.includes(sp.id)}
                style="left: {leftPct.toFixed(2)}%; background: {spikeLaneColor(sp)};"
                title={`${(sp.t_offset_ms / 1000).toFixed(1)}s · ${sp.frame_time_ms.toFixed(1)} ms (${sp.cause_tags.join(', ') || sp.severity})`}
                onclick={() => onSelectSpike?.(sp)}
              ></button>
            {/if}
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .chart-card {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .chart-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .chart-title-group {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex-wrap: wrap;
  }

  .chart-title {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
    text-transform: uppercase;
    color: var(--ink);
  }

  .chart-hint {
    font-size: 12px;
    color: var(--ink-muted);
  }

  .chart-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .toggle-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--ink-muted);
    cursor: pointer;
    user-select: none;
  }

  .toggle-chip input {
    accent-color: var(--accent);
  }

  .swatch {
    width: 10px;
    height: 3px;
    border-radius: 2px;
  }

  .swatch.peak {
    background: #d97757;
  }

  .swatch.gpu {
    background: var(--chart-secondary);
  }

  .swatch.ping {
    background: var(--chart-ping);
  }

  .bm-pin-bar {
    position: relative;
    height: 20px;
    margin: 0 16px 2px 56px;
  }

  .bm-pin {
    position: absolute;
    top: 0;
    transform: translateX(-50%);
    background: var(--accent-dim);
    border: 1px solid var(--accent);
    color: var(--accent);
    border-radius: 4px;
    padding: 0 5px;
    font-size: 11px;
    line-height: 18px;
    font-weight: 700;
  }

  .bm-pin.fps_hardware,
  .bm-pin.both {
    background: var(--critical-dim);
    border-color: var(--critical);
    color: var(--critical);
  }

  .bm-pin.wifi_router,
  .bm-pin.isp_internet {
    background: var(--surface-2);
    border-color: var(--chart-ping);
    color: var(--chart-ping);
  }

  .ping-tt {
    color: var(--chart-ping);
  }

  .zoom-group {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 2px 4px;
  }

  .btn-zoom {
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 4px;
    width: 24px;
    height: 24px;
    font-weight: 700;
    font-size: 13px;
    line-height: 1;
  }

  .btn-zoom:hover {
    border-color: var(--accent);
    color: var(--accent);
  }

  .zoom-pill {
    font-size: 11px;
    color: var(--ink-muted);
    padding: 0 5px;
  }

  .btn-subtle {
    background: transparent;
    border: none;
    padding: 3px 7px;
    font-size: 11.5px;
    color: var(--ink);
  }

  .btn-subtle:hover {
    color: var(--accent);
  }

  .btn-spike-jump {
    background: var(--critical-dim);
    border: 1px solid var(--critical);
    color: var(--ink);
    border-radius: 4px;
    padding: 4px 9px;
    font-size: 11.5px;
    font-weight: 600;
  }

  .btn-link-detail {
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font-size: 12px;
    color: var(--ink-muted);
  }

  .btn-link-detail:hover {
    color: var(--accent);
    border-color: var(--accent);
  }

  .canvas-wrap {
    position: relative;
    width: 100%;
    min-width: 0;
    user-select: none;
  }

  canvas {
    display: block;
    border-radius: 4px;
  }

  .chart-tooltip {
    position: absolute;
    pointer-events: none;
    background: var(--surface-1);
    border: 1px solid var(--accent);
    border-radius: 5px;
    padding: 6px 10px;
    font-size: 11.5px;
    min-width: 120px;
    z-index: 4;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.28);
  }

  .tt-time {
    color: var(--ink-muted);
    font-size: 10.5px;
  }

  .tt-main {
    color: var(--accent);
    font-weight: 700;
    font-size: 13px;
  }

  .tt-sub {
    color: var(--ink);
    font-size: 11px;
  }

  .minimap-bar {
    position: relative;
    height: 12px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 4px;
    cursor: pointer;
  }

  .minimap-thumb {
    position: absolute;
    top: 1px;
    bottom: 1px;
    background: var(--accent-dim);
    border: 1px solid var(--accent);
    border-radius: 3px;
  }

  .event-strip-wrap {
    border-top: 1px solid var(--border);
    padding-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .event-strip-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 11px;
    color: var(--ink-muted);
    gap: 8px;
    flex-wrap: wrap;
  }

  .strip-label {
    text-transform: uppercase;
    letter-spacing: 0.05em;
    font-weight: 600;
  }

  .strip-legend {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
  }

  .strip-legend span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 2px;
  }

  .event-strip-track {
    position: relative;
    height: 22px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
    display: flex;
    align-items: center;
    padding: 0 8px;
  }

  .strip-empty {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .event-tick {
    position: absolute;
    top: 2px;
    bottom: 2px;
    width: 4px;
    transform: translateX(-50%);
    border: none;
    padding: 0;
    border-radius: 1px;
    opacity: 0.85;
  }

  .event-tick.active {
    width: 6px;
    opacity: 1;
    box-shadow: 0 0 0 1px var(--ink);
  }
</style>
