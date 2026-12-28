//! Локальные замеры аппаратных ресурсов; общий код всех редакций.
use super::json::Json;
#[cfg(any(test, target_os = "linux"))]
use std::path::Path;
use std::{
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
#[derive(Default)]
pub(super) struct Hardware {
    pub(super) ram: u64,
    pub(super) avail: Option<u64>,
    pub(super) unified: bool,
    pub(super) cards: Vec<(String, u64, Option<u64>)>,
    pub(super) disk: Option<u64>,
}
// Only fixed executable/argument lists reach this helper. The source path for df is selected
// internally, never from a submission or API payload. Bound both wait time and captured output.
pub(super) fn read_command(cmd: &mut Command, secs: u64) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        stdout.take(65536).read_to_end(&mut b).ok()?;
        Some(b)
    });
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            if !status.success() {
                return None;
            }
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    while !reader.is_finished() {
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = reader.join().ok()??;
    Some(String::from_utf8_lossy(&out).trim().to_owned())
}
#[cfg(any(target_os = "linux", windows))]
pub(super) fn nvidia(h: &mut Hardware) {
    #[cfg(target_os = "linux")]
    let path = PathBuf::from("/usr/bin/nvidia-smi");
    #[cfg(windows)]
    let path = {
        let sys = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("System32/nvidia-smi.exe");
        if sys.is_file() {
            sys
        } else {
            std::env::var_os("ProgramFiles")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("NVIDIA Corporation/NVSMI/nvidia-smi.exe")
        }
    };
    if !path.is_absolute() || !path.is_file() {
        return;
    }
    if let Some(lines) = read_command(
        Command::new(path).args([
            "--query-gpu=name,memory.total,memory.free",
            "--format=csv,noheader,nounits",
        ]),
        3,
    ) {
        parse_nvidia(h, &lines);
    }
}
#[cfg(any(test, target_os = "linux", windows))]
pub(super) fn parse_nvidia(h: &mut Hardware, lines: &str) {
    for l in lines.lines().take(32) {
        let mut cells = l.rsplitn(3, ',');
        let free = cells.next().and_then(|v| v.trim().parse().ok());
        let total = cells.next().and_then(|v| v.trim().parse().ok());
        if let (Some(name), Some(total)) = (cells.next(), total) {
            if total > 0 {
                let name = name.trim();
                h.cards.retain(|(n, _, _)| !n.eq_ignore_ascii_case(name));
                h.cards.push((name.to_owned(), total, free));
            }
        }
    }
}
#[cfg(target_os = "linux")]
pub(super) fn probe(h: &mut Hardware) {
    probe_linux_files(
        h,
        Path::new("/proc/meminfo"),
        Path::new("/sys/fs/cgroup"),
        Path::new("/sys/class/drm"),
    );
    nvidia(h);
}
#[cfg(any(test, target_os = "linux"))]
pub(super) fn probe_linux_files(h: &mut Hardware, meminfo: &Path, cg: &Path, drm: &Path) {
    let mem = std::fs::read_to_string(meminfo).unwrap_or_default();
    let get = |key: &str| {
        mem.lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
            .map(|n| n / 1024)
    };
    h.ram = get("MemTotal:").unwrap_or(0);
    h.avail = get("MemAvailable:");
    let num = |p: &Path| std::fs::read_to_string(p).ok()?.trim().parse::<u64>().ok();
    // Respect resources available to a container; do not recommend against host-wide RAM there.
    if let Some(limit) = num(&cg.join("memory.max")) {
        h.ram = h.ram.min(limit >> 20);
        if let Some(used) = num(&cg.join("memory.current")) {
            h.avail = Some(
                h.avail
                    .unwrap_or(h.ram)
                    .min(limit.saturating_sub(used) >> 20),
            );
        }
    }
    if let Ok(cards) = std::fs::read_dir(drm) {
        for entry in cards.flatten().take(128) {
            let s = entry.file_name();
            let n = s.to_string_lossy();
            if !n
                .strip_prefix("card")
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()))
            {
                continue;
            }
            let d = entry.path().join("device");
            if std::fs::read_to_string(d.join("vendor"))
                .unwrap_or_default()
                .trim()
                == "0x1002"
            {
                let total = num(&d.join("mem_info_vram_total")).unwrap_or(0) >> 20;
                let name = std::fs::read_to_string(d.join("product_name"))
                    .unwrap_or_else(|_| format!("AMD ({n})"));
                let free =
                    num(&d.join("mem_info_vram_used")).map(|v| total.saturating_sub(v >> 20));
                h.cards.push((name.trim().to_owned(), total, free));
            }
        }
    }
}
#[cfg(target_os = "macos")]
pub(super) fn probe(h: &mut Hardware) {
    let sys = |key: &str| read_command(Command::new("/usr/sbin/sysctl").args(["-n", key]), 2);
    h.ram = sys("hw.memsize")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
        >> 20;
    h.unified = cfg!(target_arch = "aarch64") || sys("hw.optional.arm64").as_deref() == Some("1");
    h.avail = read_command(Command::new("/usr/bin/vm_stat").env("LC_ALL", "C"), 2)
        .and_then(|s| mac_available(&s));
    if h.unified {
        h.cards.push(("Apple Silicon".into(), 0, None));
    } else if let Some(report) = read_command(
        Command::new("/usr/sbin/system_profiler").args(["SPDisplaysDataType", "-json"]),
        5,
    ) {
        parse_mac_cards(h, &report);
    }
}
#[cfg(any(test, target_os = "macos"))]
pub(super) fn mac_available(report: &str) -> Option<u64> {
    let page = report
        .lines()
        .next()?
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    if !(4096..=65536).contains(&page) || !page.is_power_of_two() {
        return None;
    }
    let pages = |key: &str| {
        report
            .lines()
            .find_map(|l| l.strip_prefix(key))?
            .trim()
            .trim_end_matches('.')
            .parse::<u64>()
            .ok()
    };
    // Inactive pages are reclaimable, not guaranteed free. Do not double-count speculative pages.
    Some(
        pages("Pages free:")?
            .checked_add(pages("Pages inactive:")?)?
            .checked_mul(page)?
            >> 20,
    )
}
#[cfg(any(test, target_os = "macos"))]
pub(super) fn parse_mac_cards(h: &mut Hardware, report: &str) {
    if let Ok(root) = super::json::parse(report) {
        for c in root.get("SPDisplaysDataType").as_arr().iter().take(16) {
            let text = c.get("spdisplays_vram").str_or("");
            let mut pieces = text.split_whitespace();
            let n = pieces
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let mib = match pieces.next() {
                Some("GB") => n.saturating_mul(1024),
                Some("MB") => n,
                _ => 0,
            };
            h.cards
                .push((c.get("sppci_model").str_or("GPU"), mib, None));
        }
    }
}
#[cfg(windows)]
pub(super) fn probe(h: &mut Hardware) {
    // Get physical RAM even when graphics WMI/PowerShell is unavailable.
    #[repr(C)]
    struct Memory {
        length: u32,
        load: u32,
        counters: [u64; 7],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(mem: *mut Memory) -> i32;
    }
    let mut m = Memory {
        length: std::mem::size_of::<Memory>() as u32,
        load: 0,
        counters: [0; 7],
    };
    // MEMORYSTATUSEX has two DWORDs followed by seven DWORDLONGs; the output buffer is live.
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
        h.ram = m.counters[0] >> 20;
        h.avail = Some(m.counters[1] >> 20);
    }
    let Some(sys) = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    else {
        return;
    };
    let ps = sys.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    if let Some(raw) = read_command(
        Command::new(ps).args([
            "-NoProfile",
            "-NoLogo",
            "-NonInteractive",
            "-Command",
            include_str!("ollama_hardware/windows.ps1"),
        ]),
        8,
    ) {
        parse_windows_cards(h, &raw);
    }
    nvidia(h);
}
#[cfg(any(test, windows))]
pub(super) fn parse_windows_cards(h: &mut Hardware, raw: &str) {
    if let Ok(v) = super::json::parse(raw.trim_start_matches('\u{feff}')) {
        for g in v.get("cards").as_arr().iter().take(32) {
            h.cards.push((
                g.get("name").str_or("GPU"),
                g.get("mib").i64_or(0).max(0) as u64,
                None,
            ));
        }
    }
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(super) fn probe(_: &mut Hardware) {}

/// Только числа и категории: ни модель GPU, ни системный идентификатор не попадают в отчёт.
pub(super) fn diagnostic(h: &Hardware) -> Json {
    let vram = h
        .cards
        .iter()
        .filter(|(_, t, _)| *t > 0 && !h.unified)
        .map(|(_, total, free)| {
            Json::obj()
                .with("total_mib", *total)
                .with("available_mib", free.map(|n| n.min(*total)))
        })
        .collect();
    Json::obj()
        .with("ram_mib", (h.ram > 0).then_some(h.ram))
        .with(
            "ram_available_mib",
            h.avail.filter(|_| h.ram > 0).map(|n| n.min(h.ram)),
        )
        .with(
            "memory_kind",
            if h.unified {
                "unified"
            } else {
                "separate_or_unknown"
            },
        )
        .with("gpu_memory", Json::Arr(vram))
        .with(
            "gpu_memory_status",
            if h.unified {
                "shared_ram"
            } else if h.cards.iter().any(|(_, t, _)| *t > 0) {
                "measured"
            } else {
                "unknown"
            },
        )
}
