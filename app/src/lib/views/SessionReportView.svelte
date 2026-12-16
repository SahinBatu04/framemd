<script lang="ts">
  import type {
    Finding,
    HardwareProfile,
    SessionComparison,
    SessionReport,
    SessionSummary,
    SpikeEvent,
    UserBookmark,
  } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';
  import { api } from '../ipc';
  import { renderShareablePngCard } from '../exportCard';
  import InteractiveChart from '../components/InteractiveChart.svelte';
  import FindingsList from '../components/FindingsList.svelte';
  import SessionComparePanel from '../components/SessionComparePanel.svelte';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    themeMode?: string;
    colorPalette?: string;
    report: SessionReport | null;
    hwProfile: HardwareProfile | null;
    sessions: SessionSummary[];
    stressActive: boolean;
    recording: boolean;
    selectedDurationSec: number | null;
    compareRequest?: { beforeId: string; afterId: string; seq: number } | null;
    onChangeDuration: (sec: number | null) => void;
    onSelectSession: (id: string) => void;
    onStartCapture: () => void;
    onStopCapture: () => void;
    onDeleteSession: (sessionId: string) => void;
    onToggleStress: () => void;
    onRequestDetailedMode: () => void;
    onOpenGameSettings?: (exeName: string) => void;
  }

  let {
    locale,
    uiMode,
    themeMode = 'dark',
    colorPalette = 'pitwall_amber',
    report,
    hwProfile,
    sessions,
    stressActive,
    recording,
    selectedDurationSec,
    compareRequest = null,
    onChangeDuration,
    onSelectSession,
    onStartCapture,
    onStopCapture,
    onDeleteSession,
    onToggleStress,
    onRequestDetailedMode,
    onOpenGameSettings,
  }: Props = $props();

  let selectedFindingId = $state<number | null>(null);
  let highlightedSpikeIds = $state<number[]>([]);
  let focusRangeSec = $state<[number, number] | null>(null);

  let compareOpen = $state(false);
  let beforeId = $state('');
  let afterId = $state('');
  let comparison = $state<SessionComparison | null>(null);
  let compareLoading = $state(false);
  let exportNotice = $state<string | null>(null);
  let exporting = $state(false);

  async function loadComparison(bId: string, aId: string) {
    if (!bId || !aId) return;
    compareLoading = true;
    try {
      comparison = await api.compareSessions(bId, aId);
    } finally {
      compareLoading = false;
    }
  }

  function handleToggleCompare() {
    if (compareOpen) {
      compareOpen = false;
      return;
    }
    if (sessions.length < 2) return;
    const currentId = report?.session.id ?? sessions[0].id;
    const currentExe = report?.session.exe_name ?? sessions[0].exe_name;
    // Smart default: pick previous session of the SAME game if available
    const sameGamePrev = sessions.find(
      (s) => s.id !== currentId && s.exe_name.toLowerCase() === currentExe.toLowerCase(),
    );
    const fallbackPrev = sessions.find((s) => s.id !== currentId) ?? sessions[1];
    beforeId = (sameGamePrev ?? fallbackPrev).id;
    afterId = currentId;
    compareOpen = true;
    void loadComparison(beforeId, afterId);
  }

  function handleChangeBefore(id: string) {
    beforeId = id;
    void loadComparison(beforeId, afterId);
  }

  function handleChangeAfter(id: string) {
    afterId = id;
    void loadComparison(beforeId, afterId);
  }

  function handleSwapCompare() {
    const tmp = beforeId;
    beforeId = afterId;
    afterId = tmp;
    void loadComparison(beforeId, afterId);
  }

  async function handleExportHtml() {
    if (!report || exporting) return;
    exporting = true;
    exportNotice = null;
    try {
      const saved = await api.exportSessionHtml(report.session.id, locale);
      if (saved) {
        exportNotice = `${t(locale, 'export.saved_ok')}: ${saved}`;
      }
    } finally {
      exporting = false;
    }
  }

  async function handleExportPng() {
    if (!report || exporting) return;
    exporting = true;
    exportNotice = null;
    try {
      const dataUrl = renderShareablePngCard(report, hwProfile, locale);
      const slug = report.session.game_title || report.session.exe_name;
      const saved = await api.exportSessionPng(slug, dataUrl);
      if (saved) {
        exportNotice = `${t(locale, 'export.saved_ok')}: ${saved}`;
      }
    } finally {
      exporting = false;
    }
  }

  let lastCompareSeq = 0;

  $effect(() => {
    if (compareRequest && compareRequest.seq !== lastCompareSeq) {
      lastCompareSeq = compareRequest.seq;
      beforeId = compareRequest.beforeId;
      afterId = compareRequest.afterId;
      compareOpen = true;
      void loadComparison(beforeId, afterId);
    }
  });

  $effect(() => {
    void report?.session.id;
    selectedFindingId = null;
    highlightedSpikeIds = [];
    focusRangeSec = null;
  });

  function computeSmoothnessScore(rep: SessionReport): {
    score: number;
    tone: 'ok' | 'warn' | 'critical';
    labelKey: string;
    verdictKey: string;
  } {
    let score = 100;
    const avg = rep.session.avg_fps ?? 60;
    const low = rep.session.p99_fps ?? avg;
    if (avg < 30) score -= 35;
    else if (avg < 55) score -= 18;
    if (avg > 0 && low / avg < 0.5) score -= 18;
    else if (avg > 0 && low / avg < 0.75) score -= 8;

    score -= Math.min(30, rep.session.stutter_count * 4);
    if (rep.session.is_igpu_warning) score -= 40;
    const hasCritical = rep.findings.some((f) => f.severity === 'critical');
    if (hasCritical) score -= 20;
    const hasWarn = rep.findings.some((f) => f.severity === 'warning');
    if (hasWarn) score -= 6;

    const clamped = Math.max(12, Math.min(100, Math.round(score)));
    if (clamped >= 85 && !rep.session.is_igpu_warning && !hasCritical) {
      return {
        score: clamped,
        tone: 'ok',
        labelKey: 'score.great',
        verdictKey: 'score.verdict_great',
      };
    }
    if (clamped >= 60 && !rep.session.is_igpu_warning && !hasCritical) {
      return {
        score: clamped,
        tone: 'warn',
        labelKey: 'score.good',
        verdictKey: 'score.verdict_good',
      };
    }
    return {
      score: clamped,
      tone: 'critical',
      labelKey: 'score.poor',
      verdictKey: 'score.verdict_poor',
    };
  }

  function handleSelectFinding(f: Finding) {
    selectedFindingId = f.id;
    highlightedSpikeIds = f.spike_ids;
    if (report && f.spike_ids.length > 0) {
      const first = report.spike_events.find((s) => f.spike_ids.includes(s.id));
      if (first) {
        const center = first.t_offset_ms / 1000.0;
        focusRangeSec = [Math.max(0, center - 12), center + 12];
      }
    }
  }

  function handleSelectSpike(sp: SpikeEvent) {
    highlightedSpikeIds = [sp.id];
    const center = sp.t_offset_ms / 1000.0;
    focusRangeSec = [Math.max(0, center - 8), center + 8];
  }

  function handleSelectBookmark(bm: UserBookmark) {
    const center = bm.t_offset_ms / 1000.0;
    focusRangeSec = [Math.max(0, center - 10), center + 10];
  }

  function bookmarkTone(verdict: string): string {
    if (verdict === 'fps_hardware' || verdict === 'both') return 'critical';
    if (verdict === 'wifi_router' || verdict === 'isp_internet') return 'warn';
    return 'ok';
  }

  function fmtNum(v: number | null | undefined, digits = 1): string {
    if (v == null || Number.isNaN(v)) return '—';
    return v.toFixed(digits);
  }

  function bnBadgeTone(bound: string): string {
    if (bound === 'stutter_bound') return 'critical';
    if (bound === 'cpu_bound') return 'warn';
    return 'ok';
  }
</script>

<section class="report-shell">
  {#if sessions.length > 0}
    <div class="session-picker panel">
      <label class="picker-label">
        <span>{t(locale, 'report.select_session')}</span>
        <select
          value={report?.session.id ?? ''}
          onchange={(e) => {
            const val = (e.currentTarget as HTMLSelectElement).value;
            if (val && val !== 'stress-preview-12k') onSelectSession(val);
          }}
        >
          {#each sessions as s (s.id)}
            <option value={s.id}>
              {s.game_title || s.exe_name} — {s.avg_fps?.toFixed(0) ?? '?'} FPS ({new Date(s.started_at).toLocaleTimeString()})
            </option>
          {/each}
        </select>
      </label>

      <div class="banner-actions">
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
            {uiMode === 'simple'
              ? t(locale, 'action.record_quick_simple')
              : t(locale, 'action.record_quick')}
          </button>
        {/if}
        {#if sessions.length >= 2 && !stressActive}
          <button
            type="button"
            class="btn-secondary"
            class:active={compareOpen}
            onclick={handleToggleCompare}
          >
            {compareOpen ? t(locale, 'action.close_compare') : t(locale, 'action.compare_ab')}
          </button>
        {/if}
        {#if report && !stressActive}
          <button
            type="button"
            class="btn-secondary"
            disabled={exporting}
            onclick={handleExportPng}
          >
            {t(locale, 'action.export_png')}
          </button>
          <button
            type="button"
            class="btn-secondary"
            disabled={exporting}
            onclick={handleExportHtml}
          >
            {t(locale, 'action.export_html')}
          </button>
          <button
            type="button"
            class="btn-secondary"
            onclick={() => onDeleteSession(report.session.id)}
          >
            {t(locale, 'action.delete_session')}
          </button>
        {/if}
        {#if uiMode === 'detailed' || stressActive}
          <button type="button" class="btn-secondary" class:active={stressActive} onclick={onToggleStress}>
            {stressActive ? t(locale, 'action.exit_stress') : t(locale, 'action.stress_12k')}
          </button>
        {/if}
      </div>
    </div>

    {#if exportNotice}
      <div class="export-toast panel mono" role="status">
        <span>✓ {exportNotice}</span>
        <button type="button" class="toast-close" onclick={() => (exportNotice = null)}>×</button>
      </div>
    {/if}

    {#if compareOpen && sessions.length >= 2}
      <SessionComparePanel
        {locale}
        {themeMode}
        {colorPalette}
        {sessions}
        {beforeId}
        {afterId}
        {comparison}
        loading={compareLoading}
        onChangeBefore={handleChangeBefore}
        onChangeAfter={handleChangeAfter}
        onSwap={handleSwapCompare}
        onClose={() => (compareOpen = false)}
      />
    {/if}
  {/if}

  {#if !report}
    <div class="empty-state panel">
      <h2 class="display-font">{t(locale, 'nav.report')}</h2>
      <p>{t(locale, 'history.empty')}</p>
      <div class="empty-actions">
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
      </div>
    </div>
  {:else}
    {#if uiMode === 'simple'}
      {@const verdict = computeSmoothnessScore(report)}
      <div class="hero-card panel">
        <div class="hero-left">
          <div class={`score-ring ${verdict.tone}`}>
            <span class="mono score-num">{verdict.score}</span>
            <span class="score-max">/100</span>
          </div>
          <div class="hero-copy">
            <div class="hero-title-row">
              <strong class="display-font hero-status">{t(locale, verdict.labelKey)}</strong>
              {#if report.session.gpu_name}
                <span class={`badge ${report.session.is_igpu_warning ? 'critical' : 'ok'}`}>
                  {report.session.is_igpu_warning
                    ? t(locale, 'score.gpu_warn')
                    : `${report.session.gpu_name} · ${t(locale, 'score.gpu_ok')}`}
                </span>
              {/if}
            </div>
            <p class="hero-verdict">{t(locale, verdict.verdictKey)}</p>
          </div>
        </div>
      </div>

      <div class="kpi-strip simple">
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'simple.kpi.avg')}</span>
          <strong class="mono kpi-value amber">{fmtNum(report.session.avg_fps, 0)} FPS</strong>
          <span class="kpi-help">{t(locale, 'simple.kpi.avg_help')}</span>
        </div>
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'simple.kpi.low')}</span>
          <strong class="mono kpi-value">{fmtNum(report.session.p99_fps, 0)} FPS</strong>
          <span class="kpi-help">{t(locale, 'simple.kpi.low_help')}</span>
        </div>
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'simple.kpi.stutters')}</span>
          <strong class="mono kpi-value" class:critical={report.session.stutter_count > 3}>
            {report.session.stutter_count} {t(locale, 'simple.kpi.stutters_unit')}
          </strong>
          <span class="kpi-help">{t(locale, 'simple.kpi.stutters_help')}</span>
        </div>
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'simple.kpi.gpu')}</span>
          <strong class={`kpi-gpu ${report.session.is_igpu_warning ? 'critical' : 'ok'}`}>
            {report.session.gpu_name || 'GPU'}
          </strong>
          <span class="kpi-help">
            {report.session.is_igpu_warning
              ? t(locale, 'simple.kpi.gpu_bad_help')
              : t(locale, 'simple.kpi.gpu_ok_help')}
          </span>
        </div>
      </div>
    {:else}
      <div class="kpi-strip">
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'kpi.avg_fps')}</span>
          <strong class="mono kpi-value amber">{fmtNum(report.session.avg_fps)}</strong>
        </div>
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'kpi.p99_fps')}</span>
          <strong class="mono kpi-value">{fmtNum(report.session.p99_fps)}</strong>
        </div>
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'kpi.p999_fps')}</span>
          <strong class="mono kpi-value">{fmtNum(report.session.p999_fps)}</strong>
        </div>
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'kpi.stutters')}</span>
          <strong class="mono kpi-value" class:critical={report.session.stutter_count > 3}>
            {report.session.stutter_count}
          </strong>
        </div>
        <div class="kpi-card panel">
          <span class="kpi-label">{t(locale, 'kpi.overhead')}</span>
          <strong class="mono kpi-value ok">
            {fmtNum(report.session.self_cpu_pct, 2)}% · {fmtNum(report.session.self_ram_mb, 1)} MB
          </strong>
        </div>
      </div>
    {/if}

    {#if report.bottleneck}
      {@const bn = report.bottleneck}
      <div class="bn-card panel">
        <div class="bn-head">
          <div class="bn-title-group">
            <span class="bn-label">{t(locale, 'bn.title')}</span>
            <span class={`badge ${bnBadgeTone(bn.bound_type)}`}>
              {t(locale, `bn.${bn.bound_type}`)}
            </span>
            {#if bn.frame_gen_detected}
              <span class="badge warn">{t(locale, 'bn.fg_badge')}</span>
            {/if}
          </div>
          <p class="bn-desc">{t(locale, `bn.${bn.bound_type}_desc`)}</p>
        </div>

        <div class="bn-metrics mono">
          <div class="bn-pill">
            <span>{t(locale, 'bn.temps_label')}</span>
            <strong>
              CPU %{bn.cpu_util_avg.toFixed(0)}
              {#if bn.cpu_temp_peak_c != null}
                (<em class:hot-val={bn.cpu_temp_peak_c >= 93}>{bn.cpu_temp_peak_c.toFixed(1)}°C</em>)
              {/if}
              · GPU %{bn.gpu_util_avg.toFixed(0)}
              {#if bn.gpu_temp_peak_c != null}
                ({bn.gpu_temp_peak_c.toFixed(0)}°C)
              {/if}
            </strong>
          </div>

          <div class="bn-pill">
            <span>{t(locale, 'bn.vram_label')}</span>
            <strong>
              {#if bn.vram_peak_mb != null}
                {(bn.vram_peak_mb / 1024).toFixed(2)} / {(bn.vram_total_mb / 1024).toFixed(1)} GB
                ({bn.vram_peak_pct?.toFixed(0) ?? '—'}%)
              {:else}
                —
              {/if}
            </strong>
          </div>

          <div class="bn-pill">
            <span>{t(locale, 'bn.ram_min_label')}</span>
            <strong class:hot-val={bn.min_free_ram_mb != null && bn.min_free_ram_mb < 1150}>
              {bn.min_free_ram_mb != null ? `${bn.min_free_ram_mb} MB` : '—'}
            </strong>
          </div>

          <div class="bn-pill">
            <span>{t(locale, 'bn.bg_apps_label')}</span>
            <strong>
              {#if bn.top_background_apps.length > 0}
                {bn.top_background_apps.slice(0, 2).map(([n, p]) => `${n} (${p.toFixed(0)}%)`).join(', ')}
              {:else}
                {t(locale, 'bn.none_detected')}
              {/if}
            </strong>
          </div>
        </div>
      </div>
    {/if}

    <div class="workspace-grid">
      <div class="chart-col">
        <InteractiveChart
          {locale}
          {uiMode}
          {themeMode}
          {colorPalette}
          buckets={report.frame_buckets}
          spikes={report.spike_events}
          bookmarks={report.bookmarks ?? []}
          {highlightedSpikeIds}
          {focusRangeSec}
          onSelectSpike={handleSelectSpike}
          onSelectBookmark={handleSelectBookmark}
          {onRequestDetailedMode}
        />

        {#if report.bookmarks && report.bookmarks.length > 0}
          <div class="bookmarks-card panel">
            <div class="bm-head">
              <strong class="display-font">⚑ {t(locale, 'bookmark.section_title')}</strong>
              <span class="mono badge">{report.bookmarks.length}</span>
            </div>
            <div class="bm-list">
              {#each report.bookmarks as bm (bm.id)}
                <div class="bm-item">
                  <div class="bm-item-top">
                    <span class={`badge ${bookmarkTone(bm.verdict)}`}>
                      {t(locale, `bookmark.badge.${bm.verdict}`)}
                    </span>
                    <button
                      type="button"
                      class="btn-bm-focus"
                      onclick={() => handleSelectBookmark(bm)}
                    >
                      {t(locale, 'bookmark.focus_btn')} →
                    </button>
                  </div>
                  <p class="bm-text">{t(locale, bm.summary_key, bm.params)}</p>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        {#if report.network_summary}
          {@const net = report.network_summary}
          <div class="net-summary-card panel">
            <div class="net-head">
              <strong class="display-font">{t(locale, 'report.network_summary')}</strong>
              <span class="mono badge">{net.probe_host} · {net.samples_count}s</span>
            </div>
            <div class="bn-metrics mono">
              <div class="bn-pill">
                <span>{t(locale, 'report.net_gw')}</span>
                <strong class:hot-val={(net.gateway_peak_ms ?? 0) >= 20}>
                  {net.gateway_avg_ms?.toFixed(1) ?? '—'} / {net.gateway_peak_ms?.toFixed(1) ?? '—'} ms
                </strong>
              </div>
              <div class="bn-pill">
                <span>{t(locale, 'report.net_ext')}</span>
                <strong class:hot-val={(net.external_peak_ms ?? 0) >= 120}>
                  {net.external_avg_ms?.toFixed(1) ?? '—'} / {net.external_peak_ms?.toFixed(0) ?? '—'} ms
                </strong>
              </div>
              <div class="bn-pill">
                <span>{t(locale, 'report.net_jitter')}</span>
                <strong>
                  {net.external_jitter_ms?.toFixed(1) ?? '—'} ms
                </strong>
              </div>
              <div class="bn-pill">
                <span>{t(locale, 'report.net_loss')}</span>
                <strong class:hot-val={net.packet_loss_pct >= 2}>
                  {net.packet_loss_pct.toFixed(1)}%
                </strong>
              </div>
            </div>
          </div>
        {/if}
      </div>
      <div class="findings-col">
        <FindingsList
          {locale}
          {uiMode}
          findings={report.findings}
          {selectedFindingId}
          onSelectFinding={handleSelectFinding}
          onOpenGameSettings={onOpenGameSettings ? () => onOpenGameSettings(report.session.exe_name) : undefined}
        />
      </div>
    </div>
  {/if}
</section>

<style>
  .report-shell {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    min-height: 0;
  }

  .session-picker {
    padding: 10px 14px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .picker-label {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
    color: var(--ink-muted);
    flex-wrap: wrap;
  }

  .picker-label select {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 6px 10px;
    min-width: 260px;
    font-size: 13px;
  }

  .empty-state {
    padding: 28px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    align-items: flex-start;
  }

  .empty-state h2 {
    margin: 0;
    font-size: 20px;
    text-transform: uppercase;
  }

  .empty-state p {
    margin: 0;
    color: var(--ink-muted);
  }

  .hero-card {
    padding: 14px 16px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    flex-wrap: wrap;
  }

  .hero-left {
    display: flex;
    align-items: center;
    gap: 16px;
    min-width: 0;
  }

  .score-ring {
    width: 66px;
    height: 66px;
    border-radius: 50%;
    border: 3px solid var(--ok);
    background: var(--ok-dim);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .score-ring.warn {
    border-color: var(--accent);
    background: var(--accent-dim);
  }

  .score-ring.critical {
    border-color: var(--critical);
    background: var(--critical-dim);
  }

  .score-num {
    font-size: 22px;
    font-weight: 700;
    line-height: 1;
    color: var(--ink);
  }

  .score-max {
    font-size: 10px;
    color: var(--ink-muted);
  }

  .hero-copy {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .hero-title-row {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .hero-status {
    font-size: 20px;
    color: var(--ink);
  }

  .hero-verdict {
    margin: 0;
    font-size: 13px;
    color: var(--ink-muted);
  }

  .banner-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .btn-primary,
  .btn-secondary {
    border-radius: 5px;
    padding: 7px 14px;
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
    padding: 7px 14px;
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

  .empty-actions {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    align-items: center;
  }

  .btn-secondary {
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--ink);
  }

  .btn-secondary.active,
  .btn-secondary:hover {
    border-color: var(--accent);
  }

  .export-toast {
    padding: 8px 12px;
    border-color: var(--ok);
    background: var(--ok-dim);
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    font-size: 12px;
    color: var(--ink);
  }

  .toast-close {
    background: transparent;
    border: none;
    color: var(--ink);
    font-size: 16px;
    line-height: 1;
    padding: 2px 6px;
  }

  .kpi-strip {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 10px;
  }

  .kpi-strip.simple {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }

  .kpi-card {
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .kpi-label {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--ink-muted);
  }

  .kpi-value {
    font-size: 19px;
    font-weight: 600;
    color: var(--ink);
  }

  .kpi-gpu {
    font-size: 14px;
    font-weight: 600;
    line-height: 1.3;
  }

  .kpi-gpu.ok {
    color: var(--ok);
  }

  .kpi-gpu.critical {
    color: var(--critical);
  }

  .kpi-help {
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .kpi-value.amber {
    color: var(--accent);
  }

  .kpi-value.critical {
    color: var(--critical);
  }

  .kpi-value.ok {
    color: var(--ok);
    font-size: 14px;
  }

  .bn-card {
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .bn-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .bn-title-group {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .bn-label {
    font-size: 11.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--ink-muted);
  }

  .bn-desc {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink-muted);
  }

  .bn-metrics {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
  }

  .bn-pill {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 7px 10px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .bn-pill span {
    font-size: 10.5px;
    color: var(--ink-muted);
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }

  .bn-pill strong {
    font-size: 12px;
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bn-pill em {
    font-style: normal;
  }

  .hot-val {
    color: var(--critical);
  }

  .workspace-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 350px;
    gap: 12px;
    min-width: 0;
    min-height: 0;
    align-items: start;
  }

  .chart-col,
  .findings-col {
    min-width: 0;
    min-height: 0;
  }

  .chart-col {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .bookmarks-card,
  .net-summary-card {
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .bm-head,
  .net-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .bm-head strong,
  .net-head strong {
    font-size: 15px;
    text-transform: uppercase;
  }

  .bm-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .bm-item {
    padding: 9px 11px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .bm-item-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .bm-text {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink);
  }

  .btn-bm-focus {
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--ink);
    border-radius: 4px;
    padding: 3px 9px;
    font-size: 11.5px;
    font-weight: 600;
  }

  .btn-bm-focus:hover {
    border-color: var(--accent);
    color: var(--accent);
  }

  @media (max-width: 1040px) {
    .kpi-strip,
    .kpi-strip.simple,
    .bn-metrics {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .workspace-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
