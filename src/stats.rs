#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

use std::cmp::Reverse;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Ram,
    Cpu,
    Gpu,
}

impl SortMode {
    pub fn toggle(&mut self) {
        *self = match self {
            SortMode::Ram => SortMode::Cpu,
            SortMode::Cpu => SortMode::Gpu,
            SortMode::Gpu => SortMode::Ram,
        };
    }

    pub fn label(self) -> &'static str {
        match self {
            SortMode::Ram => "RAM",
            SortMode::Cpu => "CPU",
            SortMode::Gpu => "GPU",
        }
    }
}

#[derive(Default)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub ram_mb: u32,
    pub cpu_time_ns: u64,
    pub gpu_time_ns: u64,
    pub cpu_percent: f32,
    pub gpu_percent: f32,
}

pub fn sort_processes(processes: &mut [Process], mode: SortMode) {
    match mode {
        SortMode::Ram => processes.sort_by_key(|p| Reverse(p.ram_mb)),
        SortMode::Cpu => processes.sort_by(|a, b| {
            b.cpu_percent.total_cmp(&a.cpu_percent).then(b.ram_mb.cmp(&a.ram_mb))
        }),
        SortMode::Gpu => processes.sort_by(|a, b| {
            b.gpu_percent.total_cmp(&a.gpu_percent).then(b.ram_mb.cmp(&a.ram_mb))
        }),
    }
}

pub fn cpu_count() -> usize {
    match unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) } {
        n if n > 0 => n as usize,
        _ => 1,
    }
}

pub fn get_app_ram_mb() -> f64 {
    let divisor = if cfg!(target_os = "macos") { 1024.0 * 1024.0 } else { 1024.0 };
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } == 0 {
        usage.ru_maxrss as f64 / divisor
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_ram_mb() {
        assert!(get_app_ram_mb() > 0.0);
    }

    #[test]
    fn test_cpu_count() {
        assert!(cpu_count() >= 1);
    }
}
