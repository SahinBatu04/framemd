<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api } from './lib/ipc';
  import { t, type Locale, type UiMode } from './lib/i18n';
  import { applyTheme, normalizePalette, normalizeThemeMode } from './lib/theme';
  import type {
    AppSettings,
    CaptureStatus,
    GamePerformanceStats,
    HardwareProfile,
    LiveTelemetrySnapshot,
    RunningAppCandidate,
    ServiceStatus,
    SessionReport,
    SessionSummary,
    SystemHealthReport,
    TrackedGame,
  } from './lib/types';
  import LiveDashboardView from './lib/views/LiveDashboardView.svelte';
  import GamesView from './lib/views/GamesView.svelte';
  import SessionReportView from './lib/views/SessionReportView.svelte';
  import SystemHealthView from './lib/views/SystemHealthView.svelte';
  import SettingsView from './lib/views/SettingsView.svelte';

  type TabId = 'home' | 'games' | 'report' | 'hardware' | 'settings';

  let activeTab = $state<TabId>('home');
  let settings = $state<AppSettings>({
    language: 'tr',
    ui_mode: 'simple',
    toast_sensitivity: 'critical_only',
    excluded_processes: ['dwm.exe', 'explorer.exe'],
    retention_days: 90,
    theme_mode: 'dark',
    color_palette: 'pitwall_amber',
    network_probe_enabled: true,
    network_probe_host: '1.1.1.1',
    bookmark_sound_enabled: true,
  });
  let locale = $derived<Locale>(settings.language === 'tr' ? 'tr' : 'en');
  let uiMode = $derived<UiMode>(settings.ui_mode === 'detailed' ? 'detailed' : 'simple');
  let themeMode = $derived(normalizeThemeMode(settings.theme_mode));
  let colorPalette = $derived(normalizePalette(settings.color_palette));

  let gamesSubTab = $state<'stats' | 'settings'>('stats');
  let compareRequest = $state<{ beforeId: string; afterId: string; seq: number } | null>(null);

  $effect(() => {
    applyTheme(themeMode, colorPalette);
  });

  let liveSnapshot = $state<LiveTelemetrySnapshot | null>(null);
  let liveHistory = $state<LiveTelemetrySnapshot[]>([]);
  let serviceStatus = $state<ServiceStatus | null>(null);
  let sessions = $state<SessionSummary[]>([]);
  let activeReport = $state<SessionReport | null>(null);
  let healthReport = $state<SystemHealthReport | null>(null);
  let hwProfile = $state<HardwareProfile | null>(null);

  let games = $state<TrackedGame[]>([]);
  let selectedGameId = $state<string | null>(null);
  let selectedGameStats = $state<GamePerformanceStats | null>(null);
  let runningApps = $state<RunningAppCandidate[]>([]);

  let stressActive = $state(false);
  let recording = $state(false);
  let selectedDurationSec = $state<number | null>(null);
  let captureStatus = $state<CaptureStatus | null>(null);
  let wasCaptureActive = false;
  let lastSeenCompletedId: string | null = null;
  let scanning = $state(false);
  let discovering = $state(false);
  let errorBanner = $state<string | null>(null);

  let liveTimer: ReturnType<typeof setInterval> | null = null;

  function fmtElapsed(ms: number): string {
    const s = Math.max(0, Math.floor(ms / 1000));
    const m = Math.floor(s / 60);
    return `${String(m).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
  }

  async function onCaptureFinished(completedId: string | null, errMsg: string | null) {
    recording = false;
    if (errMsg) {
      errorBanner = errMsg;
      return;
    }
    if (completedId && completedId !== lastSeenCompletedId) {
      lastSeenCompletedId = completedId;
      stressActive = false;
      const [list, st, rep] = await Promise.all([
        api.listSessions(),
        api.getServiceStatus(),
        api.getSessionReport(completedId),
      ]);
      sessions = list;
      serviceStatus = st;
      if (rep) {
        activeReport = rep;
        activeTab = 'report';
      }
      if (selectedGameId) {
        selectedGameStats = await api.getGameStats(selectedGameId);
      }
    }
  }

  async function pollLive() {
    try {
      const [snap, cap] = await Promise.all([api.getLiveSnapshot(), api.getCaptureStatus()]);
      liveSnapshot = snap;
      liveHistory = [...liveHistory.slice(-39), snap];
      captureStatus = cap;
      recording = cap.active;

      if (wasCaptureActive && !cap.active) {
        await onCaptureFinished(cap.last_completed_session_id, cap.last_error);
      }
      wasCaptureActive = cap.active;
    } catch {
      // Ignore transient poll errors if window is closing
    }
  }

  async function refreshAll() {
    try {
      errorBanner = null;
      const [st, cfg, list, health, hw, gList, snap] = await Promise.all([
        api.getServiceStatus(),
        api.getSettings(),
        api.listSessions(),
        api.runHealthAudit(),
        api.getHardwareProfile(),
        api.listGames(),
        api.getLiveSnapshot(),
      ]);
      serviceStatus = st;
      settings = {
        ...cfg,
        ui_mode: cfg.ui_mode || 'simple',
        theme_mode: normalizeThemeMode(cfg.theme_mode),
        color_palette: normalizePalette(cfg.color_palette),
        network_probe_enabled: cfg.network_probe_enabled ?? true,
        network_probe_host: cfg.network_probe_host || '1.1.1.1',
        bookmark_sound_enabled: cfg.bookmark_sound_enabled ?? true,
      };
      applyTheme(settings.theme_mode, settings.color_palette);
      sessions = list;
      healthReport = health;
      hwProfile = hw;
      games = gList;
      liveSnapshot = snap;
      liveHistory = [snap];

      if (!stressActive && list.length > 0 && !activeReport) {
        activeReport = await api.getSessionReport(list[0].id);
      }
      if (gList.length > 0 && !selectedGameId) {
        await selectGame(gList[0].id);
      }
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
    }
  }

  async function selectGame(id: string) {
    selectedGameId = id;
    selectedGameStats = await api.getGameStats(id);
  }

  async function openSession(id: string) {
    stressActive = false;
    activeReport = await api.getSessionReport(id);
    activeTab = 'report';
  }

  async function handleCompareTwoSessions(beforeId: string, afterId: string) {
    stressActive = false;
    activeReport = await api.getSessionReport(afterId);
    compareRequest = { beforeId, afterId, seq: Date.now() };
    activeTab = 'report';
  }

  async function handleJumpToGameSettings(exeName: string) {
    const match = games.find((g) => g.exe_name.toLowerCase() === exeName.toLowerCase());
    if (match) {
      await selectGame(match.id);
    }
    gamesSubTab = 'settings';
    activeTab = 'games';
  }

  async function handleAddManualBookmark() {
    try {
      const count = await api.addCaptureBookmark();
      if (captureStatus) {
        captureStatus = { ...captureStatus, bookmark_count: count };
      }
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
    }
  }

  async function handleStartCapture(targetExe?: string) {
    if (recording) return;
    errorBanner = null;
    try {
      const st = await api.startCapture(selectedDurationSec, targetExe);
      captureStatus = st;
      recording = st.active;
      wasCaptureActive = st.active;
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
    }
  }

  async function handleStopCapture() {
    errorBanner = null;
    try {
      const rep = await api.stopCapture();
      const cap = await api.getCaptureStatus();
      captureStatus = cap;
      recording = false;
      wasCaptureActive = false;
      if (rep) {
        lastSeenCompletedId = rep.session.id;
        stressActive = false;
        activeReport = rep;
        sessions = await api.listSessions();
        serviceStatus = await api.getServiceStatus();
        if (selectedGameId) {
          selectedGameStats = await api.getGameStats(selectedGameId);
        }
        activeTab = 'report';
      } else if (cap.last_error) {
        errorBanner = cap.last_error;
      }
    } catch (err) {
      recording = false;
      wasCaptureActive = false;
      errorBanner = err instanceof Error ? err.message : String(err);
    }
  }

  async function handleDeleteSession(sessionId: string) {
    errorBanner = null;
    try {
      await api.deleteSession(sessionId);
      sessions = await api.listSessions();
      serviceStatus = await api.getServiceStatus();
      if (activeReport?.session.id === sessionId) {
        activeReport = sessions.length > 0 ? await api.getSessionReport(sessions[0].id) : null;
      }
      if (selectedGameId) {
        selectedGameStats = await api.getGameStats(selectedGameId);
      }
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
    }
  }

  async function handleAddExeDialog() {
    errorBanner = null;
    try {
      const added = await api.pickAndAddGame();
      if (added) {
        games = await api.listGames();
        await selectGame(added.id);
        serviceStatus = await api.getServiceStatus();
      }
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
    }
  }

  async function handleScanFolder() {
    discovering = true;
    errorBanner = null;
    try {
      const list = await api.scanGameFolder();
      if (list) {
        games = list;
        if (games.length > 0 && !selectedGameId) {
          await selectGame(games[0].id);
        }
        serviceStatus = await api.getServiceStatus();
      }
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
    } finally {
      discovering = false;
    }
  }

  async function handleDiscoverGames() {
    discovering = true;
    errorBanner = null;
    try {
      games = await api.discoverGames();
      if (games.length > 0 && !selectedGameId) {
        await selectGame(games[0].id);
      }
      serviceStatus = await api.getServiceStatus();
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
    } finally {
      discovering = false;
    }
  }

  async function handleOpenRunningPicker() {
    runningApps = await api.listRunningApps();
  }

  async function handlePickRunningApp(app: RunningAppCandidate) {
    const added = await api.addGameEntry(app.exe_path || app.exe_name, undefined, 'manual');
    games = await api.listGames();
    await selectGame(added.id);
    serviceStatus = await api.getServiceStatus();
  }

  async function handleRemoveGame(id: string) {
    await api.removeGame(id);
    games = await api.listGames();
    if (selectedGameId === id) {
      selectedGameId = games[0]?.id ?? null;
      selectedGameStats = selectedGameId ? await api.getGameStats(selectedGameId) : null;
    }
    serviceStatus = await api.getServiceStatus();
  }

  async function handleToggleStress() {
    if (stressActive) {
      stressActive = false;
      if (sessions.length > 0) {
        activeReport = await api.getSessionReport(sessions[0].id);
      } else {
        activeReport = null;
      }
    } else {
      activeReport = await api.loadStressPreview();
      stressActive = true;
    }
  }

  async function handleRescanHealth() {
    scanning = true;
    try {
      const [h, hw] = await Promise.all([api.runHealthAudit(), api.getHardwareProfile()]);
      healthReport = h;
      hwProfile = hw;
    } finally {
      scanning = false;
    }
  }

  async function handleSaveSettings(next: AppSettings) {
    settings = await api.saveSettings(next);
  }

  async function switchLocale(nextLoc: Locale) {
    settings = await api.saveSettings({ ...settings, language: nextLoc });
  }

  async function switchUiMode(nextMode: UiMode) {
    settings = await api.saveSettings({ ...settings, ui_mode: nextMode });
  }

  async function toggleThemeMode() {
    const next = themeMode === 'dark' ? 'light' : 'dark';
    applyTheme(next, colorPalette);
    settings = await api.saveSettings({ ...settings, theme_mode: next });
  }

  async function handleToggleWatcher(enable: boolean) {
    errorBanner = null;
    try {
      await api.toggleWatcher(enable);
      const [st, snap] = await Promise.all([api.getServiceStatus(), api.getLiveSnapshot()]);
      serviceStatus = st;
      liveSnapshot = snap;
    } catch (err) {
      errorBanner = err instanceof Error ? err.message : String(err);
      serviceStatus = await api.getServiceStatus();
    }
  }

  async function handleToggleStartup(enable: boolean) {
    await api.setStartupEnabled(enable);
    serviceStatus = await api.getServiceStatus();
  }

  onMount(() => {
    refreshAll();
    liveTimer = setInterval(pollLive, 1000);
  });

  onDestroy(() => {
    if (liveTimer) clearInterval(liveTimer);
  });
</script>

<div class="app-shell">
  <header class="topbar">
    <div class="brand">
      <svg width="26" height="26" viewBox="0 0 64 64" fill="none" aria-hidden="true">
        <rect width="64" height="64" rx="10" fill="var(--surface-2)" stroke="var(--border)" stroke-width="3"/>
        <path d="M8 34H20L26 22L32 46L39 16L45 34H56" stroke="var(--accent)" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>
      </svg>
      <div>
        <span class="display-font brand-name">FRAMEMD</span>
        <span class="brand-sub">
          {uiMode === 'simple' ? t(locale, 'app.subtitle_simple') : t(locale, 'app.subtitle')}
        </span>
      </div>
    </div>

    <nav class="nav-tabs" aria-label="Primary">
      <button
        type="button"
        class="nav-btn"
        class:active={activeTab === 'home'}
        onclick={() => (activeTab = 'home')}
      >
        {t(locale, 'nav.home')}
      </button>
      <button
        type="button"
        class="nav-btn"
        class:active={activeTab === 'games'}
        onclick={() => (activeTab = 'games')}
      >
        {t(locale, 'nav.games')}
      </button>
      <button
        type="button"
        class="nav-btn"
        class:active={activeTab === 'report'}
        onclick={() => (activeTab = 'report')}
      >
        {t(locale, 'nav.report')}
      </button>
      <button
        type="button"
        class="nav-btn"
        class:active={activeTab === 'hardware'}
        onclick={() => (activeTab = 'hardware')}
      >
        {t(locale, 'nav.hardware')}
      </button>
      <button
        type="button"
        class="nav-btn"
        class:active={activeTab === 'settings'}
        onclick={() => (activeTab = 'settings')}
      >
        {t(locale, 'nav.settings')}
      </button>
    </nav>

    <div class="top-right">
      <button
        type="button"
        class="theme-toggle-btn"
        onclick={toggleThemeMode}
        title={themeMode === 'dark' ? t(locale, 'theme.toggle_light') : t(locale, 'theme.toggle_dark')}
        aria-label={themeMode === 'dark' ? t(locale, 'theme.toggle_light') : t(locale, 'theme.toggle_dark')}
      >
        {themeMode === 'dark' ? '☀' : '☾'}
      </button>

      <div class="segmented" role="group" aria-label="View Mode">
        <button
          type="button"
          class:active={uiMode === 'simple'}
          onclick={() => switchUiMode('simple')}
        >{t(locale, 'mode.simple')}</button>
        <button
          type="button"
          class:active={uiMode === 'detailed'}
          onclick={() => switchUiMode('detailed')}
        >{t(locale, 'mode.detailed')}</button>
      </div>

      <div class="segmented" role="group" aria-label="Language">
        <button
          type="button"
          class:active={locale === 'tr'}
          onclick={() => switchLocale('tr')}
        >TR</button>
        <button
          type="button"
          class:active={locale === 'en'}
          onclick={() => switchLocale('en')}
        >EN</button>
      </div>
    </div>
  </header>

  {#if errorBanner}
    <div class="error-banner" role="alert">
      <strong>Error:</strong> {errorBanner}
    </div>
  {/if}

  {#if captureStatus?.active}
    <div class="capture-live-bar panel">
      <div class="cap-left">
        <span class="cap-dot"></span>
        <strong class="display-font">
          {captureStatus.source === 'watcher'
            ? t(locale, 'capture.watcher_banner')
            : t(locale, 'capture.live_banner')}
        </strong>
        <span class="mono cap-exe">
          {captureStatus.game_title || captureStatus.detected_exe || captureStatus.target_exe || '...'}
        </span>
        {#if captureStatus.in_warmup}
          <span class="badge warn">{t(locale, 'capture.warmup')}</span>
        {/if}
        <span class="cap-tray-hint">{t(locale, 'capture.tray_safe_hint')}</span>
      </div>
      <div class="cap-metrics mono">
        <span>
          {fmtElapsed(captureStatus.elapsed_ms)}
          {#if captureStatus.duration_limit_sec != null}
            / {fmtElapsed(captureStatus.duration_limit_sec * 1000)}
          {/if}
        </span>
        <span>
          FPS: <strong class="amber">{captureStatus.current_fps != null ? captureStatus.current_fps.toFixed(0) : '—'}</strong>
          (Ort: {captureStatus.avg_fps_so_far != null ? captureStatus.avg_fps_so_far.toFixed(0) : '—'})
        </span>
        <span>{captureStatus.captured_frames} {t(locale, 'capture.frames')}</span>
        <button type="button" class="btn-mark" onclick={handleAddManualBookmark}>
          ⚑ {t(locale, 'bookmark.btn_mark')} ({captureStatus.bookmark_count ?? 0})
        </button>
        <button type="button" class="btn-stop" onclick={handleStopCapture}>
          {t(locale, 'action.stop_capture')}
        </button>
      </div>
    </div>
  {/if}

  <main class="main-content">
    {#if activeTab === 'home'}
      <LiveDashboardView
        {locale}
        {uiMode}
        {themeMode}
        {colorPalette}
        snapshot={liveSnapshot}
        history={liveHistory}
        health={healthReport}
        {recording}
        {selectedDurationSec}
        onChangeDuration={(d) => (selectedDurationSec = d)}
        onStartCapture={() => handleStartCapture()}
        onStopCapture={handleStopCapture}
        onGoGames={() => (activeTab = 'games')}
        onGoReport={() => (activeTab = 'report')}
      />
    {:else if activeTab === 'games'}
      <GamesView
        {locale}
        {uiMode}
        {games}
        {selectedGameId}
        selectedStats={selectedGameStats}
        {runningApps}
        {discovering}
        {recording}
        {selectedDurationSec}
        subTab={gamesSubTab}
        onChangeSubTab={(tab) => (gamesSubTab = tab)}
        onChangeDuration={(d) => (selectedDurationSec = d)}
        onSelectGame={selectGame}
        onAddExeDialog={handleAddExeDialog}
        onScanFolder={handleScanFolder}
        onDiscoverGames={handleDiscoverGames}
        onOpenRunningPicker={handleOpenRunningPicker}
        onPickRunningApp={handlePickRunningApp}
        onRemoveGame={handleRemoveGame}
        onRecordForGame={(exe) => handleStartCapture(exe)}
        onStopCapture={handleStopCapture}
        onDeleteSession={handleDeleteSession}
        onOpenSession={openSession}
        onCompareLastTwo={handleCompareTwoSessions}
      />
    {:else if activeTab === 'report'}
      <SessionReportView
        {locale}
        {uiMode}
        {themeMode}
        {colorPalette}
        report={activeReport}
        {hwProfile}
        {sessions}
        {stressActive}
        {recording}
        {selectedDurationSec}
        {compareRequest}
        onChangeDuration={(d) => (selectedDurationSec = d)}
        onSelectSession={openSession}
        onStartCapture={() => handleStartCapture()}
        onStopCapture={handleStopCapture}
        onDeleteSession={handleDeleteSession}
        onToggleStress={handleToggleStress}
        onRequestDetailedMode={() => switchUiMode('detailed')}
        onOpenGameSettings={handleJumpToGameSettings}
      />
    {:else if activeTab === 'hardware'}
      <SystemHealthView
        {locale}
        {uiMode}
        health={healthReport}
        {hwProfile}
        {scanning}
        onRescan={handleRescanHealth}
      />
    {:else}
      <SettingsView
        {locale}
        {uiMode}
        {settings}
        {serviceStatus}
        onSave={handleSaveSettings}
        onToggleWatcher={handleToggleWatcher}
        onToggleStartup={handleToggleStartup}
      />
    {/if}
  </main>
</div>

<style>
  .app-shell {
    min-height: 100dvh;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 18px;
    background: var(--surface-1);
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .brand-name {
    display: block;
    font-size: 18px;
    font-weight: 700;
    line-height: 1;
    color: var(--ink);
  }

  .brand-sub {
    display: block;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .nav-tabs {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
  }

  .nav-btn {
    background: transparent;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 6px 11px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-muted);
  }

  .nav-btn:hover {
    color: var(--ink);
    background: var(--surface-2);
  }

  .nav-btn.active {
    color: var(--accent);
    background: var(--accent-dim);
    border-color: var(--accent);
  }

  .top-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .segmented {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 5px;
    overflow: hidden;
    background: var(--surface-0);
  }

  .segmented button {
    background: transparent;
    border: none;
    padding: 4px 10px;
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-muted);
  }

  .segmented button:hover {
    color: var(--ink);
  }

  .segmented button.active {
    background: var(--accent);
    color: var(--accent-ink);
  }

  .theme-toggle-btn {
    width: 30px;
    height: 28px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--surface-0);
    color: var(--ink);
    font-size: 14px;
    line-height: 1;
  }

  .theme-toggle-btn:hover {
    border-color: var(--accent);
    color: var(--accent);
  }

  .btn-mark {
    background: var(--surface-1);
    border: 1px solid var(--accent);
    color: var(--accent);
    border-radius: 5px;
    padding: 5px 10px;
    font-size: 12px;
    font-weight: 700;
  }

  .btn-mark:hover {
    background: var(--accent);
    color: var(--accent-ink);
  }

  .error-banner {
    margin: 12px 18px 0;
    padding: 10px 14px;
    border: 1px solid var(--critical);
    background: var(--critical-dim);
    border-radius: 6px;
    color: var(--ink);
    font-size: 13px;
  }

  .capture-live-bar {
    margin: 10px 18px 0;
    padding: 10px 14px;
    border-color: var(--accent);
    background: var(--accent-dim);
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .cap-left,
  .cap-metrics {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 12.5px;
  }

  .cap-dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--critical);
    box-shadow: 0 0 8px var(--critical);
  }

  .cap-exe {
    font-weight: 600;
    color: var(--ink);
  }

  .cap-tray-hint {
    font-size: 11.5px;
    color: var(--ink-muted);
  }

  .amber {
    color: var(--accent);
  }

  .btn-stop {
    background: var(--critical);
    border: 1px solid var(--critical);
    color: #fff;
    border-radius: 5px;
    padding: 5px 12px;
    font-size: 12px;
    font-weight: 700;
  }

  .main-content {
    flex: 1;
    padding: 16px 18px 24px;
    min-width: 0;
    min-height: 0;
    max-width: 1480px;
    width: 100%;
    margin: 0 auto;
  }
</style>
