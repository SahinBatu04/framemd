<script lang="ts">
  import type { HardwareProfile, SystemHealthReport } from '../types';
  import { t, type Locale, type UiMode } from '../i18n';

  interface Props {
    locale: Locale;
    uiMode: UiMode;
    health: SystemHealthReport | null;
    hwProfile: HardwareProfile | null;
    scanning: boolean;
    onRescan: () => void;
  }

  let { locale, uiMode, health, hwProfile, scanning, onRescan }: Props = $props();

  function statusClass(st: string): string {
    if (st === 'critical') return 'critical';
    if (st === 'warning') return 'warn';
    return 'ok';
  }
</script>

<section class="health-shell">
  <div class="health-top panel">
    <div>
      <h2 class="display-font">
        {uiMode === 'simple' ? t(locale, 'health.title_simple') : t(locale, 'health.title')}
      </h2>
      {#if health}
        {@const coreChecks = health.checks.filter((c) => c.rule_id !== 'DPC_DRIVER_LATENCY')}
        {@const okCount = coreChecks.filter((c) => c.status === 'ok').length}
        <span class="meta-sub mono">
          {t(locale, 'health.simple_summary', { ok: okCount, total: coreChecks.length })}
          {#if uiMode === 'detailed'}
            · {health.privilege_level === 'elevated' || health.privilege_level === 'etw_ready'
              ? t(locale, 'status.elevated')
              : t(locale, 'status.limited')}
          {/if}
        </span>
      {/if}
    </div>
    <button type="button" class="btn-scan" disabled={scanning} onclick={onRescan}>
      {scanning ? t(locale, 'action.scanning') : t(locale, 'action.scan_now')}
    </button>
  </div>

  {#if health}
    {@const visibleChecks =
      uiMode === 'simple'
        ? health.checks.filter((c) => c.rule_id !== 'DPC_DRIVER_LATENCY')
        : health.checks}
    <div class="checks-grid">
      {#each visibleChecks as item (item.rule_id)}
        <article class="check-card panel">
          <div class="check-top">
            <span class="check-title">{t(locale, item.title_key)}</span>
            <span class={`badge ${statusClass(item.status)}`}>
              {item.status === 'ok'
                ? 'OK'
                : item.status === 'critical'
                  ? t(locale, 'sev.critical')
                  : t(locale, 'sev.warning')}
            </span>
          </div>
          <p class="check-summary">{t(locale, item.summary_key, item.params)}</p>
        </article>
      {/each}
    </div>
  {/if}

  {#if hwProfile}
    <div class="panel hw-section">
      <h3 class="display-font section-title">{t(locale, 'hw.title')}</h3>
      <div class="hw-grid">
        <div class="hw-card">
          <h4>{t(locale, 'hw.system')}</h4>
          <div class="kv-rows mono">
            <div><span>Model</span><strong>{hwProfile.system_manufacturer} {hwProfile.system_model}</strong></div>
            <div><span>Motherboard</span><strong>{hwProfile.board_manufacturer} {hwProfile.board_product}</strong></div>
            <div><span>Power Plan</span><strong>{hwProfile.power_source.toUpperCase()} · {hwProfile.power_scheme_name}</strong></div>
            <div>
              <span>Anti-Cheat</span>
              <strong>{hwProfile.anticheat_detected.length > 0 ? hwProfile.anticheat_detected.join(', ') : 'None'}</strong>
            </div>
          </div>
        </div>

        <div class="hw-card">
          <h4>{t(locale, 'hw.cpu_ram')}</h4>
          <div class="kv-rows mono">
            <div><span>CPU</span><strong>{hwProfile.cpu_name}</strong></div>
            <div><span>Cores / Clock</span><strong>{hwProfile.cpu_cores}C / {hwProfile.cpu_threads}T · {hwProfile.cpu_max_mhz} MHz</strong></div>
            <div>
              <span>RAM</span>
              <strong>
                {hwProfile.ram_total_gb.toFixed(1)} GB
                {#if hwProfile.ram_stick_count > 0}({hwProfile.ram_stick_count}× DIMM){/if}
                {#if hwProfile.ram_speed_mts} · {hwProfile.ram_speed_mts} MT/s{/if}
              </strong>
            </div>
            {#if hwProfile.ram_manufacturer}
              <div><span>Memory Vendor</span><strong>{hwProfile.ram_manufacturer}</strong></div>
            {/if}
          </div>
        </div>

        <div class="hw-card">
          <h4>{t(locale, 'hw.display_os')}</h4>
          <div class="kv-rows mono">
            <div><span>OS</span><strong>{hwProfile.os_caption}</strong></div>
            <div><span>Build</span><strong>{hwProfile.os_build}</strong></div>
            <div>
              <span>Display</span>
              <strong>{hwProfile.display_width}×{hwProfile.display_height} @ {hwProfile.display_refresh_hz} Hz (Max {hwProfile.display_max_refresh_hz} Hz)</strong>
            </div>
            <div>
              <span>HAGS / Game Mode</span>
              <strong class={hwProfile.hags_enabled && hwProfile.game_mode_enabled ? 'ok-text' : 'warn-text'}>
                HAGS: {hwProfile.hags_enabled ? t(locale, 'health.enabled') : t(locale, 'health.disabled')} ·
                GM: {hwProfile.game_mode_enabled ? t(locale, 'health.enabled') : t(locale, 'health.disabled')}
              </strong>
            </div>
          </div>
        </div>

        <div class="hw-card">
          <h4>{t(locale, 'hw.storage')}</h4>
          <div class="kv-rows mono">
            {#each hwProfile.disks as disk (disk.mount)}
              <div>
                <span>Drive {disk.mount}</span>
                <strong>{disk.free_gb.toFixed(1)} GB free / {disk.total_gb.toFixed(1)} GB</strong>
              </div>
            {/each}
          </div>
        </div>
      </div>
    </div>
  {/if}

  {#if health}
    <div class="detail-grid">
      <div class="panel detail-card">
        <h3 class="display-font">{t(locale, 'health.gpus')}</h3>
        <div class="adapter-list">
          {#each health.gpu_adapters.filter((g) => uiMode === 'detailed' || !g.is_software) as gpu (gpu.luid_low + '-' + gpu.device_id)}
            <div class="adapter-row">
              <div>
                <strong>{gpu.name}</strong>
                <div class="mono muted">
                  VRAM {gpu.dedicated_vram_mb} MB
                  {#if gpu.driver_version} · Driver {gpu.driver_version}{/if}
                  {#if uiMode === 'detailed'} · LUID 0x{gpu.luid_low.toString(16)}{/if}
                </div>
              </div>
              <span class={`badge ${gpu.is_discrete ? 'ok' : gpu.is_software ? 'warn' : ''}`}>
                {gpu.is_discrete ? 'dGPU' : gpu.is_software ? 'Software' : 'iGPU'}
              </span>
            </div>
          {/each}
        </div>
      </div>

      <div class="panel detail-card">
        <h3 class="display-font">{t(locale, 'health.overlays')}</h3>
        {#if health.overlays.length === 0}
          <p class="muted">{t(locale, 'health.overlays_none')}</p>
        {:else}
          <div class="overlay-tags">
            {#each health.overlays as ov (ov.pid)}
              <span class="badge warn">{ov.label} {uiMode === 'detailed' ? `(PID ${ov.pid})` : ''}</span>
            {/each}
          </div>
        {/if}

        {#if health.live_gpu_metrics && uiMode === 'detailed'}
          {@const gm = health.live_gpu_metrics}
          <div class="sub-section">
            <h4 class="display-font">NVML Live Snapshot</h4>
            <div class="kv-rows mono">
              <div><span>Clocks</span><strong>{gm.graphics_clock_mhz} / {gm.memory_clock_mhz} MHz</strong></div>
              <div><span>Power / Temp</span><strong>{gm.power_watts?.toFixed(1) ?? '—'} W · {gm.temp_c.toFixed(0)}°C</strong></div>
              <div>
                <span>Throttle Flags</span>
                <strong class={gm.throttle_reasons.length > 0 ? 'critical-text' : 'ok-text'}>
                  {gm.throttle_reasons.length > 0 ? gm.throttle_reasons.join(', ') : 'None'}
                </strong>
              </div>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .health-shell {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .health-top {
    padding: 14px 16px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .health-top h2 {
    margin: 0;
    font-size: 18px;
    text-transform: uppercase;
  }

  .meta-sub {
    font-size: 12px;
    color: var(--ink-muted);
  }

  .btn-scan {
    background: var(--accent);
    border: 1px solid var(--accent);
    color: var(--accent-ink);
    border-radius: 5px;
    padding: 7px 14px;
    font-weight: 600;
    font-size: 13px;
  }

  .checks-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
    gap: 10px;
  }

  .check-card {
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .check-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }

  .check-title {
    font-weight: 600;
    font-size: 13.5px;
  }

  .check-summary {
    margin: 0;
    font-size: 12.5px;
    color: var(--ink-muted);
  }

  .hw-section {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .section-title {
    margin: 0;
    font-size: 16px;
    text-transform: uppercase;
  }

  .hw-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  .hw-card {
    padding: 12px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .hw-card h4 {
    margin: 0;
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--accent);
  }

  .detail-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  .detail-card {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .detail-card h3,
  .detail-card h4 {
    margin: 0;
    text-transform: uppercase;
    font-size: 15px;
  }

  .adapter-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .adapter-row {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
    padding: 10px;
    background: var(--surface-0);
    border: 1px solid var(--border);
    border-radius: 5px;
  }

  .muted {
    font-size: 12px;
    color: var(--ink-muted);
    margin-top: 2px;
  }

  .kv-rows {
    display: grid;
    grid-template-columns: 1fr;
    gap: 6px;
    font-size: 12px;
  }

  .kv-rows > div {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .kv-rows span {
    color: var(--ink-muted);
  }

  .kv-rows strong {
    text-align: right;
  }

  .sub-section {
    border-top: 1px solid var(--border);
    padding-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .overlay-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .ok-text {
    color: var(--ok);
  }

  .warn-text {
    color: var(--accent);
  }

  .critical-text {
    color: var(--critical);
  }

  @media (max-width: 900px) {
    .hw-grid,
    .detail-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
