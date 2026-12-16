use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use windows::Win32::UI::Shell::IsUserAnAdmin;

pub const PRESENTMON_VERSION: &str = "2.6.0";
pub const PRESENTMON_SHA256: &str =
    "b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af";

/// Checks whether the current process has Windows Administrator privilege (required for ETW kernel capture).
pub fn is_elevated() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}

/// Locates `sidecar/PresentMon-2.6.0-x64.exe` relative to executable or workspace root.
pub fn locate_presentmon_binary() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("PresentMon-2.6.0-x64.exe"));
            for ancestor in dir.ancestors().take(5) {
                candidates.push(ancestor.join("sidecar").join("PresentMon-2.6.0-x64.exe"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors().take(5) {
            candidates.push(ancestor.join("sidecar").join("PresentMon-2.6.0-x64.exe"));
        }
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// Verifies the PresentMon sidecar binary exists and matches the pinned SHA-256 digest.
pub fn verify_presentmon_binary() -> Result<PathBuf, String> {
    let path = locate_presentmon_binary()
        .ok_or_else(|| "PresentMon-2.6.0-x64.exe not found in sidecar/".to_string())?;
    let bytes = std::fs::read(&path).map_err(|e| format!("Failed reading PresentMon: {e}"))?;
    let digest = hex::encode(Sha256::digest(&bytes));
    if digest != PRESENTMON_SHA256 {
        return Err(format!(
            "PresentMon SHA-256 mismatch: expected {PRESENTMON_SHA256}, got {digest}"
        ));
    }
    Ok(path)
}

#[derive(Debug, Clone)]
pub struct PresentMonSample {
    pub application: String,
    pub pid: u32,
    pub swap_chain: String,
    pub present_runtime: String,
    pub present_mode: String,
    pub time_in_ms: f64,
    pub frame_time_ms: f64,
    pub gpu_busy_ms: Option<f64>,
}

/// Real-time non-blocking ETW PresentMon v2.6.0 capture stream.
/// Works without UAC elevation whenever the account is Administrator or in `Performance Log Users`.
pub struct PresentMonSession {
    child: Child,
    rx: std::sync::mpsc::Receiver<PresentMonSample>,
    session_name: String,
    _reader_handle: Option<std::thread::JoinHandle<()>>,
}

impl PresentMonSession {
    /// Starts PresentMon v2.6.0 streaming `--v2_metrics` to stdout in a hidden window.
    /// Does NOT pass `--process_name` when un-elevated so PID-mapped DXGI frames are never dropped.
    pub fn start(session_name: &str) -> Result<Self, String> {
        if !crate::win_sys::is_etw_permitted() {
            return Err("ETW access requires Performance Log Users group or elevation".to_string());
        }
        let bin = verify_presentmon_binary()?;
        let mut cmd = Command::new(&bin);
        cmd.args([
            "--output_stdout",
            "--v2_metrics",
            "--qpc_time_ms",
            "--exclude_dropped",
            "--no_console_stats",
            "--stop_existing_session",
            "--session_name",
            session_name,
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed spawning PresentMon sidecar: {e}"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "PresentMon stdout pipe missing".to_string())?;

        let (tx, rx) = std::sync::mpsc::sync_channel::<PresentMonSample>(16_384);
        let reader_handle = std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            let mut header_map: Option<HashMap<String, usize>> = None;

            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim().trim_start_matches('\u{feff}');
                if trimmed.is_empty() {
                    continue;
                }
                let cols: Vec<&str> = trimmed.split(',').map(|s| s.trim()).collect();
                if header_map.is_none() {
                    if cols.contains(&"Application") {
                        let mut map = HashMap::with_capacity(cols.len());
                        for (idx, name) in cols.iter().enumerate() {
                            map.insert((*name).to_string(), idx);
                        }
                        header_map = Some(map);
                    }
                    continue;
                }
                if let Some(ref map) = header_map {
                    if let Some(sample) = parse_presentmon_row(map, &cols) {
                        let _ = tx.try_send(sample);
                    }
                }
            }
        });

        Ok(Self {
            child,
            rx,
            session_name: session_name.to_string(),
            _reader_handle: Some(reader_handle),
        })
    }

    /// Drains all buffered frame samples currently available without blocking.
    pub fn drain_samples(&self) -> Vec<PresentMonSample> {
        let mut batch = Vec::new();
        while let Ok(s) = self.rx.try_recv() {
            batch.push(s);
        }
        batch
    }

    pub fn stop(&mut self) {
        // Signal PresentMon via ETW session termination FIRST so C stdio flushes all buffered CSV lines.
        if let Ok(bin) = verify_presentmon_binary() {
            let mut stop_cmd = Command::new(bin);
            stop_cmd.args([
                "--terminate_existing_session",
                "--session_name",
                &self.session_name,
            ]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                stop_cmd.creation_flags(0x0800_0000);
            }
            stop_cmd.stdout(Stdio::null()).stderr(Stdio::null());
            let _ = stop_cmd.output();
        }

        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
        let mut exited = false;
        while std::time::Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                exited = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        if !exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(handle) = self._reader_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PresentMonSession {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn parse_presentmon_row(
    map: &HashMap<String, usize>,
    cols: &[&str],
) -> Option<PresentMonSample> {
    let get = |k: &str| -> Option<&str> { map.get(k).and_then(|&i| cols.get(i).copied()) };
    let application = get("Application").unwrap_or_default().to_string();
    let pid = get("ProcessID")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let swap_chain = get("SwapChainAddress").unwrap_or("0x0").to_string();
    let present_runtime = get("PresentRuntime").unwrap_or("Unknown").to_string();
    let present_mode = get("PresentMode").unwrap_or("Unknown").to_string();
    let time_in_ms = get("CPUStartQPCTime")
        .or_else(|| get("TimeInMs"))
        .or_else(|| get("CPUStartQPCInMs"))
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let frame_time_ms = get("FrameTime")
        .or_else(|| get("MsBetweenPresents"))
        .and_then(|s| s.parse::<f64>().ok())?;
    if !frame_time_ms.is_finite() || frame_time_ms <= 0.1 || frame_time_ms > 10_000.0 {
        return None;
    }
    let gpu_busy_ms = get("GPUBusy")
        .or_else(|| get("GPUTime"))
        .or_else(|| get("GPUActive"))
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0);

    Some(PresentMonSample {
        application,
        pid,
        swap_chain,
        present_runtime,
        present_mode,
        time_in_ms,
        frame_time_ms,
        gpu_busy_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_presentmon_v26_and_rejects_corrupt_rows() {
        let mut map = HashMap::new();
        for (i, col) in [
            "Application",
            "ProcessID",
            "SwapChainAddress",
            "PresentRuntime",
            "PresentMode",
            "CPUStartQPCTime",
            "FrameTime",
            "GPUBusy",
        ]
        .iter()
        .enumerate()
        {
            map.insert((*col).to_string(), i);
        }

        let valid = [
            "game.exe",
            "4242",
            "0x000001A",
            "DXGI",
            "Hardware: Independent Flip",
            "12345.67",
            "6.25",
            "4.10",
        ];
        let parsed = parse_presentmon_row(&map, &valid).expect("valid v2.6 row must parse");
        assert_eq!(parsed.application, "game.exe");
        assert_eq!(parsed.pid, 4242);
        assert!((parsed.frame_time_ms - 6.25).abs() < 1e-6);
        assert_eq!(parsed.gpu_busy_ms, Some(4.10));

        // Reject out-of-range / NaN frame times
        let bad_zero = [
            "game.exe", "4242", "0x1", "DXGI", "Flip", "1.0", "0.0", "1.0",
        ];
        assert!(parse_presentmon_row(&map, &bad_zero).is_none());
        let bad_huge = [
            "game.exe", "4242", "0x1", "DXGI", "Flip", "1.0", "25000.0", "1.0",
        ];
        assert!(parse_presentmon_row(&map, &bad_huge).is_none());
        let bad_nan = ["game.exe", "4242", "0x1", "DXGI", "Flip", "1.0", "NA", "NA"];
        assert!(parse_presentmon_row(&map, &bad_nan).is_none());

        // Verify UTF-8 BOM stripping on PresentMon --output_file header line
        let bom_header = "\u{feff}Application,ProcessID,SwapChainAddress,FrameTime";
        let trimmed = bom_header.trim().trim_start_matches('\u{feff}');
        let cols: Vec<&str> = trimmed.split(',').map(|s| s.trim()).collect();
        assert_eq!(cols[0], "Application");
    }
}
