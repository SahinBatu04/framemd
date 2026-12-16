use crate::win_sys;

/// Tracks FrameMD's own CPU percentage and peak RAM footprint using pure self-process Win32 APIs.
pub struct SelfTelemetry {
    prev_proc_100ns: u64,
    prev_sys_100ns: u64,
    peak_ram_mb: f64,
}

impl SelfTelemetry {
    pub fn new() -> Self {
        let mut p = 0u64;
        let mut s = 0u64;
        let (_, ram) = win_sys::read_self_cpu_and_ram(&mut p, &mut s);
        Self {
            prev_proc_100ns: p,
            prev_sys_100ns: s,
            peak_ram_mb: ram,
        }
    }

    pub fn sample(&mut self) -> (f64, f64) {
        let (cpu_pct, ram_mb) =
            win_sys::read_self_cpu_and_ram(&mut self.prev_proc_100ns, &mut self.prev_sys_100ns);
        if ram_mb > self.peak_ram_mb {
            self.peak_ram_mb = ram_mb;
        }
        (cpu_pct, (self.peak_ram_mb * 100.0).round() / 100.0)
    }
}

impl Default for SelfTelemetry {
    fn default() -> Self {
        Self::new()
    }
}
