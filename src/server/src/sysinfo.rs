//! Raspberry Pi host status for the admin server page (/admin/system/) and
//! the scheduler's 5-minute samples. Everything comes from the kernel: the
//! containers share the host kernel, so /proc/stat, /proc/meminfo,
//! /proc/loadavg, /proc/uptime and the thermal sensors in /sys describe the
//! whole Pi. Network counters and processes are the container's own.

use std::path::Path;
use std::time::Duration;

/// Jiffies spent in all states and in idle (idle + iowait) since boot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CpuTimes {
    pub total: u64,
    pub idle: u64,
}

pub fn parse_cpu_times(stat: &str) -> Option<CpuTimes> {
    let line = stat.lines().find(|l| l.starts_with("cpu "))?;
    let values: Vec<u64> = line.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
    if values.len() < 4 {
        return None;
    }
    // user nice system idle iowait irq softirq steal (guest is inside user).
    let total = values.iter().take(8).sum();
    let idle = values[3] + values.get(4).copied().unwrap_or(0);
    Some(CpuTimes { total, idle })
}

pub fn cpu_times() -> Option<CpuTimes> {
    parse_cpu_times(&std::fs::read_to_string("/proc/stat").ok()?)
}

/// Busy share between two readings, in percent.
pub fn cpu_busy(before: CpuTimes, after: CpuTimes) -> Option<f64> {
    let total = after.total.checked_sub(before.total)?;
    let idle = after.idle.checked_sub(before.idle)?;
    (total > 0).then(|| (total.saturating_sub(idle)) as f64 / total as f64 * 100.0)
}

/// CPU use over `window` (all cores together).
pub async fn cpu_percent(window: Duration) -> Option<f64> {
    let before = cpu_times()?;
    tokio::time::sleep(window).await;
    cpu_busy(before, cpu_times()?)
}

pub fn cpu_cores(stat: &str) -> usize {
    stat.lines().filter(|l| l.starts_with("cpu") && l.as_bytes().get(3).is_some_and(u8::is_ascii_digit)).count()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    pub one: f64,
    pub five: f64,
    pub fifteen: f64,
    pub running: u32,
    pub tasks: u32,
}

pub fn parse_loadavg(s: &str) -> Option<Load> {
    let mut parts = s.split_whitespace();
    let mut next = || parts.next();
    let one = next()?.parse().ok()?;
    let five = next()?.parse().ok()?;
    let fifteen = next()?.parse().ok()?;
    let (running, tasks) = next()?.split_once('/')?;
    Some(Load { one, five, fifteen, running: running.parse().ok()?, tasks: tasks.parse().ok()? })
}

pub fn load() -> Option<Load> {
    parse_loadavg(&std::fs::read_to_string("/proc/loadavg").ok()?)
}

/// Bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

impl Memory {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
    pub fn percent(&self) -> f64 {
        percent(self.used(), self.total)
    }
    pub fn swap_used(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_free)
    }
}

pub fn parse_meminfo(s: &str) -> Option<Memory> {
    let field = |name: &str| -> Option<u64> {
        s.lines().find(|l| l.starts_with(name))?.split_whitespace().nth(1)?.parse::<u64>().ok().map(|kb| kb * 1024)
    };
    Some(Memory {
        total: field("MemTotal:")?,
        available: field("MemAvailable:")?,
        swap_total: field("SwapTotal:").unwrap_or(0),
        swap_free: field("SwapFree:").unwrap_or(0),
    })
}

pub fn memory() -> Option<Memory> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

pub fn percent(part: u64, whole: u64) -> f64 {
    if whole > 0 { part as f64 / whole as f64 * 100.0 } else { 0.0 }
}

/// One mounted file system, in bytes. `available` is what non-root
/// processes may still write (`df` "Avail").
#[derive(Clone, Debug)]
pub struct Disk {
    pub label: String,
    pub path: String,
    pub total: u64,
    pub used: u64,
    pub available: u64,
    fsid: u64,
}

impl Disk {
    pub fn percent(&self) -> f64 {
        // Same as df: used / (used + avail).
        percent(self.used, self.used + self.available)
    }
}

pub fn disk(label: &str, path: &Path) -> Option<Disk> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let frsize = stat.f_frsize as u64;
    let total = stat.f_blocks as u64 * frsize;
    let used = (stat.f_blocks as u64).saturating_sub(stat.f_bfree as u64) * frsize;
    let available = stat.f_bavail as u64 * frsize;
    #[allow(clippy::unnecessary_cast)]
    let fsid = stat.f_fsid as u64;
    Some(Disk { label: label.to_string(), path: path.display().to_string(), total, used, available, fsid })
}

/// The file systems behind `paths`, each once (bind mounts of the same SD
/// card show up as one entry, under the first label).
pub fn disks(paths: &[(&str, &Path)]) -> Vec<Disk> {
    let mut out: Vec<Disk> = Vec::new();
    for (label, path) in paths {
        if let Some(d) = disk(label, path) {
            match out.iter_mut().find(|o| o.fsid == d.fsid && o.total == d.total) {
                Some(existing) => existing.label = format!("{}, {}", existing.label, d.label),
                None => out.push(d),
            }
        }
    }
    out
}

/// SoC temperature in °C: the `cpu-thermal` zone, else the first zone.
pub fn temperature_c() -> Option<f64> {
    let mut zones: Vec<_> = std::fs::read_dir("/sys/class/thermal").ok()?.flatten().map(|e| e.path()).collect();
    zones.retain(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("thermal_zone")));
    zones.sort();
    let read = |p: &Path| std::fs::read_to_string(p.join("temp")).ok()?.trim().parse::<f64>().ok().map(|m| m / 1000.0);
    let cpu = zones.iter().find(|z| std::fs::read_to_string(z.join("type")).is_ok_and(|t| t.contains("cpu")));
    cpu.and_then(|z| read(z)).or_else(|| zones.first().and_then(|z| read(z)))
}

/// Current and maximum frequency of CPU 0 in MHz.
pub fn cpu_freq_mhz() -> Option<(f64, Option<f64>)> {
    let dir = Path::new("/sys/devices/system/cpu/cpu0/cpufreq");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok()?.trim().parse::<f64>().ok().map(|khz| khz / 1000.0);
    Some((read("scaling_cur_freq")?, read("cpuinfo_max_freq")))
}

/// Raspberry Pi under-voltage alarm (`rpi_volt` hwmon); None when the
/// sensor is not exposed.
pub fn undervoltage() -> Option<bool> {
    for entry in std::fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let path = entry.path();
        if std::fs::read_to_string(path.join("name")).is_ok_and(|n| n.trim() == "rpi_volt") {
            return std::fs::read_to_string(path.join("in0_lcrit_alarm")).ok().map(|v| v.trim() == "1");
        }
    }
    None
}

#[derive(Clone, Debug, Default)]
pub struct HostInfo {
    pub model: String,
    pub cores: usize,
    pub kernel: String,
    pub arch: &'static str,
}

/// "Model" line of the Raspberry Pi kernel's /proc/cpuinfo, else the CPU name.
pub fn parse_model(cpuinfo: &str) -> String {
    let value = |key: &str| {
        cpuinfo
            .lines()
            .find(|l| l.split(':').next().is_some_and(|k| k.trim() == key))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    value("Model").or_else(|| value("model name")).or_else(|| value("Hardware")).unwrap_or_default()
}

pub fn host_info() -> HostInfo {
    let stat = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    HostInfo {
        model: parse_model(&std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default()),
        cores: cpu_cores(&stat).max(1),
        kernel: std::fs::read_to_string("/proc/sys/kernel/osrelease").map(|s| s.trim().to_string()).unwrap_or_default(),
        arch: std::env::consts::ARCH,
    }
}

/// Seconds since the host booted.
pub fn uptime_secs() -> Option<f64> {
    std::fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()
}

/// This process: resident memory (bytes), threads, seconds since it started.
#[derive(Clone, Copy, Debug, Default)]
pub struct Process {
    pub rss: u64,
    pub threads: u64,
    pub running_secs: Option<u64>,
}

pub fn process() -> Process {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| status.lines().find(|l| l.starts_with(name)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok());
    // Field 22 of /proc/self/stat is the start time in clock ticks after boot;
    // the command name (field 2) may hold spaces, so count after its ')'.
    let started_ticks = std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|s| s.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(19)?.parse::<u64>().ok()));
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let running_secs = match (started_ticks, uptime_secs()) {
        (Some(start), Some(up)) if ticks > 0 => Some((up - start as f64 / ticks as f64).max(0.0) as u64),
        _ => None,
    };
    Process { rss: field("VmRSS:").unwrap_or(0) * 1024, threads: field("Threads:").unwrap_or(0), running_secs }
}

/// Bytes received and sent by this container (all interfaces but lo).
pub fn parse_net_dev(s: &str) -> (u64, u64) {
    s.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            if name.trim() == "lo" {
                return None;
            }
            let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            Some((*v.first()?, *v.get(8)?))
        })
        .fold((0, 0), |(r, t), (a, b)| (r + a, t + b))
}

pub fn container_net() -> Option<(u64, u64)> {
    Some(parse_net_dev(&std::fs::read_to_string("/proc/net/dev").ok()?))
}

/// 1536 -> "1.5 KB"; binary units like `free -h`.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Seconds as "3일 2시간", "5시간 12분", "4분" (two largest units).
pub fn duration_ko(seconds: u64) -> String {
    let (d, h, m) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    match (d, h, m) {
        (0, 0, 0) => format!("{}초", seconds),
        (0, 0, m) => format!("{m}분"),
        (0, h, 0) => format!("{h}시간"),
        (0, h, m) => format!("{h}시간 {m}분"),
        (d, 0, _) => format!("{d}일"),
        (d, h, _) => format!("{d}일 {h}시간"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_files() {
        let stat = "cpu  100 5 50 800 20 3 2 0 0 0\ncpu0 50 2 25 400 10 1 1 0 0 0\ncpu1 50 3 25 400 10 2 1 0 0 0\nintr 1\n";
        assert_eq!(parse_cpu_times(stat), Some(CpuTimes { total: 980, idle: 820 }));
        assert_eq!(cpu_cores(stat), 2);
        let later = CpuTimes { total: 1080, idle: 870 };
        assert_eq!(cpu_busy(CpuTimes { total: 980, idle: 820 }, later), Some(50.0));
        assert_eq!(cpu_busy(later, later), None);

        let load = parse_loadavg("0.52 0.58 0.59 2/389 12345\n").unwrap();
        assert_eq!((load.one, load.fifteen, load.running, load.tasks), (0.52, 0.59, 2, 389));

        let mem =
            parse_meminfo("MemTotal:  4000000 kB\nMemFree: 100 kB\nMemAvailable:  3000000 kB\nSwapTotal: 1000 kB\nSwapFree: 250 kB\n")
                .unwrap();
        assert_eq!(mem.used(), 1_000_000 * 1024);
        assert_eq!(mem.percent(), 25.0);
        assert_eq!(mem.swap_used(), 750 * 1024);

        let net = "Inter-|   Receive\n face |bytes\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  eth0: 2048 10 0 0 0 0 0 0 1024 8 0 0 0 0 0 0\n";
        assert_eq!(parse_net_dev(net), (2048, 1024));

        assert_eq!(
            parse_model("processor\t: 0\nHardware\t: BCM2835\nModel\t\t: Raspberry Pi 4 Model B Rev 1.4\n"),
            "Raspberry Pi 4 Model B Rev 1.4"
        );
        assert_eq!(parse_model("model name\t: Intel(R) Xeon\n"), "Intel(R) Xeon");
    }

    #[test]
    fn formats() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(3 * 1024 * 1024 * 1024), "3.0 GB");
        assert_eq!(bytes(250 * 1024 * 1024), "250 MB");
        assert_eq!(duration_ko(3 * 86400 + 2 * 3600 + 5 * 60), "3일 2시간");
        assert_eq!(duration_ko(5 * 3600 + 12 * 60), "5시간 12분");
        assert_eq!(duration_ko(240), "4분");
        assert_eq!(duration_ko(42), "42초");
    }
}
