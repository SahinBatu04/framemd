import type {
  AppSettings,
  CaptureStatus,
  GamePerformanceStats,
  GameSettingsGuideResponse,
  HardwareProfile,
  LiveTelemetrySnapshot,
  RunningAppCandidate,
  ServiceStatus,
  SessionComparison,
  SessionReport,
  SessionSummary,
  SettingAbMeasurement,
  SystemHealthReport,
  TrackedGame,
} from './types';

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

async function callBackend<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (typeof window !== 'undefined' && window.__TAURI_INTERNALS__) {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<T>(cmd, args);
  }
  const resp = await fetch(`/api/rpc/${encodeURIComponent(cmd)}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(args),
  });
  if (!resp.ok) {
    const msg = await resp.text();
    throw new Error(msg || `RPC ${cmd} failed (${resp.status})`);
  }
  return (await resp.json()) as T;
}

export const api = {
  getLiveSnapshot: () => callBackend<LiveTelemetrySnapshot>('get_live_snapshot'),
  getHardwareProfile: () => callBackend<HardwareProfile>('get_hardware_profile'),
  getServiceStatus: () => callBackend<ServiceStatus>('get_service_status'),
  listSessions: (gameFilter?: string) =>
    callBackend<SessionSummary[]>('list_sessions', { gameFilter: gameFilter ?? null }),
  getSessionReport: (sessionId: string) =>
    callBackend<SessionReport | null>('get_session_report', { sessionId }),
  compareSessions: (beforeId: string, afterId: string) =>
    callBackend<SessionComparison>('compare_sessions', { beforeId, afterId }),
  exportSessionHtml: (sessionId: string, locale: string) =>
    callBackend<string | null>('export_session_html', { sessionId, locale }),
  exportSessionPng: (defaultSlug: string, pngBase64: string) =>
    callBackend<string | null>('export_session_png', { defaultSlug, pngBase64 }),
  runHealthAudit: () => callBackend<SystemHealthReport>('run_health_audit'),
  recordQuickSession: (durationSec = 30, targetExe?: string) =>
    callBackend<SessionReport>('record_quick_session', {
      durationSec,
      targetExe: targetExe ?? null,
    }),
  startCapture: (durationSec?: number | null, targetExe?: string) =>
    callBackend<CaptureStatus>('start_capture', {
      durationSec: durationSec ?? null,
      targetExe: targetExe ?? null,
    }),
  stopCapture: () => callBackend<SessionReport | null>('stop_capture'),
  getCaptureStatus: () => callBackend<CaptureStatus>('get_capture_status'),
  addCaptureBookmark: () => callBackend<number>('add_capture_bookmark'),
  getGameSettingsGuide: (exeName: string, gameTitle?: string | null) =>
    callBackend<GameSettingsGuideResponse>('get_game_settings_guide', {
      exeName,
      gameTitle: gameTitle ?? null,
    }),
  saveSettingAbMeasurement: (
    gameExe: string,
    settingId: string,
    beforeSessionId: string,
    afterSessionId: string,
    note?: string,
  ) =>
    callBackend<SettingAbMeasurement>('save_setting_ab_measurement', {
      gameExe,
      settingId,
      beforeSessionId,
      afterSessionId,
      note: note ?? null,
    }),
  deleteSettingAbMeasurement: (gameExe: string, settingId: string) =>
    callBackend<void>('delete_setting_ab_measurement', { gameExe, settingId }),
  deleteSession: (sessionId: string) =>
    callBackend<boolean>('delete_session', { sessionId }),
  clearSessions: (gameExe?: string) =>
    callBackend<number>('clear_sessions', { gameExe: gameExe ?? null }),
  getSettings: () => callBackend<AppSettings>('get_settings'),
  saveSettings: (settings: AppSettings) =>
    callBackend<AppSettings>('save_settings', { settings }),
  loadStressPreview: () => callBackend<SessionReport>('load_stress_preview'),
  listGames: () => callBackend<TrackedGame[]>('list_games'),
  pickAndAddGame: () => callBackend<TrackedGame | null>('pick_and_add_game'),
  scanGameFolder: () => callBackend<TrackedGame[] | null>('scan_game_folder'),
  cleanLegacyData: () => callBackend<Record<string, unknown>>('clean_legacy_data'),
  addGameEntry: (exeOrPath: string, displayName?: string, source?: string) =>
    callBackend<TrackedGame>('add_game_entry', {
      exeOrPath,
      displayName: displayName ?? null,
      source: source ?? null,
    }),
  removeGame: (gameId: string) => callBackend<void>('remove_game', { gameId }),
  getGameStats: (gameId: string) =>
    callBackend<GamePerformanceStats | null>('get_game_stats', { gameId }),
  discoverGames: () => callBackend<TrackedGame[]>('discover_games'),
  listRunningApps: () => callBackend<RunningAppCandidate[]>('list_running_apps'),
  toggleWatcher: (enable: boolean) => callBackend<boolean>('toggle_watcher', { enable }),
  setStartupEnabled: (enable: boolean) =>
    callBackend<boolean>('set_startup_enabled', { enable }),
};
