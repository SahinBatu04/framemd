<script lang="ts">
  import type {
    GamePerformanceStats,
    RunningAppCandidate,
    TrackedGame,
  } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';
  import GameSettingsGuide from '../components/GameSettingsGuide.svelte';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    games: TrackedGame[];
    selectedGameId: string | null;
    selectedStats: GamePerformanceStats | null;
    runningApps: RunningAppCandidate[];
    discovering: boolean;
    recording: boolean;
    selectedDurationSec: number | null;
    subTab?: 'stats' | 'settings';
    onChangeSubTab?: (tab: 'stats' | 'settings') => void;
    onChangeDuration: (sec: number | null) => void;
    onSelectGame: (id: string) => void;
    onAddExeDialog: () => void;
    onScanFolder: () => void;
    onDiscoverGames: () => void;
    onOpenRunningPicker: () => void;
    onPickRunningApp: (app: RunningAppCandidate) => void;
    onRemoveGame: (id: string) => void;
    onRecordForGame: (exeName: string) => void;
    onStopCapture: () => void;
    onDeleteSession: (sessionId: string) => void;
    onOpenSession: (sessionId: string) => void;
    onCompareLastTwo?: (beforeId: string, afterId: string) => void;
  }

  let {
    locale,
    uiMode,
    games,
    selectedGameId,
    selectedStats,
    runningApps,
    discovering,
    recording,
    selectedDurationSec,
    subTab = 'stats',
    onChangeSubTab,
    onChangeDuration,
    onSelectGame,
    onAddExeDialog,
    onScanFolder,
    onDiscoverGames,
    onOpenRunningPicker,
    onPickRunningApp,
    onRemoveGame,
    onRecordForGame,
    onStopCapture,
    onDeleteSession,
    onOpenSession,
    onCompareLastTwo,
  }: Props = $props();

  let showRunningModal = $state(false);
  let searchQuery = $state('');

  let filteredGames = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return games;
    return games.filter(
      (g) =>
        g.display_name.toLowerCase().includes(q) || g.exe_name.toLowerCase().includes(q),
    );
  });

  function gpuPrefLabel(pref: string): { cls: string; text: string } {
    if (pref === 'high_performance') return { cls: 'ok', text: t(locale, 'games.gpu_high') };
    if (pref === 'power_saving') return { cls: 'critical', text: t(locale, 'games.gpu_save') };
    return { cls: '', text: t(locale, 'games.gpu_default') };
  }

  function formatDuration(ms: number): string {
    const s = Math.round(ms / 1000);
    if (s < 60) return `${s}s`;
    const m = Math.floor(s / 60);
    return `${m}m ${s % 60}s`;
  }

  function openRunning() {
    onOpenRunningPicker();
    showRunningModal = true;
  }
</script>

<section class="games-shell">
  <div class="games-toolbar panel">
    <h2 class="display-font">{t(locale, 'games.title')}</h2>
    <div class="toolbar-btns">
      <button type="button" class="btn-primary" onclick={onAddExeDialog}>
        {t(locale, 'games.add_exe')}
      </button>
      <button type="button" class="btn-secondary" disabled={discovering} onclick={onScanFolder}>
        {t(locale, 'games.scan_folder')}
      </button>
      <button type="button" class="btn-secondary" disabled={discovering} onclick={onDiscoverGames}>
        {discovering ? '...' : t(locale, 'games.discover')}
      </button>
      <button type="button" class="btn-secondary" onclick={openRunning}>
        {t(locale, 'games.from_running')}
      </button>
    </div>
  </div>

  {#if games.length === 0}
    <div class="panel empty-games">
      <p>{t(locale, 'games.empty')}</p>
    </div>
  {:else}
    <div class="games-layout">
      <div class="games-list panel">
        <input
          type="search"
          class="game-search"
          placeholder={t(locale, 'games.search_placeholder')}
          bind:value={searchQuery}
        />
        {#each filteredGames as g (g.id)}
          {@const active = g.id === selectedGameId}
          {@const pref = gpuPrefLabel(g.gpu_preference)}
          <button
            type="button"
            class="game-item"
            class:active
            onclick={() => onSelectGame(g.id)}
          >
            <div class="game-icon-box">
              {#if g.icon_data_url}
                <img src={g.icon_data_url} alt="" width="28" height="28" />
              {:else}
                <span class="mono fallback-glyph">{g.display_name.slice(0, 2).toUpperCase()}</span>
              {/if}
            </div>
            <div class="game-meta">
              <strong>{g.display_name}</strong>
              <span class="mono muted">{g.exe_name}</span>
              <span class={`badge mini ${pref.cls}`}>{pref.text}</span>
            </div>
          </button>
        {/each}
      </div>

      <div class="game-detail panel">
        {#if selectedStats}
          {@const g = selectedStats.game}
          {@const pref = gpuPrefLabel(g.gpu_preference)}
          <div class="detail-header">
            <div class="detail-title-row">
              {#if g.icon_data_url}
                <img src={g.icon_data_url} alt="" width="36" height="36" />
              {/if}
              <div>
                <h3 class="display-font">{g.display_name}</h3>
                <div class="mono muted">{g.exe_path || g.exe_name}</div>
              </div>
              <span class={`badge ${pref.cls}`}>{pref.text}</span>
            </div>
            <div class="detail-actions">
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
                <button
                  type="button"
                  class="btn-primary"
                  onclick={() => onRecordForGame(g.exe_name)}
                >
                  {t(locale, 'games.record_now')}
                </button>
              {/if}
              {#if selectedStats.sessions.length >= 2 && onCompareLastTwo}
                <button
                  type="button"
                  class="btn-secondary"
                  onclick={() =>
                    onCompareLastTwo(
                      selectedStats.sessions[1].id,
                      selectedStats.sessions[0].id,
                    )}
                >
                  ⇄ {t(locale, 'games.compare_last_two')}
                </button>
              {/if}
              <button type="button" class="btn-danger" onclick={() => onRemoveGame(g.id)}>
                {t(locale, 'games.remove')}
              </button>
            </div>
          </div>

          <div class="subtab-bar" role="tablist">
            <button
              type="button"
              role="tab"
              class="subtab-btn"
              class:active={subTab === 'stats'}
              aria-selected={subTab === 'stats'}
              onclick={() => onChangeSubTab?.('stats')}
            >
              {t(locale, 'games.tab_stats')}
            </button>
            <button
              type="button"
              role="tab"
              class="subtab-btn"
              class:active={subTab === 'settings'}
              aria-selected={subTab === 'settings'}
              onclick={() => onChangeSubTab?.('settings')}
            >
              {t(locale, 'games.tab_settings')}
            </button>
          </div>

          {#if subTab === 'settings'}
            <GameSettingsGuide
              {locale}
              {uiMode}
              gameExe={g.exe_name}
              gameTitle={g.display_name}
              sessions={selectedStats.sessions}
            />
          {:else}
          <div class="stats-grid">
            <div class="stat-box">
              <span>{t(locale, 'games.sessions')}</span>
              <strong class="mono">{selectedStats.session_count}</strong>
            </div>
            <div class="stat-box">
              <span>{t(locale, 'games.avg_fps')}</span>
              <strong class="mono amber">
                {selectedStats.avg_fps != null ? `${selectedStats.avg_fps.toFixed(1)}` : '—'}
              </strong>
            </div>
            <div class="stat-box">
              <span>{t(locale, 'games.best_fps')}</span>
              <strong class="mono ok">
                {selectedStats.best_fps != null ? `${selectedStats.best_fps.toFixed(1)}` : '—'}
              </strong>
            </div>
            <div class="stat-box">
              <span>{t(locale, 'games.low1_fps')}</span>
              <strong class="mono">
                {selectedStats.avg_p99_fps != null ? `${selectedStats.avg_p99_fps.toFixed(1)}` : '—'}
              </strong>
            </div>
            <div class="stat-box">
              <span>{t(locale, 'games.stutters')}</span>
              <strong class="mono">{selectedStats.total_stutters}</strong>
            </div>
            <div class="stat-box">
              <span>{t(locale, 'games.play_time')}</span>
              <strong class="mono">{formatDuration(selectedStats.total_duration_ms)}</strong>
            </div>
          </div>

          {#if selectedStats.sessions.length === 0}
            <div class="no-sess">{t(locale, 'games.no_sessions_yet')}</div>
          {:else}
            {#if selectedStats.sessions.length >= 2}
              <div class="trend-card">
                <span class="trend-title">{t(locale, 'games.trend')}</span>
                <div class="trend-bars">
                  {#each [...selectedStats.sessions].reverse().slice(-12) as sess (sess.id)}
                    {@const fps = sess.avg_fps ?? 0}
                    <button
                      type="button"
                      class="trend-col"
                      title={`${fps.toFixed(1)} FPS`}
                      onclick={() => onOpenSession(sess.id)}
                    >
                      <span class="mono trend-val">{fps.toFixed(0)}</span>
                      <div class="trend-bar-bg">
                        <div class="trend-bar-fill" style="height: {Math.min(100, Math.max(8, (fps / 200) * 100))}%"></div>
                      </div>
                    </button>
                  {/each}
                </div>
              </div>
            {/if}

            <div class="sessions-mini-table">
              <table>
                <thead>
                  <tr>
                    <th>GPU</th>
                    <th>{t(locale, 'games.avg_fps')}</th>
                    <th>{t(locale, 'games.low1_fps')}</th>
                    <th>{t(locale, 'games.stutters')}</th>
                    {#if uiMode === 'detailed'}
                      <th>Self CPU / RAM</th>
                    {/if}
                    <th>{t(locale, 'games.play_time')}</th>
                    <th></th>
                  </tr>
                </thead>
                <tbody>
                  {#each selectedStats.sessions as s (s.id)}
                    <tr onclick={() => onOpenSession(s.id)}>
                      <td>{s.gpu_name || '—'}</td>
                      <td class="mono amber">{s.avg_fps != null ? s.avg_fps.toFixed(1) : '—'}</td>
                      <td class="mono">{s.p99_fps != null ? s.p99_fps.toFixed(1) : '—'}</td>
                      <td class="mono">{s.stutter_count}</td>
                      {#if uiMode === 'detailed'}
                        <td class="mono muted">
                          {s.self_cpu_pct?.toFixed(2) ?? '—'}% / {s.self_ram_mb?.toFixed(1) ?? '—'} MB
                        </td>
                      {/if}
                      <td class="mono">{formatDuration(s.duration_ms ?? 0)}</td>
                      <td>
                        <button
                          type="button"
                          class="btn-mini-del"
                          title={t(locale, 'action.delete_session')}
                          onclick={(e) => {
                            e.stopPropagation();
                            onDeleteSession(s.id);
                          }}
                        >×</button>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
          {/if}
        {/if}
      </div>
    </div>
  {/if}

  {#if showRunningModal}
    <div class="modal-backdrop" role="dialog" aria-modal="true" aria-label={t(locale, 'games.running_modal_title')}>
      <div class="modal-card panel">
        <div class="modal-head">
          <h3 class="display-font">{t(locale, 'games.running_modal_title')}</h3>
          <button type="button" class="btn-secondary" onclick={() => (showRunningModal = false)}>
            {t(locale, 'games.close')}
          </button>
        </div>
        <div class="running-list">
          {#each runningApps as app (app.pid)}
            <button
              type="button"
              class="running-row"
              onclick={() => {
                onPickRunningApp(app);
                showRunningModal = false;
              }}
            >
              <div>
                <strong>{app.exe_name}</strong>
                <div class="mono muted">{app.exe_path || `PID ${app.pid}`}</div>
              </div>
              <span class="mono">{app.ram_mb.toFixed(0)} MB</span>
            </button>
          {/each}
        </div>
      </div>
    </div>
  {/if}
</section>

<style>
  .games-shell {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .games-toolbar {
    padding: 12px 16px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .games-toolbar h2 {
    margin: 0;
    font-size: 18px;
    text-transform: uppercase;
  }

  .toolbar-btns {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .btn-primary,
  .btn-secondary,
  .btn-danger {
    border-radius: 5px;
    padding: 7px 12px;
    font-size: 12.5px;
    font-weight: 600;
  }

  .btn-primary {
    background: var(--accent);
    border: 1px solid var(--accent);
    color: var(--accent-ink);
  }

  .game-search {
    width: 100%;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 7px 10px;
    font-size: 12.5px;
    color: var(--ink);
  }

  .subtab-bar {
    display: flex;
    gap: 6px;
    border-bottom: 1px solid var(--border);
    padding-bottom: 8px;
  }

  .subtab-btn {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 6px 12px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-muted);
  }

  .subtab-btn.active {
    background: var(--accent-dim);
    border-color: var(--accent);
    color: var(--accent);
  }

  .btn-secondary {
    background: var(--surface-2);
    border: 1px solid var(--border);
    color: var(--ink);
  }

  .btn-danger {
    background: var(--critical-dim);
    border: 1px solid var(--critical);
    color: var(--ink);
  }

  .dur-select {
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 6px 10px;
    font-size: 12.5px;
    color: var(--ink);
  }

  .btn-mini-del {
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--ink-muted);
    padding: 2px 7px;
    font-size: 13px;
    line-height: 1.1;
  }

  .btn-mini-del:hover {
    border-color: var(--critical);
    color: var(--critical);
  }

  .empty-games {
    padding: 24px;
    color: var(--ink-muted);
  }

  .games-layout {
    display: grid;
    grid-template-columns: 310px minmax(0, 1fr);
    gap: 12px;
    align-items: start;
  }

  .games-list {
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 620px;
    overflow-y: auto;
  }

  .game-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    text-align: left;
  }

  .game-item.active,
  .game-item:hover {
    border-color: var(--accent);
    background: var(--surface-2);
  }

  .game-icon-box {
    width: 34px;
    height: 34px;
    border-radius: 6px;
    background: var(--surface-1);
    border: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .fallback-glyph {
    font-size: 12px;
    color: var(--accent);
    font-weight: 700;
  }

  .game-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .game-meta strong {
    font-size: 13.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .badge.mini {
    font-size: 10px;
    padding: 1px 6px;
    width: fit-content;
  }

  .game-detail {
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .detail-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    border-bottom: 1px solid var(--border);
    padding-bottom: 12px;
  }

  .detail-title-row {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .detail-title-row h3 {
    margin: 0;
    font-size: 20px;
  }

  .detail-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .stats-grid {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 8px;
  }

  .stat-box {
    padding: 10px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .stat-box span {
    font-size: 11px;
    color: var(--ink-muted);
    text-transform: uppercase;
  }

  .stat-box strong {
    font-size: 17px;
  }

  .amber {
    color: var(--accent);
  }

  .ok {
    color: var(--ok);
  }

  .muted {
    font-size: 11.5px;
    color: var(--ink-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 340px;
  }

  .no-sess {
    padding: 16px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    color: var(--ink-muted);
  }

  .trend-card {
    padding: 12px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .trend-title {
    font-size: 11px;
    text-transform: uppercase;
    color: var(--ink-muted);
    font-weight: 600;
  }

  .trend-bars {
    display: flex;
    align-items: flex-end;
    gap: 8px;
    height: 90px;
  }

  .trend-col {
    flex: 1;
    max-width: 44px;
    height: 100%;
    background: transparent;
    border: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: center;
    gap: 4px;
  }

  .trend-val {
    font-size: 10px;
    color: var(--ink-muted);
  }

  .trend-bar-bg {
    width: 100%;
    flex: 1;
    background: var(--surface-1);
    border-radius: 3px;
    display: flex;
    align-items: flex-end;
    overflow: hidden;
  }

  .trend-bar-fill {
    width: 100%;
    background: var(--accent);
  }

  .sessions-mini-table {
    overflow-x: auto;
  }

  .sessions-mini-table table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  .sessions-mini-table th {
    text-align: left;
    font-size: 11px;
    text-transform: uppercase;
    color: var(--ink-muted);
    padding: 7px 8px;
    border-bottom: 1px solid var(--border);
  }

  .sessions-mini-table td {
    padding: 8px;
    border-bottom: 1px solid var(--border-subtle);
    cursor: pointer;
  }

  .sessions-mini-table tbody tr:hover {
    background: var(--surface-2);
  }

  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.72);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    z-index: 50;
  }

  .modal-card {
    width: 100%;
    max-width: 560px;
    max-height: 75dvh;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .modal-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .modal-head h3 {
    margin: 0;
    font-size: 17px;
    text-transform: uppercase;
  }

  .running-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    overflow-y: auto;
  }

  .running-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
    text-align: left;
  }

  .running-row:hover {
    border-color: var(--accent);
  }

  @media (max-width: 1020px) {
    .games-layout {
      grid-template-columns: minmax(0, 1fr);
    }

    .stats-grid {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
</style>
