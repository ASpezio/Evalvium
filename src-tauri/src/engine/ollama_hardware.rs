//! Optional onboarding, entirely local. Estimates are not benchmarks or guarantees that a
//! particular driver is supported. Never add VRAM across adapters or double-count unified RAM.
use super::json::Json;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;

#[cfg(unix)]
use super::hardware_probe::read_command;
#[cfg(test)]
use super::hardware_probe::{
    mac_available, parse_mac_cards, parse_nvidia, parse_windows_cards, probe_linux_files,
};
use super::hardware_probe::{probe, Hardware};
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
