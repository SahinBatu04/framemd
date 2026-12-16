//! Passive dual-target ICMP latency probe using documented user-mode Win32 `iphlpapi.dll`.
//!
//! - Zero admin privileges, zero raw sockets, zero game hooks, zero packet capture.
//! - Auto-discovers the local default gateway (home router) via `GetBestRoute`.
//! - Sends lightweight 32-byte ICMP echo probes at 1 Hz to both:
//!   1. Local Gateway / Router (isolates home Wi-Fi / LAN jitter)
//!   2. External Target (default `1.1.1.1`, configurable in Settings — isolates ISP/route spikes)

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const PROBE_TIMEOUT_MS: u32 = 600;
const ROLLING_WINDOW: usize = 30;
const PAYLOAD_BYTES: [u8; 32] = *b"FrameMD-Passive-Latency-Probe-01";

#[derive(Debug, Clone, Default)]
pub struct NetworkProbeSnapshot {
    pub enabled: bool,
    pub probe_host: String,
    pub gateway_ip: Option<String>,
    pub gateway_ms: Option<f64>,
    pub external_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_pct: Option<f64>,
}

#[derive(Debug, Clone)]
struct ProbeConfig {
    enabled: bool,
    target_host: String,
}

#[derive(Debug, Default)]
struct RollingHistory {
    external_rtts: VecDeque<f64>,
    external_outcomes: VecDeque<bool>, // true = replied, false = timeout
}

impl RollingHistory {
    fn push_external(&mut self, rtt_ms: Option<f64>) {
        if self.external_outcomes.len() >= ROLLING_WINDOW {
            self.external_outcomes.pop_front();
        }
        self.external_outcomes.push_back(rtt_ms.is_some());

        if let Some(ms) = rtt_ms {
            if self.external_rtts.len() >= ROLLING_WINDOW {
                self.external_rtts.pop_front();
            }
            self.external_rtts.push_back(ms);
        }
    }

    fn jitter_ms(&self) -> Option<f64> {
        if self.external_rtts.len() < 2 {
            return None;
        }
        let mut diffs = 0.0;
        for i in 1..self.external_rtts.len() {
            diffs += (self.external_rtts[i] - self.external_rtts[i - 1]).abs();
        }
        Some(round1(diffs / (self.external_rtts.len() - 1) as f64))
    }

    fn loss_pct(&self) -> Option<f64> {
        if self.external_outcomes.is_empty() {
            return None;
        }
        let lost = self.external_outcomes.iter().filter(|&&ok| !ok).count();
        Some(round1(
            (lost as f64 / self.external_outcomes.len() as f64) * 100.0,
        ))
    }

    fn clear(&mut self) {
        self.external_rtts.clear();
        self.external_outcomes.clear();
    }
}

/// Non-blocking 1 Hz background worker that updates `NetworkProbeSnapshot` without ever
/// stalling telemetry capture or UI threads.
pub struct NetworkProbeWorker {
    stop: Arc<AtomicBool>,
    config: Arc<Mutex<ProbeConfig>>,
    latest: Arc<Mutex<NetworkProbeSnapshot>>,
    handle: Option<JoinHandle<()>>,
}

impl NetworkProbeWorker {
    pub fn spawn(enabled: bool, target_host: &str) -> Self {
        let host = sanitize_host(target_host);
        let stop = Arc::new(AtomicBool::new(false));
        let config = Arc::new(Mutex::new(ProbeConfig {
            enabled,
            target_host: host.clone(),
        }));
        let latest = Arc::new(Mutex::new(NetworkProbeSnapshot {
            enabled,
            probe_host: host,
            ..Default::default()
        }));

        let stop_bg = Arc::clone(&stop);
        let cfg_bg = Arc::clone(&config);
        let latest_bg = Arc::clone(&latest);

        let handle = thread::Builder::new()
            .name("framemd-net-probe".to_string())
            .spawn(move || {
                let mut history = RollingHistory::default();
                let mut cached_gw: Option<Ipv4Addr> = None;
                let mut cached_ext_ip: Option<(String, Ipv4Addr)> = None;
                let mut last_route_refresh = Instant::now() - Duration::from_secs(60);

                while !stop_bg.load(Ordering::Relaxed) {
                    let tick_start = Instant::now();
                    let cfg = cfg_bg
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| ProbeConfig {
                            enabled: false,
                            target_host: "1.1.1.1".to_string(),
                        });

                    if !cfg.enabled {
                        history.clear();
                        if let Ok(mut snap) = latest_bg.lock() {
                            snap.enabled = false;
                            snap.probe_host = cfg.target_host;
                            snap.gateway_ms = None;
                            snap.external_ms = None;
                            snap.jitter_ms = None;
                            snap.loss_pct = None;
                        }
                        sleep_interruptible(&stop_bg, Duration::from_millis(500));
                        continue;
                    }

                    // Refresh default gateway & external IP resolution every 30s or when host changes
                    let host_changed = cached_ext_ip
                        .as_ref()
                        .map(|(h, _)| h != &cfg.target_host)
                        .unwrap_or(true);
                    if host_changed || last_route_refresh.elapsed() >= Duration::from_secs(30) {
                        cached_gw = detect_default_gateway();
                        cached_ext_ip =
                            resolve_ipv4(&cfg.target_host).map(|ip| (cfg.target_host.clone(), ip));
                        last_route_refresh = Instant::now();
                        if host_changed {
                            history.clear();
                        }
                    }

                    let gw_ms = cached_gw.and_then(|ip| icmp_ping_ipv4(ip, PROBE_TIMEOUT_MS));
                    let ext_ms = cached_ext_ip
                        .as_ref()
                        .and_then(|(_, ip)| icmp_ping_ipv4(*ip, PROBE_TIMEOUT_MS));

                    if cached_ext_ip.is_some() {
                        history.push_external(ext_ms);
                    }

                    if let Ok(mut snap) = latest_bg.lock() {
                        snap.enabled = true;
                        snap.probe_host = cfg.target_host.clone();
                        snap.gateway_ip = cached_gw.map(|ip| ip.to_string());
                        snap.gateway_ms = gw_ms;
                        snap.external_ms = ext_ms;
                        snap.jitter_ms = history.jitter_ms();
                        snap.loss_pct = history.loss_pct();
                    }

                    let elapsed = tick_start.elapsed();
                    if elapsed < Duration::from_secs(1) {
                        sleep_interruptible(&stop_bg, Duration::from_secs(1) - elapsed);
                    }
                }
            })
            .ok();

        Self {
            stop,
            config,
            latest,
            handle,
        }
    }

    pub fn update_config(&self, enabled: bool, target_host: &str) {
        if let Ok(mut cfg) = self.config.lock() {
            cfg.enabled = enabled;
            cfg.target_host = sanitize_host(target_host);
        }
    }

    pub fn snapshot(&self) -> NetworkProbeSnapshot {
        self.latest.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl Drop for NetworkProbeWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn sleep_interruptible(stop: &AtomicBool, total: Duration) {
    let mut slept = Duration::ZERO;
    let step = Duration::from_millis(100);
    while slept < total && !stop.load(Ordering::Relaxed) {
        let d = (total - slept).min(step);
        thread::sleep(d);
        slept += d;
    }
}

pub fn sanitize_host(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        "1.1.1.1".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn resolve_ipv4(host: &str) -> Option<Ipv4Addr> {
    if let Ok(ip) = host.trim().parse::<Ipv4Addr>() {
        return Some(ip);
    }
    let addr_str = format!("{}:80", host.trim());
    addr_str.to_socket_addrs().ok()?.find_map(|sa| match sa {
        SocketAddr::V4(v4) => Some(*v4.ip()),
        SocketAddr::V6(_) => None,
    })
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

#[cfg(windows)]
mod win_icmp {
    use super::{round1, PAYLOAD_BYTES};
    use std::ffi::c_void;
    use std::net::Ipv4Addr;
    use std::time::Instant;

    #[repr(C)]
    #[derive(Default)]
    struct MibIpForwardRow {
        dw_forward_dest: u32,
        dw_forward_mask: u32,
        dw_forward_policy: u32,
        dw_forward_next_hop: u32,
        dw_forward_if_index: u32,
        dw_forward_type: u32,
        dw_forward_proto: u32,
        dw_forward_age: u32,
        dw_forward_next_hop_as: u32,
        dw_forward_metric1: u32,
        dw_forward_metric2: u32,
        dw_forward_metric3: u32,
        dw_forward_metric4: u32,
        dw_forward_metric5: u32,
    }

    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetBestRoute(
            dw_dest_addr: u32,
            dw_source_addr: u32,
            p_best_route: *mut MibIpForwardRow,
        ) -> u32;
        fn IcmpCreateFile() -> isize;
        fn IcmpCloseHandle(icmp_handle: isize) -> i32;
        fn IcmpSendEcho(
            icmp_handle: isize,
            destination_address: u32,
            request_data: *const u8,
            request_size: u16,
            request_options: *const c_void,
            reply_buffer: *mut u8,
            reply_size: u32,
            timeout: u32,
        ) -> u32;
    }

    /// Discovers the system's active IPv4 default gateway (home router) without elevation.
    pub fn detect_default_gateway() -> Option<Ipv4Addr> {
        // Route towards 1.1.1.1 (network byte order)
        let dest = u32::from_ne_bytes([1, 1, 1, 1]);
        let mut row = MibIpForwardRow::default();
        let rc = unsafe { GetBestRoute(dest, 0, &mut row) };
        if rc != 0 {
            return None;
        }
        let gw = Ipv4Addr::from(row.dw_forward_next_hop.to_ne_bytes());
        if gw.is_unspecified() || gw.is_loopback() {
            None
        } else {
            Some(gw)
        }
    }

    /// Sends a single user-mode 32-byte ICMP echo via `iphlpapi.dll` (`IcmpSendEcho`).
    /// Returns round-trip latency in milliseconds if replied cleanly (`IP_SUCCESS == 0`).
    pub fn icmp_ping_ipv4(target: Ipv4Addr, timeout_ms: u32) -> Option<f64> {
        let handle = unsafe { IcmpCreateFile() };
        if handle == -1 || handle == 0 {
            return None;
        }

        let dest_addr = u32::from_ne_bytes(target.octets());
        let mut reply_buf = [0u8; 256];
        let start = Instant::now();
        let replies = unsafe {
            IcmpSendEcho(
                handle,
                dest_addr,
                PAYLOAD_BYTES.as_ptr(),
                PAYLOAD_BYTES.len() as u16,
                std::ptr::null(),
                reply_buf.as_mut_ptr(),
                reply_buf.len() as u32,
                timeout_ms,
            )
        };
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        unsafe {
            let _ = IcmpCloseHandle(handle);
        }

        if replies == 0 {
            return None;
        }

        // In both ICMP_ECHO_REPLY and 64-bit ICMP_ECHO_REPLY32:
        // offset 0..4  = Address (u32)
        // offset 4..8  = Status (u32; 0 == IP_SUCCESS)
        // offset 8..12 = RoundTripTime (u32, ms)
        let status = u32::from_ne_bytes([reply_buf[4], reply_buf[5], reply_buf[6], reply_buf[7]]);
        if status != 0 {
            return None;
        }
        let rtt_u32 =
            u32::from_ne_bytes([reply_buf[8], reply_buf[9], reply_buf[10], reply_buf[11]]);
        if rtt_u32 == 0 {
            // Sub-millisecond LAN/router response
            Some(round1(elapsed_ms.clamp(0.2, 0.9)))
        } else {
            Some(rtt_u32 as f64)
        }
    }
}

#[cfg(not(windows))]
mod win_icmp {
    use std::net::Ipv4Addr;
    pub fn detect_default_gateway() -> Option<Ipv4Addr> {
        None
    }
    pub fn icmp_ping_ipv4(_target: Ipv4Addr, _timeout_ms: u32) -> Option<f64> {
        None
    }
}

pub use win_icmp::{detect_default_gateway, icmp_ping_ipv4};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_icmp_ping_and_gateway_discovery_do_not_panic() {
        // Loopback (127.0.0.1) is always reachable offline on Windows without admin rights.
        let rtt = icmp_ping_ipv4(Ipv4Addr::LOCALHOST, 500);
        if cfg!(windows) {
            let ms = rtt.expect("127.0.0.1 ICMP echo must succeed on Windows");
            assert!(
                (0.1..200.0).contains(&ms),
                "unexpected loopback RTT: {ms} ms"
            );
        }
        // Gateway discovery must either return a valid non-unspecified IPv4 or None cleanly.
        if let Some(gw) = detect_default_gateway() {
            assert!(!gw.is_unspecified());
            let _ = icmp_ping_ipv4(gw, 500);
        }
    }

    #[test]
    fn rolling_history_computes_jitter_and_loss() {
        let mut h = RollingHistory::default();
        h.push_external(Some(20.0));
        h.push_external(Some(24.0));
        h.push_external(Some(22.0));
        h.push_external(None);
        // Diffs: |24-20|=4, |22-24|=2 => mean = 3.0 ms
        assert_eq!(h.jitter_ms(), Some(3.0));
        // 1 lost out of 4 => 25.0%
        assert_eq!(h.loss_pct(), Some(25.0));
    }
}
