//! Optional onboarding, entirely local. Estimates are not benchmarks or guarantees that a
//! particular driver is supported. Never add VRAM across adapters or double-count unified RAM.
use super::json::Json;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Hardware {
    ram: u64,
    avail: Option<u64>,
    unified: bool,
    cards: Vec<(String, u64, Option<u64>)>,
    disk: Option<u64>,
}
#[derive(Clone, Copy)]
struct Model {
    tag: &'static str,
    min_mb: u64,
    max_mb: u64,
    run_mib: u64,
    ctx: u64,
}
// Decimal MB (published ranges) versus binary MiB for machine memory. Reviewed 2026-12-27:
// https://ollama.com/library/qwen4/tags, /qwen3.8/tags, /gemma4/tags and /qwen3.5/tags.
// run_mib includes a working-buffer/KV reserve for one request at the selected short context.
// The Qwen4 MoE still needs all weights, not just 3B active parameters.
const MODELS: &[Model] = &[
    Model {
        tag: "qwen4:35b-a3b-q4_K_M",
        min_mb: 37000,
        max_mb: 37000,
        run_mib: 44032,
        ctx: 8192,
    },
    Model {
        tag: "qwen3.8:27b",
        min_mb: 18000,
        max_mb: 19000,
        run_mib: 22528,
        ctx: 8192,
    },
    Model {
        tag: "gemma4:12b-it-q4_K_M",
        min_mb: 8000,
        max_mb: 8000,
        run_mib: 10240,
        ctx: 8192,
    },
    Model {
        tag: "qwen3.5:4b",
        min_mb: 3300,
        max_mb: 4000,
        run_mib: 5632,
        ctx: 4096,
    },
    Model {
        tag: "qwen3.5:2b",
        min_mb: 2700,
        max_mb: 3100,
        run_mib: 4352,
        ctx: 4096,
    },
    Model {
        tag: "qwen3.5:0.8b",
        min_mb: 1200,
        max_mb: 1300,
        run_mib: 2304,
        ctx: 4096,
    },
];
pub(super) fn allowed(tag: &str) -> bool {
    MODELS.iter().any(|m| m.tag == tag)
}
fn disk_need(m: &Model) -> u64 {
    (m.max_mb * 1_000_000 * 5 / 4) / (1024 * 1024) + 2048
}
fn choose(h: &Hardware) -> (Option<Model>, &'static str, &'static str) {
    let ram = h
        .ram
        .saturating_sub((h.ram / 4).max(3072))
        .min(h.avail.unwrap_or(h.ram).saturating_sub(1024));
    let gpu = h
        .cards
        .iter()
        .filter(|(name, _, _)| {
            let n = name.to_ascii_lowercase();
            ["nvidia", "amd", "radeon", "geforce", "quadro", "tesla"]
                .iter()
                .any(|v| n.contains(v))
        })
        .map(|(_, total, avail)| {
            total
                .saturating_sub((*total / 12).max(512))
                .min(avail.unwrap_or(*total).saturating_sub(512))
        })
        .max()
        .unwrap_or(0);
    if h.ram == 0 {
        return (None, "unknown", "ram_unknown");
    }
    let mut reason = "memory";
    for m in MODELS {
        let path = if h.unified && ram >= m.run_mib {
            "unified"
        } else if !h.unified && ram >= 4096 && gpu >= m.run_mib {
            "gpu"
        } else if !h.unified && m.max_mb <= 4000 && ram >= m.run_mib {
            "cpu"
        } else {
            continue;
        };
        if h.disk.is_some_and(|d| d < disk_need(m)) {
            reason = "disk";
            continue;
        }
        return (Some(*m), path, "");
    }
    (None, "unknown", reason)
}
// Only fixed executable/argument lists reach this helper. The source path for df is selected
// internally, never from a submission or API payload. Bound both wait time and captured output.
fn read_command(cmd: &mut Command, secs: u64) -> Option<String> {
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
    let out = reader.join().ok()??;
    Some(String::from_utf8_lossy(&out).trim().to_owned())
}
#[cfg(any(target_os = "linux", windows))]
fn nvidia(h: &mut Hardware) {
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
fn parse_nvidia(h: &mut Hardware, lines: &str) {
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
fn probe(h: &mut Hardware) {
    probe_linux_files(
        h,
        Path::new("/proc/meminfo"),
        Path::new("/sys/fs/cgroup"),
        Path::new("/sys/class/drm"),
    );
    nvidia(h);
}
#[cfg(any(test, target_os = "linux"))]
fn probe_linux_files(h: &mut Hardware, meminfo: &Path, cg: &Path, drm: &Path) {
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
fn probe(h: &mut Hardware) {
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
fn mac_available(report: &str) -> Option<u64> {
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
fn parse_mac_cards(h: &mut Hardware, report: &str) {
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
fn probe(h: &mut Hardware) {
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
fn parse_windows_cards(h: &mut Hardware, raw: &str) {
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
fn probe(_: &mut Hardware) {}
fn model_folder() -> Option<PathBuf> {
    let custom = std::env::var_os("OLLAMA_MODELS").map(PathBuf::from);
    if let Some(p) = custom {
        return p.is_absolute().then_some(p);
    }
    if cfg!(target_os = "linux") && Path::new("/usr/share/ollama").is_dir() {
        return Some("/usr/share/ollama/.ollama/models".into());
    }
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)?;
    home.is_absolute().then(|| home.join(".ollama/models"))
}
#[cfg(unix)]
fn disk_mib(p: &Path) -> Option<u64> {
    let p = p.ancestors().find(|d| d.is_dir())?;
    let text = read_command(
        Command::new("/bin/df").arg("-Pk").arg(p).env("LC_ALL", "C"),
        2,
    )?;
    // Filesystem and mount names may contain spaces; use the capacity (%) column.
    let fields: Vec<_> = text.lines().last()?.split_whitespace().collect();
    let i = fields.iter().position(|v| {
        v.strip_suffix('%')
            .is_some_and(|n| n.parse::<u16>().is_ok())
    })?;
    fields
        .get(i.checked_sub(1)?)?
        .parse::<u64>()
        .ok()
        .map(|n| n / 1024)
}
#[cfg(windows)]
fn disk_mib(p: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            path: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let p = p.ancestors().find(|d| d.is_dir())?;
    let wide: Vec<_> = p.as_os_str().encode_wide().chain([0]).collect();
    let mut avail = 0;
    // The UTF-16 path is NUL-terminated and the output pointer lives through the call.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut avail,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(avail >> 20)
}
#[cfg(not(any(unix, windows)))]
fn disk_mib(_: &Path) -> Option<u64> {
    None
}
pub(super) fn report() -> Json {
    let mut h = Hardware::default();
    probe(&mut h);
    let folder = model_folder();
    h.disk = folder.as_deref().and_then(disk_mib);
    let (pick, mode, reason) = choose(&h);
    let recommendation = pick.map(|m| {
        Json::obj()
            .with("tag", m.tag)
            .with("min_mb", m.min_mb)
            .with("max_mb", m.max_mb)
            .with("ctx", m.ctx)
            .with("disk_mib", disk_need(&m))
    });
    let cards = h
        .cards
        .into_iter()
        .map(|(n, t, f)| {
            Json::obj()
                .with("name", n)
                .with("mib", t)
                .with("free_mib", f)
        })
        .collect();
    Json::obj()
        .with("ram_mib", h.ram)
        .with("available_mib", h.avail)
        .with("unified", h.unified)
        .with("cards", Json::Arr(cards))
        .with("disk_mib", h.disk)
        .with("disk_path", folder.map(|p| p.display().to_string()))
        .with("reason", reason)
        .with("mode", mode)
        .with("recommendation", recommendation)
        .with("installed", super::localsrv::ollama_bin().is_some())
        .with("catalog_date", "2026-12-27")
}
#[cfg(test)]
mod tests {
    use super::*;
    fn pc(r: u64, v: u64) -> Hardware {
        Hardware {
            ram: r * 1024,
            avail: Some(r * 1024 - 2 * 1024),
            cards: vec![("NVIDIA synthetic".into(), v * 1024, Some(v * 1024))],
            disk: Some(128 * 1024),
            ..Default::default()
        }
    }
    #[test]
    fn os_formats_keep_memory_sources_separate() {
        let mut h = Hardware::default();
        parse_nvidia(
            &mut h,
            "NVIDIA Test, 16384, 15000\nBad row\nNVIDIA Other, 8192, N/A",
        );
        assert_eq!(h.cards.len(), 2);
        assert_eq!(h.cards[0].2, Some(15000));
        assert_eq!(h.cards[1].2, None);
        let mut w = Hardware::default();
        parse_windows_cards(
            &mut w,
            r#"{"cards":[{"name":"AMD Radeon synthetic","mib":20480},{"name":"Microsoft Basic Display","mib":0}]}"#,
        );
        assert_eq!(w.cards[0].1, 20480);
        let mut m = Hardware::default();
        parse_mac_cards(
            &mut m,
            r#"{"SPDisplaysDataType":[{"sppci_model":"AMD Radeon","spdisplays_vram":"8 GB"},{"sppci_model":"Intel","spdisplays_vram_shared":"1536 MB"}]}"#,
        );
        assert_eq!(m.cards[0].1, 8192);
        assert_eq!(m.cards[1].1, 0);
        assert_eq!(mac_available("Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 64000.\nPages inactive: 64000.\nPages speculative: 64000."),Some(2000));
        assert_eq!(mac_available("unavailable"), None);
        let t = tempfile::tempdir().unwrap();
        let mem = t.path().join("meminfo");
        let cg = t.path().join("cg");
        let drm = t.path().join("drm");
        let d = drm.join("card0/device");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::create_dir_all(&cg).unwrap();
        std::fs::write(&mem, "MemTotal: 67108864 kB\nMemAvailable: 52428800 kB").unwrap();
        std::fs::write(cg.join("memory.max"), "17179869184").unwrap();
        std::fs::write(cg.join("memory.current"), "4294967296").unwrap();
        std::fs::write(d.join("vendor"), "0x1002").unwrap();
        std::fs::write(d.join("mem_info_vram_total"), "17179869184").unwrap();
        let mut l = Hardware::default();
        probe_linux_files(&mut l, &mem, &cg, &drm);
        assert_eq!((l.ram, l.avail, l.cards[0].1), (16384, Some(12288), 16384));
    }
    #[test]
    fn hardware_tiers_and_disk() {
        assert_eq!(choose(&pc(64, 16)).0.unwrap().tag, "gemma4:12b-it-q4_K_M");
        assert_eq!(choose(&pc(96, 48)).0.unwrap().tag, "qwen4:35b-a3b-q4_K_M");
        assert_eq!(choose(&pc(64, 24)).0.unwrap().tag, "qwen3.8:27b");
        let mut h = pc(64, 0);
        h.unified = true;
        assert_eq!(choose(&h).0.unwrap().tag, "qwen4:35b-a3b-q4_K_M");
        h.ram = 16 * 1024;
        h.avail = Some(12 * 1024);
        assert_eq!(choose(&h).1, "unified");
        let mut h = pc(64, 0);
        assert_eq!(choose(&h).1, "cpu");
        assert_eq!(choose(&h).0.unwrap().tag, "qwen3.5:4b");
        h.disk = Some(100);
        assert_eq!(choose(&h).2, "disk");
        assert_eq!(choose(&Hardware::default()).2, "ram_unknown");
        let mut multi = pc(64, 16);
        multi
            .cards
            .push(("AMD synthetic".into(), 32768, Some(4096)));
        assert_eq!(choose(&multi).0.unwrap().tag, "gemma4:12b-it-q4_K_M");
        let mut scarce = pc(16, 16);
        scarce.avail = Some(768);
        assert!(choose(&scarce).0.is_none());
        assert!(!allowed("qwen4:cloud"));
        assert!(!allowed("qwen4:35b-a3b; echo"));
    }
}
