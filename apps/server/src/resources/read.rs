//! Reads this machine's gauges and counters from `/proc` and `/sys`.
//!
//! Every reader is a plain file read; a file that is missing or can't be
//! parsed leaves its value at `None`, so the same code runs on any Linux box.

use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

/// Time the CPUs spent, summed over every core, in clock ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CpuTimes {
    /// Every state.
    pub(crate) total: u64,
    /// Idle and waiting on I/O.
    pub(crate) idle: u64,
}

/// An energy counter that wraps around at `range`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Energy {
    /// Energy used so far, in microjoules.
    pub(crate) microjoules: u64,
    /// Value the counter wraps at, in microjoules.
    pub(crate) range: u64,
}

/// Memory and swap, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Memory {
    /// Installed memory.
    pub(crate) total: u64,
    /// Memory programs can still get without swapping.
    pub(crate) available: u64,
    /// Swap space.
    pub(crate) swap_total: u64,
    /// Unused swap space.
    pub(crate) swap_free: u64,
}

/// Space on one mounted file system, in bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mount {
    /// Where it is mounted.
    pub(crate) path: String,
    /// Space in use.
    pub(crate) used: u64,
    /// Size of the file system.
    pub(crate) total: u64,
}

/// Everything read at one instant: gauges as they are, counters as running totals.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Reading {
    /// CPU time counters.
    pub(crate) cpu: Option<CpuTimes>,
    /// One-minute load average.
    pub(crate) load1: Option<f64>,
    /// Mean current frequency over every core, in MHz.
    pub(crate) cpu_freq_mhz: Option<f64>,
    /// CPU package temperature, in °C.
    pub(crate) cpu_temp_c: Option<f64>,
    /// First `NVMe` drive's temperature, in °C.
    pub(crate) nvme_temp_c: Option<f64>,
    /// Time the GPU spent idle (RC6) since boot, in ms.
    pub(crate) gpu_idle_ms: Option<u64>,
    /// GPU's current frequency, in MHz.
    pub(crate) gpu_freq_mhz: Option<f64>,
    /// CPU package energy counter (RAPL).
    pub(crate) package_energy: Option<Energy>,
    /// Integrated GPU energy counter (RAPL `uncore`).
    pub(crate) gpu_energy: Option<Energy>,
    /// Memory and swap.
    pub(crate) memory: Option<Memory>,
    /// Bytes read from and written to whole disks since boot.
    pub(crate) disk_bytes: Option<(u64, u64)>,
    /// Bytes received and sent on the counted interfaces since boot.
    pub(crate) net_bytes: Option<(u64, u64)>,
    /// Seconds since boot.
    pub(crate) uptime_secs: Option<f64>,
}

/// Reads [`Reading`]s from the files under `root`.
#[derive(Clone, Debug)]
pub(crate) struct Reader {
    /// Where `/proc` and `/sys` are: `/` except in tests.
    root: PathBuf,
    /// Interfaces counted in the traffic; empty means every one but `lo`.
    interfaces: Vec<String>,
}

impl Reader {
    /// A reader of the files under `root`, counting traffic on `interfaces`.
    pub(crate) fn new(root: impl Into<PathBuf>, interfaces: Vec<String>) -> Self {
        Self {
            root: root.into(),
            interfaces,
        }
    }

    /// `relative` under the root.
    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative.trim_start_matches('/'))
    }

    /// Contents of `relative`, if it can be read.
    fn text(&self, relative: &str) -> Option<String> {
        fs::read_to_string(self.path(relative)).ok()
    }

    /// Reads everything at once.
    pub(crate) fn read(&self) -> Reading {
        let (gpu_idle_ms, gpu_freq_mhz) = self.gpu();
        let (cpu_temp_c, nvme_temp_c) = self.temperatures();
        Reading {
            cpu: self.text("/proc/stat").as_deref().and_then(parse_cpu_times),
            load1: self.text("/proc/loadavg").as_deref().and_then(first_number),
            cpu_freq_mhz: self.cpu_freq_mhz(),
            cpu_temp_c,
            nvme_temp_c,
            gpu_idle_ms,
            gpu_freq_mhz,
            package_energy: self.energy("/sys/class/powercap/intel-rapl:0"),
            gpu_energy: self.uncore_zone().and_then(|zone| self.energy(&zone)),
            memory: self
                .text("/proc/meminfo")
                .as_deref()
                .and_then(parse_meminfo),
            disk_bytes: self
                .text("/proc/diskstats")
                .as_deref()
                .and_then(parse_diskstats),
            net_bytes: self
                .text("/proc/net/dev")
                .as_deref()
                .and_then(|text| parse_net_dev(text, &self.interfaces)),
            uptime_secs: self.text("/proc/uptime").as_deref().and_then(first_number),
        }
    }

    /// This machine's name.
    pub(crate) fn hostname(&self) -> Option<String> {
        self.text("/proc/sys/kernel/hostname")
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
    }

    /// Space used on each of `mounts`; one that can't be read is left out.
    pub(crate) fn mounts(&self, mounts: &[String]) -> Vec<Mount> {
        mounts
            .iter()
            .filter_map(|mount| {
                let stats = rustix::fs::statvfs(self.path(mount)).ok()?;
                let total = stats.f_blocks.saturating_mul(stats.f_frsize);
                let free = stats.f_bfree.saturating_mul(stats.f_frsize);
                Some(Mount {
                    path: mount.clone(),
                    used: total.saturating_sub(free),
                    total,
                })
            })
            .collect()
    }

    /// Names of the entries in `relative`, sorted.
    fn entries(&self, relative: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.path(relative))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    /// Mean of every core's current frequency, in MHz.
    fn cpu_freq_mhz(&self) -> Option<f64> {
        let base = "/sys/devices/system/cpu";
        let khz: Vec<f64> = self
            .entries(base)
            .iter()
            .filter(|name| is_numbered(name, "cpu"))
            .filter_map(|name| {
                self.text(&format!("{base}/{name}/cpufreq/scaling_cur_freq"))
                    .as_deref()
                    .and_then(first_number)
            })
            .collect();
        mean(&khz).map(|value| value / 1000.0)
    }

    /// CPU package and first `NVMe` temperatures, in °C, from hwmon.
    fn temperatures(&self) -> (Option<f64>, Option<f64>) {
        let base = "/sys/class/hwmon";
        let (mut cpu, mut nvme) = (None, None);
        for entry in self.entries(base) {
            let driver = self.text(&format!("{base}/{entry}/name"));
            let slot = match driver.as_deref().map(str::trim) {
                Some("coretemp" | "k10temp") => &mut cpu,
                Some("nvme") => &mut nvme,
                _ => continue,
            };
            if slot.is_none() {
                *slot = self
                    .text(&format!("{base}/{entry}/temp1_input"))
                    .as_deref()
                    .and_then(first_number)
                    .map(|millidegrees| millidegrees / 1000.0);
            }
        }
        (cpu, nvme)
    }

    /// GPU idle time (ms) and frequency (MHz), from the i915 or xe driver.
    fn gpu(&self) -> (Option<u64>, Option<f64>) {
        let base = "/sys/class/drm";
        for card in self
            .entries(base)
            .iter()
            .filter(|name| is_numbered(name, "card"))
        {
            let card = format!("{base}/{card}");
            // i915, then xe.
            let idle = [
                "gt/gt0/rc6_residency_ms",
                "device/tile0/gt0/gtidle/idle_residency_ms",
            ]
            .iter()
            .find_map(|file| self.integer(&format!("{card}/{file}")));
            let Some(idle) = idle else { continue };
            let freq = ["gt_act_freq_mhz", "device/tile0/gt0/freq0/act_freq"]
                .iter()
                .find_map(|file| {
                    self.text(&format!("{card}/{file}"))
                        .as_deref()
                        .and_then(first_number)
                });
            return (Some(idle), freq);
        }
        (None, None)
    }

    /// The RAPL sub-zone that measures the integrated GPU, if any.
    fn uncore_zone(&self) -> Option<String> {
        let base = "/sys/class/powercap";
        self.entries(base)
            .into_iter()
            .filter(|name| name.starts_with("intel-rapl:0:"))
            .map(|name| format!("{base}/{name}"))
            .find(|zone| {
                self.text(&format!("{zone}/name")).as_deref().map(str::trim) == Some("uncore")
            })
    }

    /// The energy counter of a RAPL zone; `None` without read access.
    fn energy(&self, zone: &str) -> Option<Energy> {
        Some(Energy {
            microjoules: self.integer(&format!("{zone}/energy_uj"))?,
            range: self.integer(&format!("{zone}/max_energy_range_uj"))?,
        })
    }

    /// `relative` read as one whole number.
    fn integer(&self, relative: &str) -> Option<u64> {
        self.text(relative)?.trim().parse().ok()
    }
}

/// Whether `name` is `prefix` followed by digits only, like `cpu3` or `card0`.
fn is_numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Mean of `values`, if there are any.
fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "a count of CPU cores")]
    let count = values.len() as f64;
    Some(values.iter().sum::<f64>() / count)
}

/// First whitespace-separated number in `text`.
pub(crate) fn first_number(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// CPU time counters from `/proc/stat`'s first line.
pub(crate) fn parse_cpu_times(stat: &str) -> Option<CpuTimes> {
    let line = stat.lines().find(|line| line.starts_with("cpu "))?;
    let values: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    // user nice system idle iowait irq softirq steal; guest time is already in user.
    let total = values.iter().take(8).sum();
    let idle = values.get(3)? + values.get(4).copied().unwrap_or(0);
    Some(CpuTimes { total, idle })
}

/// Memory and swap from `/proc/meminfo`, which counts in kB.
pub(crate) fn parse_meminfo(meminfo: &str) -> Option<Memory> {
    let field = |key: &str| -> Option<u64> {
        let line = meminfo.lines().find(|line| line.starts_with(key))?;
        let kilobytes: u64 = line
            .get(key.len()..)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        Some(kilobytes * 1024)
    };
    Some(Memory {
        total: field("MemTotal:")?,
        available: field("MemAvailable:")?,
        swap_total: field("SwapTotal:").unwrap_or(0),
        swap_free: field("SwapFree:").unwrap_or(0),
    })
}

/// Whether a block device name is a whole disk, not a partition or a virtual device.
fn is_whole_disk(name: &str) -> bool {
    let letters =
        |rest: &str| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_lowercase());
    if let Some(rest) = name.strip_prefix("nvme") {
        // nvme0n1, not nvme0n1p2.
        return rest.split_once('n').is_some_and(|(controller, namespace)| {
            is_numbered(&format!("c{controller}"), "c")
                && is_numbered(&format!("n{namespace}"), "n")
        });
    }
    ["sd", "vd", "hd", "xvd"]
        .iter()
        .any(|prefix| name.strip_prefix(prefix).is_some_and(letters))
        || is_numbered(name, "mmcblk")
}

/// Bytes read and written on whole disks, from `/proc/diskstats`.
pub(crate) fn parse_diskstats(diskstats: &str) -> Option<(u64, u64)> {
    /// `/proc/diskstats` always counts 512-byte sectors.
    const SECTOR: u64 = 512;
    let mut found = false;
    let (mut read, mut written) = (0, 0);
    for line in diskstats.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (Some(name), Some(sectors_read), Some(sectors_written)) =
            (fields.get(2), fields.get(5), fields.get(9))
        else {
            continue;
        };
        if !is_whole_disk(name) {
            continue;
        }
        let (Ok(sectors_read), Ok(sectors_written)) =
            (sectors_read.parse::<u64>(), sectors_written.parse::<u64>())
        else {
            continue;
        };
        found = true;
        read += sectors_read * SECTOR;
        written += sectors_written * SECTOR;
    }
    found.then_some((read, written))
}

/// Bytes received and sent on `interfaces` (every one but `lo` if empty), from `/proc/net/dev`.
pub(crate) fn parse_net_dev(net_dev: &str, interfaces: &[String]) -> Option<(u64, u64)> {
    let mut found = false;
    let (mut received, mut sent) = (0, 0);
    for line in net_dev.lines() {
        let Some((name, counters)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let counted = if interfaces.is_empty() {
            name != "lo"
        } else {
            interfaces.iter().any(|interface| interface == name)
        };
        if !counted {
            continue;
        }
        let fields: Vec<u64> = counters
            .split_whitespace()
            .filter_map(|field| field.parse().ok())
            .collect();
        if let (Some(rx), Some(tx)) = (fields.first(), fields.get(8)) {
            found = true;
            received += rx;
            sent += tx;
        }
    }
    found.then_some((received, sent))
}

/// Writes `contents` to `relative` under `root`, creating its folders; builds test fixtures.
#[cfg(test)]
pub(crate) fn write_fixture(
    root: &std::path::Path,
    relative: &str,
    contents: &str,
) -> std::io::Result<()> {
    let path = root.join(relative.trim_start_matches('/'));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, contents)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    /// A fresh, empty directory for `test`'s fixture files.
    fn fixture_root(test: &str) -> std::io::Result<PathBuf> {
        let dir = std::env::temp_dir().join(format!(
            "{}-{}-resources-{test}",
            env!("CARGO_PKG_NAME"),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[test]
    fn cpu_times_sum_the_first_eight_states() {
        let stat = "cpu  100 5 50 800 20 3 2 0 0 0\ncpu0 1 2 3 4 5 6 7 8 0 0\n";
        assert_eq!(
            parse_cpu_times(stat),
            Some(CpuTimes {
                total: 980,
                idle: 820
            })
        );
    }

    #[test]
    fn meminfo_counts_in_bytes() {
        let meminfo = "MemTotal:       16000 kB\nMemFree:  100 kB\nMemAvailable:    6000 kB\nSwapTotal:  2000 kB\nSwapFree:   1500 kB\n";
        assert_eq!(
            parse_meminfo(meminfo),
            Some(Memory {
                total: 16_000 * 1024,
                available: 6000 * 1024,
                swap_total: 2000 * 1024,
                swap_free: 1500 * 1024,
            })
        );
    }

    #[rstest::rstest]
    #[case("nvme0n1", true)]
    #[case("nvme0n1p2", false)]
    #[case("sda", true)]
    #[case("sda1", false)]
    #[case("mmcblk0", true)]
    #[case("mmcblk0p1", false)]
    #[case("loop0", false)]
    #[case("dm-0", false)]
    fn whole_disks_only(#[case] name: &str, #[case] whole: bool) {
        assert_eq!(is_whole_disk(name), whole, "{name}");
    }

    #[test]
    fn diskstats_sum_whole_disks_in_bytes() {
        let diskstats = "\
259 0 nvme0n1 10 0 100 0 20 0 200 0 0 0 0
259 1 nvme0n1p1 5 0 50 0 10 0 100 0 0 0 0
7 0 loop0 1 0 999 0 1 0 999 0 0 0 0
8 0 sda 1 0 4 0 1 0 8 0 0 0 0
";
        assert_eq!(parse_diskstats(diskstats), Some((104 * 512, 208 * 512)));
    }

    #[test]
    fn net_dev_skips_loopback_by_default() {
        let net_dev = "\
Inter-|   Receive                                                |  Transmit
face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0
eno1: 1000 10 0 0 0 0 0 0 300 3 0 0 0 0 0 0
    wg0: 50 1 0 0 0 0 0 0 70 1 0 0 0 0 0 0
";
        assert_eq!(parse_net_dev(net_dev, &[]), Some((1050, 370)));
        assert_eq!(parse_net_dev(net_dev, &["wg0".to_string()]), Some((50, 70)));
        assert_eq!(parse_net_dev(net_dev, &["eth9".to_string()]), None);
    }

    #[test]
    fn reads_a_whole_machine() -> std::io::Result<()> {
        let root = fixture_root("machine")?;
        let fixtures = [
            ("/proc/stat", "cpu  1 0 1 8 0 0 0 0 0 0\n"),
            ("/proc/loadavg", "0.52 0.40 0.30 1/200 1234\n"),
            ("/proc/uptime", "1036800.5 2000.0\n"),
            ("/proc/sys/kernel/hostname", "coral\n"),
            (
                "/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
                "1000000\n",
            ),
            (
                "/sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq",
                "3000000\n",
            ),
            ("/sys/devices/system/cpu/cpufreq/policy0", ""),
            ("/sys/class/hwmon/hwmon0/name", "nvme\n"),
            ("/sys/class/hwmon/hwmon0/temp1_input", "38850\n"),
            ("/sys/class/hwmon/hwmon1/name", "coretemp\n"),
            ("/sys/class/hwmon/hwmon1/temp1_input", "52000\n"),
            ("/sys/class/drm/card0/gt/gt0/rc6_residency_ms", "123456\n"),
            ("/sys/class/drm/card0/gt_act_freq_mhz", "300\n"),
            ("/sys/class/drm/card0-HDMI-A-1/status", "connected\n"),
            ("/sys/class/powercap/intel-rapl:0/energy_uj", "5000000\n"),
            (
                "/sys/class/powercap/intel-rapl:0/max_energy_range_uj",
                "262143328850\n",
            ),
            ("/sys/class/powercap/intel-rapl:0:0/name", "core\n"),
            ("/sys/class/powercap/intel-rapl:0:1/name", "uncore\n"),
            ("/sys/class/powercap/intel-rapl:0:1/energy_uj", "700\n"),
            (
                "/sys/class/powercap/intel-rapl:0:1/max_energy_range_uj",
                "1000\n",
            ),
        ];
        for (path, contents) in fixtures {
            write_fixture(&root, path, contents)?;
        }

        let reader = Reader::new(&root, Vec::new());
        let reading = reader.read();
        assert_eq!(reading.cpu, Some(CpuTimes { total: 10, idle: 8 }));
        assert_eq!(reading.load1, Some(0.52));
        assert_eq!(reading.cpu_freq_mhz, Some(2000.0));
        assert_eq!(reading.cpu_temp_c, Some(52.0));
        assert_eq!(reading.nvme_temp_c, Some(38.85));
        assert_eq!(reading.gpu_idle_ms, Some(123_456));
        assert_eq!(reading.gpu_freq_mhz, Some(300.0));
        assert_eq!(
            reading.gpu_energy,
            Some(Energy {
                microjoules: 700,
                range: 1000
            })
        );
        assert_eq!(
            reading.package_energy.map(|energy| energy.microjoules),
            Some(5_000_000)
        );
        assert_eq!(reading.uptime_secs, Some(1_036_800.5));
        assert_eq!(reading.memory, None);
        assert_eq!(reader.hostname().as_deref(), Some("coral"));
        Ok(())
    }

    #[test]
    fn an_empty_machine_reads_nothing() -> std::io::Result<()> {
        let root = fixture_root("empty")?;
        let reader = Reader::new(&root, Vec::new());
        assert_eq!(reader.read(), Reading::default());
        assert_eq!(reader.hostname(), None);
        assert_eq!(reader.mounts(&["/nonexistent".to_string()]), Vec::new());
        Ok(())
    }

    #[test]
    fn reads_space_on_a_mount() -> std::io::Result<()> {
        let root = fixture_root("mount")?;
        let mounts = Reader::new(&root, Vec::new()).mounts(&["/".to_string()]);
        let [mount] = mounts.as_slice() else {
            return Err(std::io::Error::other(format!("{mounts:?}")));
        };
        assert_eq!(mount.path, "/");
        assert!(mount.total > 0 && mount.used <= mount.total, "{mount:?}");
        Ok(())
    }
}
