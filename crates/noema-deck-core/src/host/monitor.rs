//! What a host is doing, read over SSH.
//!
//! One script, given to the host's own `sh`, prints the counters its system
//! keeps: Linux's `/proc`, or what macOS's own tools tell. Deck turns two
//! readings into rates, as it does for this machine, and answers with the
//! same [`Sample`], so the Monitor view draws a host as it draws this Mac.
//! Nothing is installed on the host, and nothing runs there between readings.

use std::{
    collections::HashMap,
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;

use super::{Host, ask};
use crate::system::monitor::{
    Cpu, Disk, Gpu, Host as Machine, Memory, Network, PRIME, Processes, Row, STALE, Sample, Volume,
};

/// How long a host may take over one reading.
const WAIT: Duration = Duration::from_secs(12);

/// Prints the host's counters, each part under a line that names it.
const SCRIPT: &str = r#"
export LC_ALL=C
os=$(uname -s)
echo "@@ name $(uname -n)"
echo "@@ kernel $os $(uname -r)"
if [ "$os" = Linux ]; then
  [ -r /etc/os-release ] && echo "@@ system $(. /etc/os-release; echo "$PRETTY_NAME")"
  echo "@@ chip $(sed -n 's/^model name[^:]*: *//p' /proc/cpuinfo | head -n 1)"
  echo "@@ uptime $(cut -d. -f1 /proc/uptime)"
  echo "@@ tick $(getconf CLK_TCK 2>/dev/null || echo 100)"
  echo "@@ page $(getconf PAGESIZE 2>/dev/null || echo 4096)"
  echo "@@ stat"; grep '^cpu' /proc/stat
  echo "@@ load"; cat /proc/loadavg
  echo "@@ mem"; cat /proc/meminfo
  echo "@@ net"; cat /proc/net/dev
  echo "@@ disk"; cat /proc/diskstats
  echo "@@ df"; df -kP 2>/dev/null
  echo "@@ users"; ps -eo pid=,user= 2>/dev/null || ps -o pid=,user= 2>/dev/null
  echo "@@ proc"; cat /proc/[0-9]*/stat 2>/dev/null
  if command -v nvidia-smi >/dev/null 2>&1; then
    echo "@@ gpu"; nvidia-smi --query-gpu=name,utilization.gpu --format=csv,noheader,nounits 2>/dev/null
  fi
else
  echo "@@ system macOS $(sw_vers -productVersion 2>/dev/null)"
  echo "@@ chip $(sysctl -n machdep.cpu.brand_string 2>/dev/null)"
  echo "@@ boot $(sysctl -n kern.boottime 2>/dev/null)"
  echo "@@ now $(date +%s)"
  echo "@@ cores $(sysctl -n hw.ncpu 2>/dev/null)"
  echo "@@ memsize $(sysctl -n hw.memsize 2>/dev/null)"
  echo "@@ load"; sysctl -n vm.loadavg 2>/dev/null
  echo "@@ vm"; vm_stat 2>/dev/null
  echo "@@ swap"; sysctl -n vm.swapusage 2>/dev/null
  echo "@@ netstat"; netstat -ibn 2>/dev/null
  echo "@@ io"; ioreg -c IOBlockStorageDriver -r -w 0 2>/dev/null | grep '"Statistics"'
  echo "@@ df"; df -kP 2>/dev/null
  echo "@@ ps"; ps -A -o pid=,ppid=,user=,rss=,time=,comm= 2>/dev/null
fi
echo "@@ end"
"#;

/// One host as it is watched: what it counted at the last reading.
#[derive(Default)]
pub struct Watch {
    last: Option<(Instant, Reading)>,
    processes: Processes,
}

impl Watch {
    /// Reads the host. The first reading, and one long after the last, is
    /// taken twice half a second apart, so its rates are current.
    pub fn sample(&mut self, host: &Host) -> Result<Sample> {
        let read = || -> Result<(Instant, Reading)> {
            let text = ask(host, SCRIPT, WAIT)?;
            Ok((Instant::now(), Reading::parse(&text)?))
        };
        if self.last.as_ref().is_none_or(|(at, _)| at.elapsed() > STALE) {
            *self = Self::default();
            let (at, first) = read()?;
            self.take(at, first);
            thread::sleep(PRIME);
        }
        let (at, reading) = read()?;
        Ok(self.take(at, reading))
    }

    /// Turns a reading into a sample, with what moved since the last one as
    /// rates, and keeps it for the next.
    fn take(&mut self, at: Instant, mut reading: Reading) -> Sample {
        let before = self.last.as_ref();
        let elapsed = before.map_or(Duration::ZERO, |(then, _)| at - *then);
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        // Bytes counted since the last reading, as bytes each second.
        let rate = |now: u64, then: fn(&Reading) -> u64| match before {
            Some((_, last)) if millis > 0 => {
                now.saturating_sub(then(last)).saturating_mul(1000) / millis
            }
            _ => 0,
        };
        let processes = self.processes.take(std::mem::take(&mut reading.rows).into_iter(), elapsed);
        // How busy each processor was: the share of its time not spent idle.
        let busy = |at: usize| -> Option<f32> {
            let (now, then) = (reading.cpus.get(at)?, before?.1.cpus.get(at)?);
            let total = now.total.checked_sub(then.total).filter(|total| *total > 0)?;
            #[expect(clippy::cast_possible_truncation, reason = "a share of a hundred")]
            Some((now.busy.saturating_sub(then.busy) as f64 / total as f64 * 100.0) as f32)
        };
        let cores: Vec<f32> = (1..reading.cpus.len()).map(|at| busy(at).unwrap_or(0.0)).collect();
        // A host that keeps no such count is as busy as its processes together.
        let together = || {
            let spent: f64 = processes.iter().map(|process| process.cpu).sum();
            #[expect(clippy::cast_possible_truncation, reason = "a share of a hundred")]
            let share = (spent / reading.cores.max(1) as f64).min(100.0) as f32;
            share
        };
        let sample = Sample {
            host: Machine {
                name: reading.name.clone(),
                system: reading.system.clone(),
                cpu: reading.chip.clone(),
                uptime: reading.uptime,
            },
            cpu: Cpu { usage: busy(0).unwrap_or_else(together), cores, load: reading.load },
            memory: reading.memory.clone(),
            gpus: std::mem::take(&mut reading.gpus),
            disk: Disk {
                read: rate(reading.read, |last| last.read),
                written: rate(reading.written, |last| last.written),
                volumes: std::mem::take(&mut reading.volumes),
            },
            network: Network {
                received: rate(reading.received, |last| last.received),
                sent: rate(reading.sent, |last| last.sent),
                total_received: reading.received,
                total_sent: reading.sent,
            },
            processes,
            panes: Vec::new(),
        };
        self.last = Some((at, reading));
        sample
    }
}

/// A processor's time so far, in ticks: all of it, and the part not idle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Ticks {
    busy: u64,
    total: u64,
}

/// What a host printed at one reading: its counts since it started.
#[derive(Debug, Default)]
struct Reading {
    name: String,
    system: String,
    chip: String,
    uptime: u64,
    load: [f64; 3],
    /// The processors together, then each one. Empty where the host keeps no such count.
    cpus: Vec<Ticks>,
    cores: usize,
    memory: Memory,
    /// Bytes received and sent, and read and written, since the host started.
    received: u64,
    sent: u64,
    read: u64,
    written: u64,
    volumes: Vec<Volume>,
    gpus: Vec<Gpu>,
    rows: Vec<Row>,
}

impl Reading {
    fn parse(text: &str) -> Result<Self> {
        // Each part's lines, under its name. What follows the name on its own line comes first.
        let mut parts: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut open = "";
        for line in text.lines() {
            if let Some(head) = line.strip_prefix("@@ ") {
                let (name, value) = head.split_once(' ').unwrap_or((head, ""));
                open = name;
                let lines = parts.entry(name).or_default();
                if !value.trim().is_empty() {
                    lines.push(value.trim());
                }
            } else if !open.is_empty() {
                parts.entry(open).or_default().push(line);
            }
        }
        anyhow::ensure!(parts.contains_key("end"), "The host's answer was cut short");
        let lines = |name: &str| parts.get(name).map_or(&[][..], Vec::as_slice);
        let word = |name: &str| lines(name).first().copied().unwrap_or_default();
        let number = |name: &str| word(name).parse::<u64>().unwrap_or_default();

        let kernel = word("kernel");
        let mut reading = Self {
            name: word("name").into(),
            system: Some(word("system"))
                .filter(|system| !system.is_empty())
                .unwrap_or(kernel)
                .into(),
            chip: word("chip").into(),
            volumes: volumes(lines("df")),
            ..Self::default()
        };
        // The first three numbers of the line, whichever system printed it.
        let mut load = word("load").split_whitespace().filter_map(|load| load.parse().ok());
        reading.load = [(); 3].map(|()| load.next().unwrap_or(0.0));
        if kernel.starts_with("Linux") {
            reading.linux(&lines, number("tick").max(1), number("page").max(1));
            reading.uptime = number("uptime");
        } else {
            reading.mac(&lines, number("cores"), number("memsize"));
            let boot = word("boot").split("sec = ").nth(1).and_then(|rest| rest.split(',').next());
            let boot = boot.and_then(|boot| boot.trim().parse::<u64>().ok());
            reading.uptime = boot.map_or(0, |boot| number("now").saturating_sub(boot));
        }
        Ok(reading)
    }

    /// Reads Linux's `/proc`. `tick` is how many ticks of processor time make
    /// a second, and `page` a page of memory in bytes.
    fn linux<'a>(&mut self, lines: &impl Fn(&str) -> &'a [&'a str], tick: u64, page: u64) {
        let numbers = |line: &str| -> Vec<u64> {
            line.split_whitespace().filter_map(|field| field.parse().ok()).collect()
        };
        // `cpu  user nice system idle iowait irq softirq steal`, then one line for each processor.
        self.cpus = lines("stat")
            .iter()
            .map(|line| {
                let times = numbers(line.split_once(' ').map_or("", |(_, times)| times));
                let total: u64 = times.iter().take(8).sum();
                let idle = times.get(3).copied().unwrap_or(0) + times.get(4).copied().unwrap_or(0);
                Ticks { busy: total.saturating_sub(idle), total }
            })
            .collect();
        self.cores = self.cpus.len().saturating_sub(1);

        // Memory in use is what the kernel could not give up if asked: all
        // of it less what it calls available, so files kept at hand do not count.
        let kept = |name: &str| {
            let line = lines("mem").iter().find(|line| line.starts_with(name));
            line.and_then(|line| numbers(line).first().copied()).unwrap_or(0) * 1024
        };
        let (total, swap) = (kept("MemTotal:"), kept("SwapTotal:"));
        self.memory = Memory {
            total,
            used: total.saturating_sub(kept("MemAvailable:")),
            swap_total: swap,
            swap_used: swap.saturating_sub(kept("SwapFree:")),
        };

        // Interfaces a container or a bridge makes carry traffic counted on a real one.
        let made = ["lo", "veth", "docker", "br-", "virbr", "tun", "tap"];
        for line in lines("net") {
            let Some((name, counts)) = line.split_once(':') else { continue };
            if made.iter().any(|made| name.trim().starts_with(made)) {
                continue;
            }
            let counts = numbers(counts);
            self.received += counts.first().copied().unwrap_or(0);
            self.sent += counts.get(8).copied().unwrap_or(0);
        }
        // Whole drives only: a partition's traffic is its drive's too.
        for line in lines("disk") {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if let (Some(name), Some(read), Some(written)) =
                (fields.get(2), fields.get(5), fields.get(9))
                && whole_drive(name)
            {
                self.read += read.parse::<u64>().unwrap_or(0) * 512;
                self.written += written.parse::<u64>().unwrap_or(0) * 512;
            }
        }
        self.gpus = lines("gpu")
            .iter()
            .filter_map(|line| {
                let (name, usage) = line.rsplit_once(',')?;
                Some(Gpu { name: name.trim().into(), usage: usage.trim().parse().ok()? })
            })
            .collect();

        let users: HashMap<u32, &str> = lines("users")
            .iter()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                Some((fields.next()?.parse().ok()?, fields.next()?))
            })
            .collect();
        // `pid (name) state parent … utime stime … rss`, where a name may hold spaces.
        #[expect(clippy::cast_precision_loss, reason = "ticks of processor time")]
        let row = |line: &&str| -> Option<Row> {
            let (head, rest) = line.rsplit_once(") ")?;
            let (pid, name) = head.split_once(" (")?;
            let fields: Vec<&str> = rest.split_whitespace().collect();
            let field = |at: usize| fields.get(at)?.parse::<u64>().ok();
            let pid: u32 = pid.trim().parse().ok()?;
            Some(Row {
                pid,
                parent: u32::try_from(field(1)?).ok()?,
                user: users.get(&pid).copied().unwrap_or_default().into(),
                memory: field(21)? * page,
                partial: false,
                spent: (field(11)? + field(12)?) as f64 / tick as f64,
                name: name.into(),
            })
        };
        self.rows = lines("proc").iter().filter_map(row).collect();
    }

    /// Reads what macOS's own tools print. `cores` is how many processors it
    /// has, and `size` its memory in bytes.
    fn mac<'a>(&mut self, lines: &impl Fn(&str) -> &'a [&'a str], cores: u64, size: u64) {
        self.cores = usize::try_from(cores).unwrap_or(1);

        // `vm_stat` counts pages, whose size its first line tells. In use is
        // what programs hold, what the system keeps and what it compressed.
        let vm = lines("vm");
        let page = vm
            .first()
            .and_then(|line| line.split("page size of ").nth(1))
            .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(16384);
        let pages = |name: &str| {
            let line = vm.iter().find(|line| line.starts_with(name));
            let count = line.and_then(|line| line.rsplit(':').next());
            count
                .and_then(|count| count.trim().trim_end_matches('.').parse::<u64>().ok())
                .unwrap_or(0)
        };
        let used = pages("Pages active")
            + pages("Pages wired down")
            + pages("Pages occupied by compressor");
        // `total = 2048.00M  used = 1227.25M  free = 820.75M`
        let swap = |name: &str| {
            let line = lines("swap").first().copied().unwrap_or_default();
            let amount = line
                .split(&format!("{name} = "))
                .nth(1)
                .and_then(|rest| rest.split_whitespace().next());
            amount.map_or(0, megabytes)
        };
        self.memory = Memory {
            total: size,
            used: used * page,
            swap_total: swap("total"),
            swap_used: swap("used"),
        };

        // One line for each interface names its link, and counts its bytes
        // third and sixth from the end: `… Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll`.
        for line in lines("netstat") {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let link = fields.get(2).is_some_and(|network| network.starts_with("<Link#"));
            if !link || fields[0].starts_with("lo") || fields.len() < 9 {
                continue;
            }
            let count =
                |from_end: usize| fields[fields.len() - from_end].parse::<u64>().unwrap_or(0);
            self.received += count(5);
            self.sent += count(2);
        }
        for line in lines("io") {
            let count = |name: &str| {
                let rest = line.split(&format!("\"{name}\"=")).nth(1);
                let digits = rest
                    .map(|rest| rest.chars().take_while(char::is_ascii_digit).collect::<String>());
                digits.and_then(|digits| digits.parse::<u64>().ok()).unwrap_or(0)
            };
            self.read += count("Bytes (Read)");
            self.written += count("Bytes (Write)");
        }
        self.rows = lines("ps").iter().filter_map(|line| Row::parse(line)).collect();
    }
}

/// Whether a name in Linux's disk counts is a drive, not a part of one or a
/// device made of others.
fn whole_drive(name: &str) -> bool {
    let letters = |prefix: &str| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_lowercase()))
    };
    let numbered = |prefix: &str| {
        name.strip_prefix(prefix).is_some_and(|rest| {
            !rest.is_empty()
                && !rest.contains('p')
                && rest.chars().all(|c| c.is_ascii_digit() || c == 'n')
        })
    };
    ["sd", "vd", "xvd", "hd"].iter().any(|prefix| letters(prefix))
        || numbered("nvme")
        || numbered("mmcblk")
}

/// An amount as macOS writes swap, such as `1227.25M`, in bytes.
fn megabytes(amount: &str) -> u64 {
    let (number, unit) = amount.split_at(amount.len().saturating_sub(1));
    let scale = match unit {
        "K" => 1024.0,
        "G" => 1024.0 * 1024.0 * 1024.0,
        _ => 1024.0 * 1024.0,
    };
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a count of bytes")]
    let bytes = (number.parse::<f64>().unwrap_or(0.0) * scale) as u64;
    bytes
}

/// The volumes `df -kP` lists that are drives of the host's own: each device
/// once, at the first place it is mounted, without what macOS mounts beside
/// its system volume.
fn volumes(lines: &[&str]) -> Vec<Volume> {
    let mut volumes: Vec<Volume> = Vec::new();
    for line in lines {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [device, total, _, available, _, mount @ ..] = fields.as_slice() else { continue };
        let mount = mount.join(" ");
        let (Ok(total), Ok(available)) = (total.parse::<u64>(), available.parse::<u64>()) else {
            continue;
        };
        let own = device.starts_with("/dev/") && !device.starts_with("/dev/loop");
        let beside = mount.starts_with("/System/Volumes/") || mount.starts_with("/private/var/");
        let name = device.trim_start_matches("/dev/").to_owned();
        if own && !beside && total > 0 && !volumes.iter().any(|seen| seen.name == name) {
            volumes.push(Volume { name, mount, total: total * 1024, available: available * 1024 });
        }
    }
    volumes
}

/// Reads this machine with the script a host is given, for the tests.
#[cfg(test)]
fn here() -> Result<Reading> {
    let output = std::process::Command::new("sh").args(["-c", SCRIPT]).output()?;
    Reading::parse(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(test)]
mod tests {
    use anyhow::Context;

    use super::*;

    /// What a small Linux host prints, a second apart.
    fn linux(at: u64) -> String {
        format!(
            "@@ name lab\n@@ kernel Linux 6.8.0-45-generic\n@@ system Ubuntu 24.04.1 LTS\n\
             @@ chip AMD EPYC 7B13\n@@ uptime 86400\n@@ tick 100\n@@ page 4096\n\
             @@ stat\ncpu  {busy} 0 0 {idle} 0 0 0 0 0 0\ncpu0 {half} 0 0 {idle0} 0 0 0 0 0 0\n\
             cpu1 {half} 0 0 {idle1} 0 0 0 0 0 0\n\
             @@ load\n0.52 0.58 0.59 2/345 6789\n\
             @@ mem\nMemTotal:       16000000 kB\nMemFree:         1000000 kB\nMemAvailable:   12000000 kB\n\
             SwapTotal:       2000000 kB\nSwapFree:        1500000 kB\n\
             @@ net\nInter-|   Receive\n face |bytes\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  \
             eth0: {received} 10 0 0 0 0 0 0 {sent} 10 0 0 0 0 0 0\n veth1a: 5 1 0 0 0 0 0 0 5 1 0 0 0 0 0 0\n\
             @@ disk\n 259 0 nvme0n1 100 0 {sectors} 50 100 0 {sectors} 50 0 0 0\n 259 1 nvme0n1p1 9 0 9000 5 9 0 9000 5 0 0 0\n   \
             7 0 loop0 1 0 8 0 0 0 0 0 0 0 0\n\
             @@ df\nFilesystem     1024-blocks      Used Available Capacity Mounted on\n\
             /dev/nvme0n1p2   100000000  40000000  60000000      40% /\ntmpfs 1000 0 1000 0% /run\n\
             /dev/loop3 100 100 0 100% /snap/core\n\
             @@ users\n    1 root\n  200 me\n\
             @@ proc\n1 (systemd) S 0 1 1 0 -1 4194560 1 2 3 4 300 200 0 0 20 0 1 0 5 100000 2000 1\n\
             200 (my (odd) app) R 1 200 200 0 -1 0 1 2 3 4 {spent} 0 0 0 20 0 4 0 99 500000 30000 1\n\
             @@ gpu\nNVIDIA RTX A6000, 37\n@@ end\n",
            busy = 1000 + at * 50,
            idle = 9000 + at * 150,
            half = 500 + at * 25,
            idle0 = 4500 + at * 75,
            idle1 = 4500 + at * 75,
            received = 1_000_000 + at * 2048,
            sent = 500_000 + at * 1024,
            sectors = 2000 + at * 8,
            spent = 1000 + at * 150,
        )
    }

    #[test]
    fn two_readings_of_a_linux_host_make_rates_and_shares() -> Result<()> {
        let mut watch = Watch::default();
        let began = Instant::now();
        watch.take(began, Reading::parse(&linux(0))?);
        let sample = watch.take(began + Duration::from_secs(1), Reading::parse(&linux(1))?);

        assert_eq!(
            (sample.host.name.as_str(), sample.host.system.as_str()),
            ("lab", "Ubuntu 24.04.1 LTS")
        );
        assert_eq!((sample.host.cpu.as_str(), sample.host.uptime), ("AMD EPYC 7B13", 86400));
        // A quarter of the second was spent busy, on each processor alike.
        assert!((sample.cpu.usage - 25.0).abs() < 0.01, "{}", sample.cpu.usage);
        assert_eq!(sample.cpu.cores.len(), 2);
        assert!(sample.cpu.cores.iter().all(|core| (core - 25.0).abs() < 0.01));
        assert!((sample.cpu.load[0] - 0.52).abs() < 1e-9);
        assert_eq!(
            (sample.memory.total, sample.memory.used),
            (16_000_000 * 1024, 4_000_000 * 1024)
        );
        assert_eq!(
            (sample.memory.swap_total, sample.memory.swap_used),
            (2_000_000 * 1024, 500_000 * 1024)
        );
        // The loopback and a container's interface are left out, as is a drive's partition.
        assert_eq!((sample.network.received, sample.network.sent), (2048, 1024));
        assert_eq!(sample.network.total_received, 1_002_048);
        assert_eq!((sample.disk.read, sample.disk.written), (4096, 4096));
        let volume = sample.disk.volumes.first().context("no volume")?;
        assert_eq!(sample.disk.volumes.len(), 1);
        assert_eq!((volume.name.as_str(), volume.mount.as_str()), ("nvme0n1p2", "/"));
        assert_eq!((volume.total, volume.available), (100_000_000 * 1024, 60_000_000 * 1024));
        assert_eq!(
            sample.gpus.first().map(|gpu| (gpu.name.as_str(), gpu.usage)),
            Some(("NVIDIA RTX A6000", 37.0))
        );

        // The busiest first: a process that used a second and a half of processor time in a second.
        let busiest = sample.processes.first().context("no process")?;
        assert_eq!((busiest.pid, busiest.parent, busiest.name.as_str()), (200, 1, "my (odd) app"));
        assert_eq!(
            (busiest.user.as_str(), busiest.memory, busiest.partial),
            ("me", 30000 * 4096, false)
        );
        assert!((busiest.cpu - 150.0).abs() < 0.01, "{}", busiest.cpu);
        assert_eq!(sample.processes.len(), 2);
        Ok(())
    }

    #[test]
    fn an_answer_cut_short_is_refused_and_drives_are_told_from_their_parts() {
        assert!(Reading::parse("@@ name lab\n@@ kernel Linux 6.8\n").is_err());
        for drive in ["sda", "vdb", "xvda", "nvme0n1", "nvme10n2", "mmcblk0"] {
            assert!(whole_drive(drive), "{drive} is a drive");
        }
        for part in ["sda1", "nvme0n1p1", "mmcblk0p2", "loop0", "dm-0", "sr0", "nvme"] {
            assert!(!whole_drive(part), "{part} is not a drive");
        }
        assert_eq!(megabytes("1227.25M"), 1_286_864_896);
    }

    /// The script itself, run by this machine's own `sh`.
    #[test]
    fn the_script_reads_the_machine_it_runs_on() -> Result<()> {
        let mut watch = Watch::default();
        watch.take(Instant::now(), here()?);
        thread::sleep(Duration::from_millis(300));
        let sample = watch.take(Instant::now(), here()?);

        assert!(!sample.host.name.is_empty() && !sample.host.system.is_empty());
        assert!(sample.host.uptime > 0, "no uptime");
        assert!(
            sample.memory.total > 0
                && sample.memory.used > 0
                && sample.memory.used < sample.memory.total
        );
        assert!((0.0..=100.0).contains(&sample.cpu.usage));
        assert!(sample.processes.len() > 10, "{} processes", sample.processes.len());
        assert!(
            sample.processes.iter().any(|process| process.memory > 0 && !process.user.is_empty())
        );
        assert!(!sample.disk.volumes.is_empty(), "no volume");
        assert!(sample.network.total_received > 0, "no network traffic counted");
        Ok(())
    }
}
