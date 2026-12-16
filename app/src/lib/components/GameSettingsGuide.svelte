<script lang="ts">
  import type {
    AnnotatedGraphicsSetting,
    GameSettingsGuideResponse,
    SessionSummary,
  } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';
  import { api } from '../ipc';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    gameExe: string;
    gameTitle: string;
    sessions: SessionSummary[];
  }

  let { locale, uiMode, gameExe, gameTitle, sessions }: Props = $props();

  let guide = $state<GameSettingsGuideResponse | null>(null);
  let loading = $state(false);
  let errorMsg = $state<string | null>(null);

  let activeMeasureSettingId = $state<string | null>(null);
  let beforeId = $state('');
  let afterId = $state('');
  let measureNote = $state('');
  let savingMeasure = $state(false);

  async function loadGuide() {
    if (!gameExe) return;
    loading = true;
    errorMsg = null;
    try {
      guide = await api.getGameSettingsGuide(gameExe, gameTitle);
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void gameExe;
    void gameTitle;
    activeMeasureSettingId = null;
    void loadGuide();
  });

  function openMeasureForm(settingId: string) {
    activeMeasureSettingId = settingId;
    if (sessions.length >= 2) {
      afterId = sessions[0].id;
      beforeId = sessions[1].id;
    }
    measureNote = '';
  }

  async function handleSaveMeasurement(settingId: string) {
    if (!beforeId || !afterId || beforeId === afterId || savingMeasure) return;
    savingMeasure = true;
    errorMsg = null;
    try {
      await api.saveSettingAbMeasurement(gameExe, settingId, beforeId, afterId, measureNote);
      activeMeasureSettingId = null;
      await loadGuide();
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    } finally {
      savingMeasure = false;
    }
  }

  async function handleDeleteMeasurement(settingId: string) {
    try {
      await api.deleteSettingAbMeasurement(gameExe, settingId);
      await loadGuide();
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    }
  }

  function impactCls(lvl: string): string {
    if (lvl === 'high') return 'critical';
    if (lvl === 'medium') return 'warn';
    return 'ok';
  }

  function relBadgeCls(rel: string): string {
    if (rel === 'vram_priority') return 'critical';
    if (rel === 'high_impact') return 'ok';
    if (rel === 'low_effect_wrong_bound') return 'warn';
    return '';
  }

  function formatGainRange(s: AnnotatedGraphicsSetting, boundType: string | null): string {
    const pair = boundType === 'cpu_bound' ? s.fps_gain_cpu_bound_pct : s.fps_gain_gpu_bound_pct;
    return `+${pair[0]}% – ${pair[1]}%`;
  }
</script>

<section class="guide-shell">
  {#if loading}
    <div class="guide-loading muted">...</div>
  {:else if errorMsg}
    <div class="guide-err">{errorMsg}</div>
  {:else if guide}
    <div class="guide-header">
      <div class="guide-title-row">
        <strong class="display-font guide-title">{t(locale, 'guide.title')}</strong>
        <span class={`badge ${guide.is_universal_fallback ? '' : 'ok'}`}>
          {guide.is_universal_fallback
            ? t(locale, 'guide.universal_badge')
            : t(locale, 'guide.curated_badge')}
        </span>
        {#if guide.active_bound_type}
          <span class="badge warn">
            {t(locale, `bn.${guide.active_bound_type}`)}
            {#if guide.active_vram_peak_pct != null}
              · VRAM %{guide.active_vram_peak_pct.toFixed(0)}
            {/if}
          </span>
        {/if}
      </div>
      <p class="engine-note">
        {locale === 'tr' ? guide.engine_note_tr : guide.engine_note_en}
      </p>
    </div>

    <div class="settings-cards">
      {#each guide.settings as item (item.id)}
        <article
          class="setting-card"
          class:priority={item.bottleneck_relevance === 'vram_priority' || item.bottleneck_relevance === 'high_impact'}
          class:dimmed={item.bottleneck_relevance === 'low_effect_wrong_bound'}
        >
          <div class="sc-top">
            <div class="sc-title-wrap">
              <h4>{locale === 'tr' ? item.name_tr : item.name_en}</h4>
              <span class={`badge mini ${relBadgeCls(item.bottleneck_relevance)}`}>
                {t(locale, `guide.rel.${item.bottleneck_relevance}`)}
              </span>
            </div>

            <div class="gain-pill mono">
              <span class="gain-lbl">{t(locale, 'guide.expected_gain')}:</span>
              <strong class="ok-txt">{formatGainRange(item, guide.active_bound_type)}</strong>
            </div>
          </div>

          <div class="impact-row mono">
            <span class={`imp-chip ${impactCls(item.cpu_impact)}`}>
              {t(locale, 'guide.cpu_load')}: {t(locale, `guide.impact.${item.cpu_impact}`)}
            </span>
            <span class={`imp-chip ${impactCls(item.gpu_impact)}`}>
              {t(locale, 'guide.gpu_load')}: {t(locale, `guide.impact.${item.gpu_impact}`)}
            </span>
            <span class={`imp-chip ${impactCls(item.vram_impact)}`}>
              {t(locale, 'guide.vram_load')}: {t(locale, `guide.impact.${item.vram_impact}`)}
            </span>
            <span class="imp-chip neutral">
              {t(locale, 'guide.visual_loss')}: {t(locale, `guide.loss.${item.visual_loss}`)}
            </span>
            {#if uiMode === 'detailed'}
              <span class="imp-chip neutral">
                GPU: +{item.fps_gain_gpu_bound_pct[0]}-{item.fps_gain_gpu_bound_pct[1]}% · CPU: +{item.fps_gain_cpu_bound_pct[0]}-{item.fps_gain_cpu_bound_pct[1]}%
              </span>
            {/if}
          </div>

          <div class="rec-line">
            <span class="rec-lbl">{t(locale, 'guide.recommended')}:</span>
            <strong>{locale === 'tr' ? item.recommended_tr : item.recommended_en}</strong>
          </div>

          <p class="sc-note">{locale === 'tr' ? item.note_tr : item.note_en}</p>

          {#if item.bottleneck_advice_tr || item.bottleneck_advice_en}
            <div class="bn-callout">
              {locale === 'tr' ? item.bottleneck_advice_tr : item.bottleneck_advice_en}
            </div>
          {/if}

          <div class="measure-bar">
            {#if item.personal_measurement}
              {@const m = item.personal_measurement}
              <div class="measured-pill mono">
                <span class="badge ok">{t(locale, 'guide.measured_badge')}</span>
                <strong class={m.avg_fps_delta >= 0 ? 'ok-txt' : 'crit-txt'}>
                  {m.avg_fps_delta >= 0 ? '+' : ''}{m.avg_fps_delta.toFixed(1)} FPS
                  ({m.avg_fps_delta_pct >= 0 ? '+' : ''}{m.avg_fps_delta_pct.toFixed(1)}%)
                </strong>
                <span>
                  · %1 Low {m.p99_fps_delta_pct >= 0 ? '+' : ''}{m.p99_fps_delta_pct.toFixed(1)}%
                </span>
                {#if m.note}
                  <span class="muted">· {m.note}</span>
                {/if}
                <button
                  type="button"
                  class="btn-mini-del"
                  title={t(locale, 'guide.measure_delete')}
                  onclick={() => handleDeleteMeasurement(item.id)}
                >×</button>
              </div>
            {:else if activeMeasureSettingId === item.id}
              <div class="measure-form">
                {#if sessions.length < 2}
                  <span class="muted">{t(locale, 'guide.need_two_sessions')}</span>
                  <button
                    type="button"
                    class="btn-subtle"
                    onclick={() => (activeMeasureSettingId = null)}
                  >{t(locale, 'guide.measure_cancel')}</button>
                {:else}
                  <div class="mf-grid">
                    <label>
                      <span>{t(locale, 'guide.measure_before')}</span>
                      <select bind:value={beforeId}>
                        {#each sessions as s (s.id)}
                          <option value={s.id}>
                            {s.avg_fps?.toFixed(0) ?? '?'} FPS · {new Date(s.started_at).toLocaleString()}
                          </option>
                        {/each}
                      </select>
                    </label>
                    <label>
                      <span>{t(locale, 'guide.measure_after')}</span>
                      <select bind:value={afterId}>
                        {#each sessions as s (s.id)}
                          <option value={s.id}>
                            {s.avg_fps?.toFixed(0) ?? '?'} FPS · {new Date(s.started_at).toLocaleString()}
                          </option>
                        {/each}
                      </select>
                    </label>
                    <label>
                      <span>{t(locale, 'guide.measure_note')}</span>
                      <input type="text" bind:value={measureNote} placeholder="Ultra → Orta" />
                    </label>
                  </div>
                  <div class="mf-actions">
                    <button
                      type="button"
                      class="btn-save-mini"
                      disabled={savingMeasure || beforeId === afterId}
                      onclick={() => handleSaveMeasurement(item.id)}
                    >{t(locale, 'guide.measure_save')}</button>
                    <button
                      type="button"
                      class="btn-subtle"
                      onclick={() => (activeMeasureSettingId = null)}
                    >{t(locale, 'guide.measure_cancel')}</button>
                  </div>
                {/if}
              </div>
            {:else}
              <button
                type="button"
                class="btn-bind"
                onclick={() => openMeasureForm(item.id)}
              >
                + {t(locale, 'guide.measure_btn')}
              </button>
            {/if}
          </div>
        </article>
      {/each}
    </div>
  {/if}
</section>

<style>
  .guide-shell {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .guide-header {
    padding: 12px 14px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .guide-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .guide-title {
    font-size: 16px;
    text-transform: uppercase;
  }

  .engine-note {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink-muted);
    line-height: 1.45;
  }

  .settings-cards {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .setting-card {
    padding: 12px 14px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .setting-card.priority {
    border-left: 3px solid var(--accent);
  }

  .setting-card.dimmed {
    opacity: 0.85;
  }

  .sc-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .sc-title-wrap {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .sc-title-wrap h4 {
    margin: 0;
    font-size: 14.5px;
    font-weight: 700;
    color: var(--ink);
  }

  .badge.mini {
    font-size: 10px;
    padding: 1px 6px;
  }

  .gain-pill {
    font-size: 12px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 3px 8px;
  }

  .gain-lbl {
    color: var(--ink-muted);
  }

  .ok-txt {
    color: var(--ok);
  }

  .crit-txt {
    color: var(--critical);
  }

  .impact-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11px;
  }

  .imp-chip {
    padding: 2px 7px;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: var(--surface-1);
    font-weight: 600;
  }

  .imp-chip.critical {
    border-color: var(--critical);
    background: var(--critical-dim);
    color: var(--critical);
  }

  .imp-chip.warn {
    border-color: var(--accent);
    background: var(--accent-dim);
    color: var(--accent);
  }

  .imp-chip.ok {
    border-color: var(--ok);
    background: var(--ok-dim);
    color: var(--ok);
  }

  .imp-chip.neutral {
    color: var(--ink-muted);
  }

  .rec-line {
    font-size: 12.5px;
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .rec-lbl {
    color: var(--ink-muted);
  }

  .sc-note {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink-muted);
    line-height: 1.4;
  }

  .bn-callout {
    padding: 7px 10px;
    border-radius: 4px;
    background: var(--accent-dim);
    border-left: 3px solid var(--accent);
    font-size: 12px;
    color: var(--ink);
    font-weight: 500;
  }

  .measure-bar {
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .measured-pill {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 12px;
  }

  .btn-bind,
  .btn-subtle {
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ink);
  }

  .btn-bind:hover {
    border-color: var(--accent);
    color: var(--accent);
  }

  .measure-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .mf-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
  }

  .mf-grid label {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .mf-grid select,
  .mf-grid input {
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 8px;
    font-size: 12px;
    color: var(--ink);
  }

  .mf-actions {
    display: flex;
    gap: 8px;
  }

  .btn-save-mini {
    background: var(--accent);
    border: 1px solid var(--accent);
    color: var(--accent-ink);
    border-radius: 4px;
    padding: 4px 12px;
    font-size: 12px;
    font-weight: 600;
  }

  .btn-mini-del {
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--ink-muted);
    padding: 1px 6px;
    font-size: 12px;
  }

  .btn-mini-del:hover {
    border-color: var(--critical);
    color: var(--critical);
  }

  .muted {
    color: var(--ink-muted);
    font-size: 12px;
  }

  .guide-err {
    padding: 10px 12px;
    border: 1px solid var(--critical);
    background: var(--critical-dim);
    border-radius: 5px;
    font-size: 12.5px;
  }

  @media (max-width: 900px) {
    .mf-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
