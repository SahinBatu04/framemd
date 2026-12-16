<script lang="ts">
  import type { AppSettings, ServiceStatus } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';
  import {
    COLOR_PALETTES,
    applyTheme,
    normalizePalette,
    normalizeThemeMode,
    type ColorPaletteId,
    type ThemeMode,
  } from '../theme';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    settings: AppSettings;
    serviceStatus: ServiceStatus | null;
    onSave: (next: AppSettings) => Promise<void>;
    onToggleWatcher: (enable: boolean) => Promise<void>;
    onToggleStartup: (enable: boolean) => Promise<void>;
  }

  let {
    locale,
    uiMode,
    settings,
    serviceStatus,
    onSave,
    onToggleWatcher,
    onToggleStartup,
  }: Props = $props();

  let language = $state('tr');
  let selectedUiMode = $state('simple');
  let toastSensitivity = $state('critical_only');
  let excludedRaw = $state('');
  let retentionDays = $state(90);
  let themeMode = $state<ThemeMode>('dark');
  let colorPalette = $state<ColorPaletteId>('pitwall_amber');
  let networkProbeEnabled = $state(true);
  let networkProbeHost = $state('1.1.1.1');
  let bookmarkSoundEnabled = $state(true);
  let savedFlag = $state(false);
  let watcherBusy = $state(false);

  $effect(() => {
    language = settings.language;
    selectedUiMode = settings.ui_mode || 'simple';
    toastSensitivity = settings.toast_sensitivity;
    excludedRaw = settings.excluded_processes.join(', ');
    retentionDays = settings.retention_days;
    themeMode = normalizeThemeMode(settings.theme_mode);
    colorPalette = normalizePalette(settings.color_palette);
    networkProbeEnabled = settings.network_probe_enabled ?? true;
    networkProbeHost = settings.network_probe_host || '1.1.1.1';
    bookmarkSoundEnabled = settings.bookmark_sound_enabled ?? true;
  });

  function buildPayload(): AppSettings {
    return {
      language,
      ui_mode: selectedUiMode,
      toast_sensitivity: toastSensitivity,
      excluded_processes: excludedRaw
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean),
      retention_days: Number(retentionDays) || 90,
      theme_mode: themeMode,
      color_palette: colorPalette,
      network_probe_enabled: networkProbeEnabled,
      network_probe_host: networkProbeHost.trim() || '1.1.1.1',
      bookmark_sound_enabled: bookmarkSoundEnabled,
    };
  }

  async function submitForm(e: SubmitEvent) {
    e.preventDefault();
    await onSave(buildPayload());
    savedFlag = true;
    setTimeout(() => (savedFlag = false), 2000);
  }

  async function pickThemeImmediate(nextMode: ThemeMode) {
    themeMode = nextMode;
    applyTheme(themeMode, colorPalette);
    await onSave(buildPayload());
  }

  async function pickPaletteImmediate(nextPalette: ColorPaletteId) {
    colorPalette = nextPalette;
    applyTheme(themeMode, colorPalette);
    await onSave(buildPayload());
  }

  async function handleWatcherClick() {
    if (!serviceStatus || watcherBusy) return;
    watcherBusy = true;
    try {
      await onToggleWatcher(!serviceStatus.watcher_running);
    } finally {
      watcherBusy = false;
    }
  }
</script>

<section class="settings-grid">
  <div class="left-stack">
    <div class="panel settings-card">
      <h2 class="display-font">{t(locale, 'settings.appearance')}</h2>

      <div class="field">
        <span>{t(locale, 'settings.theme_mode')}</span>
        <div class="theme-mode-row">
          <button
            type="button"
            class="mode-pill"
            class:active={themeMode === 'dark'}
            onclick={() => pickThemeImmediate('dark')}
          >
            ☾ {t(locale, 'settings.theme.dark')}
          </button>
          <button
            type="button"
            class="mode-pill"
            class:active={themeMode === 'light'}
            onclick={() => pickThemeImmediate('light')}
          >
            ☀ {t(locale, 'settings.theme.light')}
          </button>
        </div>
      </div>

      <div class="field">
        <span>{t(locale, 'settings.palette')}</span>
        <div class="palette-grid">
          {#each COLOR_PALETTES as pal}
            <button
              type="button"
              class="palette-chip"
              class:active={colorPalette === pal.id}
              onclick={() => pickPaletteImmediate(pal.id)}
            >
              <span
                class="swatch"
                style:background={themeMode === 'dark' ? pal.swatchDark : pal.swatchLight}
              ></span>
              <span class="pal-name">{locale === 'tr' ? pal.name_tr : pal.name_en}</span>
            </button>
          {/each}
        </div>
      </div>
    </div>

    <form class="panel settings-card" onsubmit={submitForm}>
      <h2 class="display-font">{t(locale, 'settings.title')}</h2>

      <label class="field">
        <span>{t(locale, 'settings.ui_mode')}</span>
        <select bind:value={selectedUiMode}>
          <option value="simple">{t(locale, 'settings.ui_mode.simple')}</option>
          <option value="detailed">{t(locale, 'settings.ui_mode.detailed')}</option>
        </select>
      </label>

      <label class="field">
        <span>{t(locale, 'settings.language')}</span>
        <select bind:value={language}>
          <option value="tr">Türkçe</option>
          <option value="en">English</option>
        </select>
      </label>

      <label class="field">
        <span>{t(locale, 'settings.toast')}</span>
        <select bind:value={toastSensitivity}>
          <option value="critical_only">{t(locale, 'settings.toast.critical_only')}</option>
          <option value="balanced">{t(locale, 'settings.toast.balanced')}</option>
          <option value="all">{t(locale, 'settings.toast.all')}</option>
        </select>
      </label>

      <div class="sub-divider">
        <strong class="display-font sub-title">{t(locale, 'settings.network_section')}</strong>
        <p class="desc">{t(locale, 'settings.net_probe_desc')}</p>

        <label class="startup-check">
          <input type="checkbox" bind:checked={networkProbeEnabled} />
          <span>{t(locale, 'settings.net_probe_enable')}</span>
        </label>

        {#if networkProbeEnabled}
          <label class="field">
            <span>{t(locale, 'settings.net_probe_host')}</span>
            <input type="text" class="mono" bind:value={networkProbeHost} placeholder="1.1.1.1" />
          </label>
        {/if}

        <label class="startup-check">
          <input type="checkbox" bind:checked={bookmarkSoundEnabled} />
          <span>{t(locale, 'settings.bookmark_sound')}</span>
        </label>
      </div>

      {#if uiMode === 'detailed'}
        <label class="field">
          <span>{t(locale, 'settings.excluded')}</span>
          <input type="text" bind:value={excludedRaw} />
        </label>

        <label class="field">
          <span>{t(locale, 'settings.retention')}</span>
          <input type="number" min="7" max="365" bind:value={retentionDays} />
        </label>
      {/if}

      <div class="actions">
        <button type="submit" class="btn-save">{t(locale, 'action.save')}</button>
        {#if savedFlag}
          <span class="badge ok">{t(locale, 'action.saved')}</span>
        {/if}
      </div>
    </form>
  </div>

  <div class="right-stack">
    <div class="panel settings-card">
      <h2 class="display-font">{t(locale, 'settings.service_title')}</h2>
      <p class="desc">{t(locale, 'settings.watcher_desc')}</p>

      {#if serviceStatus}
        <div class="watcher-row">
          <span class={`badge ${serviceStatus.watcher_running ? 'ok' : ''}`}>
            {serviceStatus.watcher_running
              ? t(locale, 'home.watcher_on')
              : t(locale, 'home.watcher_off')}
          </span>
          {#if serviceStatus.active_session}
            <span class="badge warn">
              {t(locale, 'settings.watcher_recording_now')}: {serviceStatus.active_session}
            </span>
          {/if}
          <button
            type="button"
            class="btn-secondary"
            disabled={watcherBusy}
            onclick={handleWatcherClick}
          >
            {serviceStatus.watcher_running
              ? t(locale, 'settings.stop_watcher')
              : t(locale, 'settings.start_watcher')}
          </button>
        </div>

        <label class="startup-check">
          <input
            type="checkbox"
            checked={serviceStatus.startup_enabled}
            onchange={(e) => onToggleStartup((e.currentTarget as HTMLInputElement).checked)}
          />
          <span>{t(locale, 'settings.startup')}</span>
        </label>
      {/if}
    </div>

    <div class="panel settings-card">
      <h2 class="display-font">{t(locale, 'settings.storage')}</h2>
      {#if serviceStatus}
        <div class="info-rows mono">
          <div>
            <span>Version</span>
            <strong>v{serviceStatus.version}</strong>
          </div>
          <div>
            <span>Library / Sessions</span>
            <strong>{serviceStatus.tracked_game_count} games · {serviceStatus.session_count} sessions</strong>
          </div>
          <div>
            <span>DB Size</span>
            <strong>{(serviceStatus.db_size_bytes / 1024).toFixed(1)} KB</strong>
          </div>
          {#if uiMode === 'detailed'}
            <div>
              <span>Mode</span>
              <strong>
                {serviceStatus.privilege_level === 'elevated'
                  ? t(locale, 'status.elevated')
                  : t(locale, 'status.limited')}
              </strong>
            </div>
            <div>
              <span>{t(locale, 'settings.presentmon')}</span>
              <strong class={serviceStatus.presentmon_verified ? 'ok-txt' : 'warn-txt'}>
                {serviceStatus.presentmon_verified ? 'Verified (v2.6.0)' : 'Missing / Hash Mismatch'}
              </strong>
            </div>
            <div>
              <span>{t(locale, 'settings.db_path')}</span>
              <strong class="path-val">{serviceStatus.db_path}</strong>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</section>

<style>
  .settings-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
    align-items: start;
  }

  .left-stack,
  .right-stack {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .settings-card {
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .settings-card h2 {
    margin: 0;
    font-size: 17px;
    text-transform: uppercase;
  }

  .sub-divider {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .sub-title {
    font-size: 14px;
    text-transform: uppercase;
    color: var(--ink);
  }

  .theme-mode-row {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .mode-pill {
    padding: 8px 10px;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--surface-0);
    color: var(--ink);
    font-size: 12.5px;
    font-weight: 600;
    text-align: center;
  }

  .mode-pill.active {
    border-color: var(--accent);
    background: var(--accent-dim);
    color: var(--accent);
  }

  .palette-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 7px;
  }

  .palette-chip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--surface-0);
    color: var(--ink);
    font-size: 12px;
    font-weight: 500;
    text-align: left;
  }

  .palette-chip:hover {
    border-color: var(--accent);
  }

  .palette-chip.active {
    border-color: var(--accent);
    background: var(--accent-dim);
    font-weight: 700;
  }

  .swatch {
    width: 15px;
    height: 15px;
    border-radius: 3px;
    flex-shrink: 0;
    border: 1px solid rgba(128, 128, 128, 0.35);
  }

  .pal-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .desc {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink-muted);
  }

  .watcher-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .startup-check {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    cursor: pointer;
  }

  .startup-check input {
    accent-color: var(--accent);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 13px;
  }

  .field span {
    color: var(--ink-muted);
    font-weight: 500;
  }

  .field input,
  .field select {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 8px 10px;
    font-size: 13px;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .btn-save {
    background: var(--accent);
    border: 1px solid var(--accent);
    color: var(--accent-ink);
    border-radius: 5px;
    padding: 7px 14px;
    font-weight: 600;
  }

  .btn-secondary {
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 6px 12px;
    font-size: 12.5px;
    font-weight: 600;
  }

  .info-rows {
    display: flex;
    flex-direction: column;
    gap: 7px;
    font-size: 12px;
  }

  .info-rows > div {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 5px 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .info-rows span {
    color: var(--ink-muted);
  }

  .path-val {
    text-align: right;
    word-break: break-all;
  }

  .ok-txt {
    color: var(--ok);
  }

  .warn-txt {
    color: var(--accent);
  }

  @media (max-width: 900px) {
    .settings-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
