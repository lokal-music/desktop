use std::time::Instant;
use sysinfo::{Pid, ProcessesToUpdate, System};

#[derive(Debug, Clone)]
pub struct RuntimeTelemetry {
    pub process_start: Instant,
    pub db_load_ms: f64,
    pub window_open_ms: f64,
    pub last_scan_ms: Option<u64>,
    pub last_scan_count: usize,
    pub rss_mib: f64,
    pub existing_db_attached: bool,
    pub db_path_display: String,
}

impl RuntimeTelemetry {
    pub fn new(process_start: Instant) -> Self {
        Self {
            process_start,
            db_load_ms: 0.0,
            window_open_ms: 0.0,
            last_scan_ms: None,
            last_scan_count: 0,
            rss_mib: 0.0,
            existing_db_attached: false,
            db_path_display: String::new(),
        }
    }

    pub fn refresh_memory(&mut self) {
        let pid = Pid::from_u32(std::process::id());
        if let Ok(mut sys) = System::new() {
            sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
            if let Some(proc_info) = sys.process(pid) {
                self.rss_mib = proc_info.memory() as f64 / (1024.0 * 1024.0);
            }
        }
    }
}
