import { defineConfig, type Plugin } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import path from 'node:path';
import fs from 'node:fs';

const execFileAsync = promisify(execFile);

function resolveServiceExe(): string {
  const candidates = [
    path.resolve(__dirname, '../target/debug/framemd-service.exe'),
    path.resolve(__dirname, '../../target/debug/framemd-service.exe'),
    path.resolve(__dirname, '../target/release/framemd-service.exe'),
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  throw new Error(
    `framemd-service.exe not found. Looked in: ${candidates.join(', ')}`
  );
}

function buildStressPreviewJson(points = 12000) {
  const sid = 'stress-preview-12k';
  const buckets = [];
  const spikes = [];
  let spikeId = 1;
  for (let i = 0; i < points; i++) {
    const tMs = i * 300;
    const wave = Math.sin(i * 0.045) * 1.4 + Math.cos(i * 0.17) * 0.6;
    const isVram = i === 1840 || i === 4210 || i === 7650 || i === 10420;
    const isBg = i === 2950 || i === 6110 || i === 9300;
    const baseFt = Number((8.4 + wave).toFixed(2));
    const maxFt = isVram
      ? 68 + (i % 19)
      : isBg
        ? 46 + (i % 11)
        : Number((baseFt + 2.2).toFixed(2));
    buckets.push({
      session_id: sid,
      t_offset_ms: tMs,
      ft_median_ms: baseFt,
      ft_p99_ms: Number((baseFt + 1.8).toFixed(2)),
      ft_max_ms: maxFt,
      gpu_busy_ms: Number((baseFt * 0.72).toFixed(2)),
      cpu_util_pct: isBg ? 88 : 36,
      gpu_util_pct: 84,
      vram_ded_mb: isVram ? 7940 : 5420,
      vram_shared_mb: isVram ? 920 : 85,
      gpu_temp_c: 71,
      perf_limit_pct: 0,
    });
    if (isVram || isBg) {
      spikes.push({
        id: spikeId++,
        session_id: sid,
        t_offset_ms: tMs,
        frame_time_ms: maxFt,
        baseline_ms: baseFt,
        severity: maxFt > 65 ? 'major' : 'minor',
        cause_tags: [isVram ? 'vram_spill' : 'bg_cpu:MsMpEng.exe'],
        evidence: { stress_preview: true, vram_spill_mb: isVram ? 920 : 85 },
      });
    }
  }
  const vramIds = spikes.filter((s) => s.cause_tags[0] === 'vram_spill').map((s) => s.id);
  const bgIds = spikes.filter((s) => s.cause_tags[0].startsWith('bg_cpu:')).map((s) => s.id);
  return {
    session: {
      id: sid,
      exe_name: 'uplot-12k-stress-benchmark',
      game_title: '12,000-Point Chart Stress Benchmark',
      started_at: Date.now(),
      ended_at: Date.now(),
      duration_ms: points * 300,
      gpu_name: 'NVIDIA GeForce RTX 4060 Laptop GPU',
      is_igpu_warning: false,
      avg_fps: 119.0,
      p99_fps: 92.4,
      p999_fps: 14.7,
      stutter_count: spikes.length,
      self_cpu_pct: 0.31,
      self_ram_mb: 26.4,
    },
    frame_buckets: buckets,
    spike_events: spikes,
    findings: [
      {
        id: 1,
        session_id: sid,
        rule_id: 'VRAM_OVERCOMMIT',
        category: 'hardware',
        severity: 'warning',
        confidence: 'high',
        affected_spikes: vramIds.length,
        lift_score: 6.4,
        title_key: 'finding.vram_overcommit.title',
        params: { count: vramIds.length },
        remedy_key: 'finding.vram_overcommit.remedy',
        spike_ids: vramIds,
      },
      {
        id: 2,
        session_id: sid,
        rule_id: 'BG_CPU_SPIKE',
        category: 'background',
        severity: 'warning',
        confidence: 'high',
        affected_spikes: bgIds.length,
        lift_score: 4.8,
        title_key: 'finding.bg_cpu_spike.title',
        params: { count: bgIds.length, process: 'MsMpEng.exe' },
        remedy_key: 'finding.bg_cpu_spike.remedy',
        spike_ids: bgIds,
      },
    ],
    config_snapshot: {
      session_id: sid,
      power_source: 'ac',
      power_mode: 'best_performance',
      hags_enabled: true,
      game_mode: true,
      vrr_enabled: true,
      overlays: [],
      gpu_list: [],
    },
  };
}

function framemdRpcBridge(): Plugin {
  return {
    name: 'framemd-rpc-bridge',
    configureServer(server) {
      server.middlewares.use('/api/rpc', async (req, res, next) => {
        if (req.method !== 'POST') {
          next();
          return;
        }
        const cmd = (req.url || '').replace(/^\/+/, '').split('?')[0];
        let rawBody = '';
        for await (const chunk of req) {
          rawBody += chunk;
        }
        let body: Record<string, unknown> = {};
        try {
          body = rawBody ? JSON.parse(rawBody) : {};
        } catch {
          res.statusCode = 400;
          res.end('Invalid JSON body');
          return;
        }

        if (cmd === 'load_stress_preview') {
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify(buildStressPreviewJson(12000)));
          return;
        }

        try {
          const exe = resolveServiceExe();
          let args: string[] = [];
          if (cmd === 'get_service_status') {
            args = ['status'];
          } else if (cmd === 'list_sessions') {
            args = ['session-list'];
            const gf = body.gameFilter ?? body.game_filter;
            if (typeof gf === 'string' && gf.trim()) {
              args.push('--game', gf.trim());
            }
          } else if (cmd === 'get_session_report') {
            args = ['session-get', '--id', String(body.sessionId ?? body.session_id ?? '')];
          } else if (cmd === 'run_health_audit') {
            args = ['audit'];
          } else if (cmd === 'record_quick_session') {
            const dur = Number(body.durationSec ?? body.duration_sec ?? 10);
            args = ['record', '--duration-sec', String(dur)];
            const te = body.targetExe ?? body.target_exe;
            if (typeof te === 'string' && te.trim()) {
              args.push('--exe', te.trim());
            }
          } else if (cmd === 'get_settings') {
            args = ['settings-get'];
          } else if (cmd === 'save_settings') {
            args = ['settings-set', '--payload', JSON.stringify(body.settings || {})];
          } else {
            res.statusCode = 404;
            res.end(`Unknown RPC command: ${cmd}`);
            return;
          }

          const { stdout } = await execFileAsync(exe, args, {
            maxBuffer: 32 * 1024 * 1024,
          });
          res.setHeader('Content-Type', 'application/json');
          res.end(stdout);
        } catch (err) {
          res.statusCode = 500;
          res.end(err instanceof Error ? err.message : String(err));
        }
      });
    },
  };
}

export default defineConfig({
  plugins: [svelte(), framemdRpcBridge()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
});
