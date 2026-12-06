//! Raspberry Pi host status for /projects/system-monitoring/ (reads /proc,
//! statvfs and the vmstat log the host writes to /JLOG).

use std::path::Path;

pub struct Snapshot {
    pub cpu_percent: f64,
    pub memory_percent: f64,
    pub memory_used_gb: f64,
    pub memory_total_gb: f64,
    pub disk_percent: f64,
    pub disk_used_gb: f64,
    pub disk_total_gb: f64,
    pub net_sent_mb: f64,
    pub net_recv_mb: f64,
    pub uptime: String,
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

pub fn round(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor).round() / factor
}

fn cpu_percent(vmstat_log: &Path) -> f64 {
    let Ok(content) = std::fs::read_to_string(vmstat_log) else { return 0.0 };
    let lines: Vec<&str> = content.lines().collect();
    if lines.len() < 3 {
        return 0.0;
    }
    let fields: Vec<&str> = lines[lines.len() - 1].split_whitespace().collect();
    if fields.len() < 17 {
        return 0.0;
    }
    let us: f64 = fields[fields.len() - 5].parse().unwrap_or(0.0);
    let sy: f64 = fields[fields.len() - 4].parse().unwrap_or(0.0);
    us + sy
}

fn memory() -> (f64, f64, f64) {
    let Ok(content) = std::fs::read_to_string("/proc/meminfo") else { return (0.0, 0.0, 1.0) };
    let field = |name: &str| -> f64 {
        content
            .lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            * 1024.0
    };
    let total = field("MemTotal:");
    let available = field("MemAvailable:");
    let used = total - available;
    let percent = if total > 0.0 { used / total * 100.0 } else { 0.0 };
    (percent, used / GB, total / GB)
}

fn disk() -> (f64, f64, f64) {
    let path = std::ffi::CString::new("/").unwrap();
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return (0.0, 0.0, 1.0);
    }
    let frsize = stat.f_frsize as f64;
    let total = stat.f_blocks as f64 * frsize;
    let used = (stat.f_blocks as f64 - stat.f_bfree as f64) * frsize;
    let percent = if total > 0.0 { used / total * 100.0 } else { 0.0 };
    (percent, used / GB, total / GB)
}

fn network() -> (f64, f64) {
    let Ok(content) = std::fs::read_to_string("/proc/net/dev") else { return (0.0, 0.0) };
    for line in content.lines().skip(2) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() > 9 {
            let name = parts[0].trim_end_matches(':');
            if name == "eth0" || name == "wlan0" {
                let recv: f64 = parts[1].parse().unwrap_or(0.0);
                let sent: f64 = parts[9].parse().unwrap_or(0.0);
                return (sent / 1048576.0, recv / 1048576.0);
            }
        }
    }
    (0.0, 0.0)
}

/// Same wording as `uptime -p`, e.g. "up 3 days, 2 hours, 5 minutes".
pub fn format_uptime(seconds: u64) -> String {
    let minutes_total = seconds / 60;
    let weeks = minutes_total / (60 * 24 * 7);
    let days = (minutes_total / (60 * 24)) % 7;
    let hours = (minutes_total / 60) % 24;
    let minutes = minutes_total % 60;
    let mut parts = Vec::new();
    let mut push = |n: u64, unit: &str| {
        if n > 0 {
            parts.push(format!("{n} {unit}{}", if n == 1 { "" } else { "s" }));
        }
    };
    push(weeks, "week");
    push(days, "day");
    push(hours, "hour");
    push(minutes, "minute");
    if parts.is_empty() { "up 0 minutes".to_string() } else { format!("up {}", parts.join(", ")) }
}

fn uptime() -> String {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|c| c.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()))
        .map(|s| format_uptime(s as u64))
        .unwrap_or_else(|| "Unknown".to_string())
}

pub fn snapshot(vmstat_log: &Path) -> Snapshot {
    let (memory_percent, memory_used_gb, memory_total_gb) = memory();
    let (disk_percent, disk_used_gb, disk_total_gb) = disk();
    let (net_sent_mb, net_recv_mb) = network();
    Snapshot {
        cpu_percent: cpu_percent(vmstat_log),
        memory_percent,
        memory_used_gb,
        memory_total_gb,
        disk_percent,
        disk_used_gb,
        disk_total_gb,
        net_sent_mb,
        net_recv_mb,
        uptime: uptime(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn uptime_wording() {
        assert_eq!(super::format_uptime(3 * 86400 + 2 * 3600 + 5 * 60), "up 3 days, 2 hours, 5 minutes");
        assert_eq!(super::format_uptime(8 * 86400 + 60), "up 1 week, 1 day, 1 minute");
    }
}
