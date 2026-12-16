<script lang="ts">
  import type { Finding } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    findings: Finding[];
    selectedFindingId: number | null;
    onSelectFinding: (f: Finding) => void;
    onOpenGameSettings?: () => void;
  }

  let {
    locale,
    uiMode,
    findings,
    selectedFindingId,
    onSelectFinding,
    onOpenGameSettings,
  }: Props = $props();

  const SETTINGS_RELEVANT_RULES = new Set([
    'VRAM_OVERCOMMIT',
    'GPU_THERMAL_THROTTLE',
    'CPU_THERMAL_THROTTLE',
    'CPU_BOUND_UNCAPPED',
    'SEVERE_FREEZE_SPIKES',
    'SHADER_PSO_COMPILE',
    'WRONG_GPU_IGPU',
  ]);

  function sevBadgeClass(sev: string): string {
    if (sev === 'critical') return 'critical';
    if (sev === 'warning') return 'warn';
    return 'ok';
  }

  function sevLabel(sev: string): string {
    if (uiMode === 'detailed') return sev;
    return t(locale, `sev.${sev}`);
  }

  function whyKeyFromTitle(titleKey: string): string {
    return titleKey.replace(/\.title$/, '.why');
  }
</script>

<aside class="findings-panel panel">
  <div class="findings-header">
    <h2 class="display-font">
      {uiMode === 'simple' ? t(locale, 'findings.title_simple') : t(locale, 'findings.title')}
    </h2>
    <span class="mono count-pill">{findings.length}</span>
  </div>

  {#if findings.length === 0}
    <div class="empty-card">
      <span class="badge ok">{t(locale, 'findings.empty_title')}</span>
      <p>
        {uiMode === 'simple'
          ? t(locale, 'findings.empty_desc_simple')
          : t(locale, 'findings.empty_desc')}
      </p>
    </div>
  {:else}
    <div class="findings-list">
      {#each findings as f (f.id)}
        {@const active = selectedFindingId === f.id}
        <article class="finding-card" class:active>
          <div class="finding-top">
            <span class={`badge ${sevBadgeClass(f.severity)}`}>{sevLabel(f.severity)}</span>
            {#if uiMode === 'detailed'}
              <span class="mono meta-text">
                {t(locale, 'findings.confidence')}: {t(locale, `conf.${f.confidence}`)}
                {#if f.lift_score != null}
                  · Lift {f.lift_score.toFixed(1)}×
                {/if}
              </span>
            {/if}
          </div>

          <h3 class="finding-title">{t(locale, f.title_key, f.params)}</h3>

          {#if uiMode === 'simple'}
            <div class="finding-block">
              <span class="block-label">{t(locale, 'findings.why')}</span>
              <p>{t(locale, whyKeyFromTitle(f.title_key), f.params)}</p>
            </div>

            <div class="remedy-box">
              <span class="block-label accent-label">{t(locale, 'findings.remedy_simple')}</span>
              <p>{t(locale, f.remedy_key, f.params)}</p>
            </div>
          {:else}
            <div class="finding-block">
              <span class="block-label">{t(locale, 'findings.why')}</span>
              <p>{t(locale, whyKeyFromTitle(f.title_key), f.params)}</p>
            </div>

            <div class="finding-block">
              <span class="block-label">{t(locale, 'findings.remedy')}</span>
              <p>{t(locale, f.remedy_key, f.params)}</p>
            </div>
          {/if}

          {#if uiMode === 'detailed' || f.spike_ids.length > 0 || (onOpenGameSettings && SETTINGS_RELEVANT_RULES.has(f.rule_id))}
            <div class="finding-footer">
              {#if uiMode === 'detailed'}
                <span class="mono meta-text">
                  {f.affected_spikes} {t(locale, 'findings.spikes')}
                </span>
              {:else}
                <span></span>
              {/if}
              <div class="footer-btns">
                {#if onOpenGameSettings && SETTINGS_RELEVANT_RULES.has(f.rule_id)}
                  <button
                    type="button"
                    class="btn-guide-link"
                    onclick={onOpenGameSettings}
                  >
                    {t(locale, 'finding.open_settings_guide')}
                  </button>
                {/if}
                {#if f.spike_ids.length > 0}
                  <button
                    type="button"
                    class="btn-chart-link"
                    onclick={() => onSelectFinding(f)}
                  >
                    {uiMode === 'simple'
                      ? t(locale, 'findings.see_on_chart_simple')
                      : `${t(locale, 'findings.see_on_chart')} →`}
                  </button>
                {/if}
              </div>
            </div>
          {/if}
        </article>
      {/each}
    </div>
  {/if}
</aside>

<style>
  .findings-panel {
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    min-height: 0;
  }

  .findings-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid var(--border);
    padding-bottom: 8px;
  }

  .findings-header h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
    text-transform: uppercase;
  }

  .count-pill {
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 1px 7px;
    font-size: 12px;
  }

  .empty-card {
    padding: 12px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
  }

  .empty-card p {
    margin: 8px 0 0;
    font-size: 13px;
    color: var(--ink-muted);
  }

  .findings-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
    overflow-y: auto;
    min-height: 0;
  }

  .finding-card {
    padding: 12px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .finding-card.active {
    border-color: var(--accent);
    background: var(--accent-dim);
  }

  .finding-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .meta-text {
    font-size: 11px;
    color: var(--ink-muted);
  }

  .finding-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--ink);
  }

  .finding-block {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .remedy-box {
    background: var(--surface-1);
    border-left: 3px solid var(--accent);
    border-radius: 4px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .remedy-box p {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink);
  }

  .block-label {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--ink-muted);
    font-weight: 600;
  }

  .accent-label {
    color: var(--accent);
  }

  .finding-block p {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink);
  }

  .finding-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 4px;
    border-top: 1px solid var(--border);
  }

  .footer-btns {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-left: auto;
  }

  .btn-guide-link {
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--ink);
    border-radius: 4px;
    padding: 4px 9px;
    font-size: 11.5px;
    font-weight: 600;
  }

  .btn-guide-link:hover {
    border-color: var(--accent);
    color: var(--accent);
  }

  .btn-chart-link {
    background: var(--accent-dim);
    border: 1px solid var(--accent);
    color: var(--accent);
    border-radius: 4px;
    padding: 4px 10px;
    font-size: 12px;
    font-weight: 600;
  }

  .btn-chart-link:hover {
    background: var(--accent);
    color: var(--accent-ink);
  }
</style>
