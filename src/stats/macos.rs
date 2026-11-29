use super::Process;
use std::collections::HashMap;
use std::ffi::CStr;
use std::process::Command;

fn sysctl(name: &CStr, buf: &mut [u8]) -> Option<usize> {
    let mut size = buf.len();
    let rc = unsafe {
        libc::sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0)
    };
    (rc == 0).then_some(size)
}

pub fn get_cpu_name() -> String {
    let mut buf = [0u8; 128];
    sysctl(c"machdep.cpu.brand_string", &mut buf)
        .and_then(|n| std::str::from_utf8(&buf[..n.saturating_sub(1)]).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| "Apple Silicon / Intel".to_string(), str::to_string)
}

pub fn get_gpu_name() -> String {
    Command::new("ioreg")
        .args(["-r", "-d", "1", "-c", "IOGPU"])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.trim().strip_prefix("\"model\" ="))
                .map(|v| v.trim().trim_matches('"').to_string())
                .find(|v| !v.is_empty())
        })
        .unwrap_or_else(|| {
            let cpu = get_cpu_name();
            if cpu.starts_with("Apple M") { format!("{cpu} GPU") } else { "Apple GPU".to_string() }
        })
}

pub fn get_ram_info() -> (u32, u32) {
    let mut buf = [0u8; 8];
    let total = sysctl(c"hw.memsize", &mut buf).map_or(0, |_| u64::from_ne_bytes(buf));

    let page_size = match unsafe { libc::sysconf(libc::_SC_PAGESIZE) } {
        ps if ps > 0 => ps as u64,
        _ => 4096,
    };

    let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    #[allow(deprecated)]
    let rc = unsafe {
        libc::host_statistics64(libc::mach_host_self(), libc::HOST_VM_INFO64, (&raw mut vm).cast(), &mut count)
    };
    let used = if rc == libc::KERN_SUCCESS {
        (vm.active_count as u64 + vm.wire_count as u64 + vm.compressor_page_count as u64) * page_size
    } else {
        0
    };

    ((used >> 20) as u32, (total >> 20) as u32)
}

pub fn get_cpu_ticks() -> (u64, u64) {
    let mut info: libc::host_cpu_load_info_data_t = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    #[allow(deprecated)]
    let rc = unsafe {
        libc::host_statistics(libc::mach_host_self(), libc::HOST_CPU_LOAD_INFO, (&raw mut info).cast(), &mut count)
    };
    if rc != libc::KERN_SUCCESS {
        return (0, 0);
    }

    let ticks = |state: libc::c_int| info.cpu_ticks[state as usize] as u64;
    let idle = ticks(libc::CPU_STATE_IDLE);
    (idle, idle + ticks(libc::CPU_STATE_USER) + ticks(libc::CPU_STATE_SYSTEM) + ticks(libc::CPU_STATE_NICE))
}

fn parse_cpu_time(s: &str) -> u64 {
    let (days, time) = s
        .split_once('-')
        .map_or((0.0, s), |(d, t)| (d.parse().unwrap_or(0.0), t));
    let secs = time
        .split(':')
        .fold(0.0, |acc, part| acc * 60.0 + part.parse::<f64>().unwrap_or(0.0));
    ((days * 86400.0 + secs) * 1e9).round() as u64
}

fn gpu_times() -> HashMap<u32, u64> {
    let mut times = HashMap::new();
    let Ok(output) = Command::new("ioreg").args(["-r", "-l", "-c", "IOGPUDeviceUserClient"]).output() else {
        return times;
    };

    for block in String::from_utf8_lossy(&output.stdout).split("+-o ") {
        let Some(pid) = block
            .split("\"IOUserClientCreator\" = \"pid ")
            .nth(1)
            .and_then(|s| s.split(',').next()?.parse::<u32>().ok())
        else {
            continue;
        };
        let ns: u64 = block
            .split("\"accumulatedGPUTime\"=")
            .skip(1)
            .filter_map(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u64>().ok())
            .sum();
        *times.entry(pid).or_default() += ns;
    }
    times
}

pub fn list_processes() -> Vec<Process> {
    let Ok(output) = Command::new("ps").args(["-axo", "pid,rss,time,comm"]).output() else {
        return Vec::new();
    };

    let gpu = gpu_times();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            let ram_mb = parts.next()?.parse::<u32>().unwrap_or(0) / 1024;
            let cpu_time_ns = parse_cpu_time(parts.next()?);
            let comm = parts.collect::<Vec<_>>().join(" ");
            let name = comm.rsplit('/').next().filter(|n| !n.is_empty())?.to_string();
            let gpu_time_ns = gpu.get(&pid).copied().unwrap_or(0);
            Some(Process { pid, name, ram_mb, cpu_time_ns, gpu_time_ns, ..Default::default() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cpu_time() {
        assert_eq!(parse_cpu_time("0:00.15"), 150_000_000);
        assert_eq!(parse_cpu_time("1:23.45"), 83_450_000_000);
        assert_eq!(parse_cpu_time("1:02:03"), 3_723_000_000_000);
        assert_eq!(parse_cpu_time("1-00:00:01"), 86_401_000_000_000);
    }

    #[test]
    fn test_gpu_times_window_server() {
        assert!(gpu_times().values().any(|&ns| ns > 0));
    }

    #[test]
    fn test_cpu_ticks_positive() {
        let (idle, total) = get_cpu_ticks();
        assert!(total > 0 && idle <= total);
    }

    #[test]
    fn test_ram_info_positive() {
        let (used, total) = get_ram_info();
        assert!(total > 0 && used <= total);
    }
}
