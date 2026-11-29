use super::Process;
use std::collections::HashSet;
use std::fs::read_to_string;
use std::process::Command;

fn nth_u64(s: &str, n: usize) -> Option<u64> {
    s.split_whitespace().nth(n)?.parse().ok()
}

pub fn get_cpu_ticks() -> (u64, u64) {
    let stat = read_to_string("/proc/stat").unwrap_or_default();
    let v: Vec<u64> = stat
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .skip(1)
        .filter_map(|x| x.parse().ok())
        .collect();

    if v.len() >= 5 { (v[3] + v[4], v.iter().sum()) } else { (0, 0) }
}

pub fn get_cpu_name() -> String {
    read_to_string("/proc/cpuinfo")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("model name"))
        .and_then(|l| l.split(':').nth(1))
        .map_or_else(|| "Unknown CPU".to_string(), |n| n.trim().to_string())
}

pub fn get_gpu_name() -> String {
    Command::new("lspci")
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find(|l| l.contains("VGA compatible controller") || l.contains("3D controller"))
                .and_then(|l| l.split(':').nth(2))
                .map(|n| n.trim().to_string())
        })
        .unwrap_or_else(|| "Unknown GPU".to_string())
}

pub fn get_ram_info() -> (u32, u32) {
    let meminfo = read_to_string("/proc/meminfo").unwrap_or_default();
    let field = |key: &str| {
        meminfo
            .lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| nth_u64(l, 1))
            .unwrap_or(0)
    };
    let total = field("MemTotal:");
    let available = field("MemAvailable:");
    ((total.saturating_sub(available) / 1024) as u32, (total / 1024) as u32)
}

fn gpu_time_ns(pid: u32) -> u64 {
    let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return 0;
    };

    let mut clients = HashSet::new();
    let mut total = 0;
    for fd in fds.flatten() {
        if !std::fs::read_link(fd.path()).is_ok_and(|t| t.starts_with("/dev/dri")) {
            continue;
        }
        let Ok(info) = read_to_string(format!("/proc/{pid}/fdinfo/{}", fd.file_name().to_string_lossy())) else {
            continue;
        };
        let Some(client) = info.lines().find_map(|l| l.strip_prefix("drm-client-id:")) else {
            continue;
        };
        if clients.insert(client.trim().to_string()) {
            total += info
                .lines()
                .filter(|l| l.starts_with("drm-engine-") && !l.starts_with("drm-engine-capacity"))
                .filter_map(|l| nth_u64(l, 1))
                .sum::<u64>();
        }
    }
    total
}

pub fn list_processes() -> Vec<Process> {
    let ns_per_tick = 1_000_000_000 / unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };

    entries
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let read = |file: &str| read_to_string(format!("/proc/{pid}/{file}"));

            let name = read("comm").ok()?.trim().to_string();
            let ram_mb = read("statm")
                .ok()
                .and_then(|s| nth_u64(&s, 1))
                .map_or(0, |pages| (pages * 4 / 1024) as u32);
            let stat = read("stat").unwrap_or_default();
            let cpu_ticks = stat.rfind(')').map_or(0, |i| {
                let rest = &stat[i + 1..];
                nth_u64(rest, 11).unwrap_or(0) + nth_u64(rest, 12).unwrap_or(0)
            });

            Some(Process {
                pid,
                name,
                ram_mb,
                cpu_time_ns: cpu_ticks * ns_per_tick,
                gpu_time_ns: gpu_time_ns(pid),
                ..Default::default()
            })
        })
        .collect()
}
