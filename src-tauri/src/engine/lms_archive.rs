//! Offline, names-only planning for an LMS download. A plan writes nothing, uses
//! no LMS credentials and never opens Office, executes code or calls a model.
//! At confirmation, reopen the same source, verify its manifest, and pass only
//! verified regular files to the existing revision-checked, undoable intake.
use super::{apply_files, digest, file_kind, Core, Json, STALE};
use crate::engine::{core, moodle, operations, vault, zip};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 1500;
const MAX_SIZE: usize = 256 << 20;
const MAX_FILE: usize = 64 << 20;
const LIMIT: &str = "LMS_LIMIT";
const BAD: &str = "LMS_SOURCE";
const DUP: &str = "LMS_DUPLICATE";
const TYPES: &[&str] = &[
    "auto",
    "moodle",
    "canvas",
    "classroom",
    "generic",
    "source_project",
];
const CODE: &[&str] = &[
    "py", "pyw", "js", "mjs", "cjs", "ts", "tsx", "jsx", "c", "cc", "cpp", "cxx", "h", "hh", "hpp",
    "hxx", "cs", "java", "pas", "json", "xml", "css", "ipynb", "tex", "bib", "sty", "cls", "sql",
    "md", "txt", "csv", "html", "htm",
];
struct Item {
    rel: String,
    hash: String,
    bytes: Vec<u8>,
    mtime: u64,
}
struct Snapshot {
    items: Vec<Item>,
    skipped: Vec<String>,
    signature: String,
}
struct Scan {
    items: Vec<Item>,
    skipped: Vec<String>,
    total: usize,
    count: usize,
    project: bool,
}
fn link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}
fn hidden(rel: &str) -> bool {
    rel.split('/').any(|p| {
        p.starts_with('.')
            || p.starts_with("~$")
            || ["__MACOSX", "node_modules", "__pycache__", "target", ".git"]
                .iter()
                .any(|v| p.eq_ignore_ascii_case(v))
    })
}
impl Scan {
    fn count(&mut self) -> Result<(), String> {
        self.count += 1;
        if self.count > MAX_FILES {
            return Err(LIMIT.into());
        }
        Ok(())
    }
    fn accept(&mut self, rel: &str, regular: bool) -> bool {
        let ext = core::ext_of(rel);
        if !regular
            || hidden(rel)
            || zip::relative_path(rel).is_none()
            || !core::SUPPORTED.contains(&ext.as_str())
            || self.project && !CODE.contains(&ext.as_str())
        {
            self.skipped.push(rel.to_owned());
            return false;
        }
        true
    }
    fn budget(&self, size: u64) -> Result<(), String> {
        if size > MAX_FILE as u64 || size > MAX_SIZE.saturating_sub(self.total) as u64 {
            return Err(LIMIT.into());
        }
        Ok(())
    }
    fn insert(&mut self, rel: String, mtime: u64, bytes: Vec<u8>) -> Result<(), String> {
        self.budget(bytes.len() as u64)?;
        self.total += bytes.len();
        self.items.push(Item {
            rel,
            mtime,
            hash: digest(&bytes),
            bytes,
        });
        Ok(())
    }
    fn dir(&mut self, root: &Path, dir: &Path, depth: usize) -> Result<(), String> {
        if depth > 16 {
            return Err(LIMIT.into());
        }
        for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
            self.count()?;
            let p = e.map_err(|e| e.to_string())?.path();
            let relpath = p.strip_prefix(root).map_err(|_| BAD)?;
            let Some(rel) = relpath.to_str() else {
                self.skipped.push(relpath.to_string_lossy().to_string());
                continue;
            };
            let rel = rel.replace(std::path::MAIN_SEPARATOR, "/");
            let meta = std::fs::symlink_metadata(&p).map_err(|e| e.to_string())?;
            if link(&meta) || hidden(&rel) || zip::relative_path(&rel).is_none() {
                self.skipped.push(rel);
                continue;
            }
            // Verify containment again before opening a file or descending into a directory.
            if !p
                .canonicalize()
                .map_err(|e| e.to_string())?
                .starts_with(root)
            {
                return Err(BAD.into());
            }
            if meta.is_dir() {
                self.dir(root, &p, depth + 1)?;
                continue;
            }
            if !self.accept(&rel, meta.is_file()) {
                continue;
            }
            self.budget(meta.len())?;
            let mut b = Vec::new();
            std::fs::File::open(&p)
                .and_then(|f| f.take(MAX_FILE as u64 + 1).read_to_end(&mut b))
                .map_err(|e| e.to_string())?;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |t| t.as_secs());
            self.insert(rel, mtime, b)?;
        }
        Ok(())
    }
}

// Neither the confined reader nor stdin gets a destination path. The parent
// checks all file names/types and the cumulative plaintext budget again before
// the existing confirmation+revision checks and any writes are allowed.
const NAMES_LIMIT: usize = 4 << 20;
pub(in crate::engine) fn write_stream(
    b: &[u8],
    project: bool,
    w: &mut impl Write,
) -> Result<(), String> {
    let z = match zip::ZipArchive::open(b) {
        Ok(z) => z,
        Err(_) => return w.write_all(b"EVAB").map_err(|_| BAD.to_owned()),
    };
    if z.entries.len() > MAX_FILES || z.unpacked_size > MAX_SIZE {
        return w.write_all(b"EVL1").map_err(|_| BAD.to_owned());
    }
    w.write_all(b"EVA1").map_err(|_| BAD)?;
    let mut total = 0;
    let mut labels = 0;
    for e in &z.entries {
        let n = &e.name;
        if n.ends_with('/') {
            continue;
        }
        labels += n.len();
        if labels > NAMES_LIMIT || n.len() > u16::MAX as usize {
            return w.write_all(&[3]).map_err(|_| BAD.to_owned());
        }
        let ext = core::ext_of(n);
        let allowed = !e.special
            && !hidden(n)
            && zip::relative_path(n).is_some()
            && core::SUPPORTED.contains(&ext.as_str())
            && (!project || CODE.contains(&ext.as_str()));
        if allowed && (e.usize_ > MAX_FILE || e.usize_ > MAX_SIZE - total) {
            return w.write_all(&[3]).map_err(|_| BAD.to_owned());
        }
        let content = if allowed {
            z.read_exact_bounded(n, MAX_FILE.min(MAX_SIZE - total))
        } else {
            None
        };
        let size = content.as_ref().map_or(0, Vec::len);
        total += size;
        w.write_all(&[if content.is_some() { 1 } else { 2 }])
            .and_then(|_| w.write_all(&(n.len() as u16).to_le_bytes()))
            .and_then(|_| w.write_all(n.as_bytes()))
            .and_then(|_| w.write_all(&e.mtime.to_le_bytes()))
            .and_then(|_| w.write_all(&(size as u32).to_le_bytes()))
            .map_err(|_| BAD)?;
        if let Some(data) = content {
            w.write_all(&data).map_err(|_| BAD)?
        }
    }
    w.write_all(&[0])
        .and_then(|_| w.flush())
        .map_err(|_| BAD.to_owned())
}
impl Scan {
    fn read_stream(&mut self, r: &mut dyn Read) -> Result<(), String> {
        fn num<const N: usize>(r: &mut dyn Read) -> Result<[u8; N], String> {
            let mut a = [0; N];
            r.read_exact(&mut a).map_err(|_| BAD)?;
            Ok(a)
        }
        match &num::<4>(r)? {
            b"EVA1" => {}
            b"EVL1" => return Err(LIMIT.into()),
            _ => return Err(BAD.into()),
        }
        let mut labels = 0;
        let mut seen = HashSet::new();
        loop {
            let k = num::<1>(r)?[0];
            if k == 0 {
                break;
            }
            if k == 3 {
                return Err(LIMIT.into());
            }
            if k != 1 && k != 2 {
                return Err(BAD.into());
            }
            self.count()?;
            let n = u16::from_le_bytes(num(r)?) as usize;
            labels += n;
            if labels > NAMES_LIMIT {
                return Err(LIMIT.into());
            }
            let mut label = vec![0; n];
            r.read_exact(&mut label).map_err(|_| BAD)?;
            let name = String::from_utf8(label).map_err(|_| BAD)?;
            let mtime = u64::from_le_bytes(num(r)?);
            let len = u32::from_le_bytes(num(r)?) as usize;
            if k == 2 {
                if len != 0 {
                    return Err(BAD.into());
                }
                self.skipped.push(name);
                continue;
            }
            if !self.accept(&name, true) || !seen.insert(name.to_lowercase()) {
                return Err(BAD.into());
            }
            self.budget(len as u64)?;
            let mut bytes = Vec::new();
            r.take(len as u64)
                .read_to_end(&mut bytes)
                .map_err(|_| BAD)?;
            if bytes.len() != len {
                return Err(BAD.into());
            }
            self.insert(name, mtime, bytes)?;
        }
        if r.read(&mut [0]).map_err(|_| BAD)? != 0 {
            return Err(BAD.into());
        }
        Ok(())
    }
}
fn load(p: &Json) -> Result<Snapshot, String> {
    let paths = p.get("paths").str_list();
    let mode = p.get("lms_mode").str_or("");
    if paths.len() != 1 || !TYPES.contains(&mode.as_str()) {
        return Err(BAD.into());
    }
    let path = Path::new(&paths[0]);
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if link(&meta) {
        return Err(BAD.into());
    }
    let mut s = Scan {
        items: Vec::new(),
        skipped: Vec::new(),
        total: 0,
        count: 0,
        project: mode == "source_project",
    };
    if meta.is_dir() {
        let dir = path.canonicalize().map_err(|e| e.to_string())?;
        s.dir(&dir, &dir, 0)?;
    } else if meta.is_file() && core::ext_of(&paths[0]) == "zip" {
        if meta.len() > MAX_SIZE as u64 {
            return Err(LIMIT.into());
        }
        let b = zip::read_file(path)?;
        #[cfg(not(test))]
        crate::engine::parser_worker::archive(&b, s.project, |r| s.read_stream(r))?;
        #[cfg(test)]
        {
            let mut out = Vec::new();
            write_stream(&b, s.project, &mut out)?;
            s.read_stream(&mut out.as_slice())?;
        }
    } else {
        return Err(BAD.into());
    };
    s.items.sort_by(|a, b| a.rel.cmp(&b.rel));
    s.skipped.sort();
    let mut manifest = Vec::new();
    for x in &s.items {
        manifest.extend_from_slice(x.rel.as_bytes());
        manifest.push(0);
        manifest.extend_from_slice(x.hash.as_bytes());
        manifest.push(0);
        manifest.extend_from_slice(&x.mtime.to_le_bytes());
    }
    let signature = digest(&manifest);
    Ok(Snapshot {
        items: s.items,
        skipped: s.skipped,
        signature,
    })
}

fn words(v: &str) -> Vec<String> {
    v.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphabetic())
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect()
}
fn compact(v: &str) -> String {
    words(v).join("")
}
fn match_roster(label: &str, names: &[String], joined: bool) -> Vec<String> {
    let tokens = words(label);
    let compact = compact(label);
    if joined
        && tokens.iter().any(|w| {
            [
                "anonymous",
                "participant",
                "group",
                "team",
                "группа",
                "команда",
                "аноним",
            ]
            .contains(&w.as_str())
        })
    {
        return Vec::new();
    }
    let mut full = Vec::new();
    let mut surname = Vec::new();
    for n in names {
        let w = words(n);
        if w.is_empty() {
            continue;
        }
        let backwards = w.iter().rev().map(String::as_str).collect::<String>();
        if (w.len() >= 2 && w.iter().all(|v| tokens.contains(v)))
            || (joined && (compact == w.join("") || compact == backwards))
        {
            full.push(n.clone());
        } else if !joined && w[0].chars().count() >= 3 && tokens.contains(&w[0]) {
            surname.push(n.clone());
        } else if w.len() == 1 && tokens == w {
            full.push(n.clone());
        }
    }
    if full.is_empty() {
        surname
    } else {
        full
    }
}
// Только подсказка для ручного выбора. Одна замена, вставка, удаление либо
// перестановка соседей в длинной фамилии: никогда не заполняем поле автора.
fn near_word(a: &[char], b: &[char]) -> bool {
    if !(5..=64).contains(&a.len()) || !(5..=64).contains(&b.len()) || a.len().abs_diff(b.len()) > 1
    {
        return false;
    }
    let Some(i) = a.iter().zip(b).position(|(x, y)| x != y) else {
        return a.len() != b.len();
    };
    if a.len() < b.len() {
        return a[i..] == b[i + 1..];
    }
    if b.len() < a.len() {
        return a[i + 1..] == b[i..];
    }
    a[i + 1..] == b[i + 1..]
        || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
}
fn suggestions(rel: &str, names: &[String]) -> Vec<String> {
    // На очень большом списке остаются точные совпадения и ручной выбор.
    if names.len() > 500 {
        return Vec::new();
    }
    let tokens = words(rel)
        .into_iter()
        .filter(|v| v.chars().count() >= 5)
        .take(32)
        .map(|w| w.chars().take(65).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    names
        .iter()
        .filter(|n| {
            let ws = words(n);
            let close = |w: &String| {
                let chars = w.chars().take(65).collect::<Vec<_>>();
                tokens.iter().any(|v| near_word(&chars, v))
            };
            ws.first().is_some_and(close) || ws.last().is_some_and(close)
        })
        .take(4)
        .cloned()
        .collect()
}
struct Identity {
    name: String,
    bundle: Option<String>,
    candidate: Vec<String>,
    source: &'static str,
    principal: Option<String>,
}
fn canvas_info(filename: &str) -> Option<(String, String, String)> {
    let v: Vec<_> = filename.split('_').collect();
    let n = v
        .iter()
        .position(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))?;
    if n == 0
        || n + 2 >= v.len()
        || v[n + 1].is_empty()
        || !v[n + 1].bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let who = v[..n]
        .iter()
        .copied()
        .filter(|v| !v.eq_ignore_ascii_case("late"))
        .collect::<Vec<_>>()
        .join(" ");
    Some((who, v[n].to_owned(), v[n + 1].to_owned()))
}
fn identify(rel: &str, mode: &str, names: &[String]) -> Identity {
    let mut out = Identity {
        name: String::new(),
        bundle: None,
        candidate: Vec::new(),
        source: "generic",
        principal: None,
    };
    if mode == "source_project" {
        out.source = "source_project";
        out.bundle = Some("project".into());
        return out;
    }
    let parts: Vec<_> = rel.split('/').collect();
    let leaf = parts.last().copied().unwrap_or("");
    let parent = parts[..parts.len() - 1].join("/");
    if mode == "moodle" || mode == "auto" {
        if let Some((i, (label, id))) = parts
            .iter()
            .enumerate()
            .find_map(|(i, p)| moodle::parse_name(p).map(|v| (i, v)))
        {
            out.source = "moodle";
            out.candidate = match_roster(&label, names, false);
            if let [n] = &out.candidate[..] {
                out.name = n.clone();
            } else if names.is_empty() {
                out.name = label.clone();
            }
            // Include the path/attempt and LMS owner ID, not just the display name.
            out.principal = Some(format!("moodle:{id}"));
            out.bundle = Some(format!("md:{parent}:{i}:{id}:{}", label.to_lowercase()));
            return out;
        }
        if mode == "moodle" {
            return out;
        }
    }
    if mode == "canvas" || mode == "auto" {
        if let Some((label, id, entry)) = canvas_info(leaf) {
            out.source = "canvas";
            out.candidate = match_roster(&label, names, true);
            if let [n] = &out.candidate[..] {
                out.name = n.clone();
            }
            // The numeric fields are opaque; never interpret an ID as a student name
            // or an attempt number. Distinct tuples stay distinct unless the teacher links them.
            out.principal = Some(format!("canvas:{id}"));
            out.bundle = Some(format!("cv:{parent}:{id}:{entry}"));
            return out;
        }
        // Canvas groups/anonymous IDs or unfamiliar naming: never infer a person from the file body.
        if mode == "canvas" {
            out.source = "canvas";
            return out;
        }
    }
    if mode == "classroom" {
        out.source = "classroom";
    }
    let mut candidates = BTreeSet::new();
    let mut owner_folder = false;
    for (i, p) in parts.iter().enumerate() {
        let text = if i + 1 == parts.len() {
            p.rsplit_once('.').map_or(*p, |(s, _)| s)
        } else {
            p
        };
        let m = match_roster(text, names, false);
        if i + 2 == parts.len() && m.len() == 1 {
            owner_folder = true
        }
        candidates.extend(m);
    }
    out.candidate = candidates.into_iter().collect();
    if let [n] = &out.candidate[..] {
        out.name = n.clone();
        if owner_folder {
            out.bundle = Some(format!("folder:{parent}"));
        }
    }
    out
}
fn member_path(core: &Core, meta: &Json, x: &Item, version: &str, project: bool) -> PathBuf {
    let identity = Json::obj()
        .with("rel", x.rel.as_str())
        .with("hash", x.hash.as_str())
        .with("group", meta.get("group").str_or("").trim())
        .with("semester", meta.get("semester").str_or(""))
        .with("assignment", meta.get("code").str_or(""))
        .with("version", version);
    let dir = digest(identity.to_string().as_bytes());
    // Source attachments historically expose basenames to the extractor. Preserve a safe,
    // distinguishing relative label without passing an absolute teacher path to a model.
    let name = if project {
        x.rel.replace('/', "__")
    } else {
        x.rel.rsplit('/').next().unwrap_or("file").to_owned()
    };
    let (base, ext) = name.rsplit_once('.').unwrap_or((&name, "txt"));
    let base: String = base
        .chars()
        .scan(0usize, |n, ch| {
            *n += ch.len_utf8();
            (*n <= 96).then_some(ch)
        })
        .collect();
    core.data_dir
        .join("imported")
        .join("local-lms")
        .join(dir)
        .join(if project {
            format!("{base}--{}.{ext}", &digest(x.rel.as_bytes())[..8])
        } else {
            format!("{base}.{ext}")
        })
}
fn used(core: &Core) -> HashSet<String> {
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    ws.works
        .iter()
        .flat_map(|w| std::iter::once(w.path.clone()).chain(w.sources.iter().cloned()))
        .collect()
}
fn attempt_key(rel: &str) -> String {
    let s = rel.to_lowercase();
    let words: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|v| !v.is_empty())
        .collect();
    let mut result = Vec::new();
    for (i, w) in words.iter().enumerate() {
        for k in [
            "attempt",
            "попытка",
            "resubmission",
            "пересдача",
            "revision",
            "version",
        ] {
            if let Some(t) = w.strip_prefix(k) {
                let n = if t.is_empty() {
                    words.get(i + 1).copied().unwrap_or("")
                } else {
                    t
                };
                if !n.is_empty() && n.bytes().all(|v| v.is_ascii_digit()) {
                    result.push(format!("{k}:{n}"))
                } else {
                    result.push(rel.to_owned())
                }
            }
        }
    }
    result.join("/")
}
fn items_for(core: &Core, p: &Json, snapshot: &Snapshot) -> (Vec<Json>, Vec<String>, Json) {
    let mode = p.get("lms_mode").str_or("");
    let group = p.get("group").str_or("");
    let skip = snapshot.skipped.clone();
    let mut rosters = Json::obj();
    let names = core
        .journal
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .rosters
        .get(&group)
        .cloned()
        .unwrap_or_default();
    rosters.set(&group, names.clone());
    let mut infos: Vec<_> = snapshot
        .items
        .iter()
        .map(|x| identify(&x.rel, &mode, &names))
        .collect();
    let mut owners: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut kinds: HashMap<(String, String), usize> = HashMap::new();
    for (x, id) in snapshot.items.iter().zip(&mut infos) {
        if mode != "source_project" {
            if let Some(b) = id.bundle.as_mut() {
                b.push(':');
                b.push_str(&attempt_key(&x.rel));
            }
        }
        if let Some(owner) = &id.principal {
            if !id.name.is_empty() {
                owners
                    .entry(id.name.clone())
                    .or_default()
                    .insert(owner.clone());
            }
        }
        if ["classroom", "generic", "canvas"].contains(&id.source) {
            if let Some(b) = &id.bundle {
                *kinds.entry((b.clone(), core::ext_of(&x.rel))).or_default() += 1
            }
        }
    }
    let code = if p.get("free_check").bool_or(false) {
        "__free".into()
    } else {
        p.get("code").str_or("")
    };
    let mut bundles = HashMap::new();
    let mut rows = Vec::new();
    for (i, (x, id)) in snapshot.items.iter().zip(infos).enumerate() {
        let mut warn = Vec::new();
        let mut who = id.name;
        if owners.get(&who).is_some_and(|v| v.len() > 1) {
            who.clear();
            warn.push("LMS_ID_CONFLICT".to_owned());
        }
        if who.is_empty() {
            if id.candidate.len() > 1 {
                warn.push(format!("LMS_AMBIGUOUS: {}", id.candidate.join(" / ")));
            } else {
                let hints =
                    if ["generic", "classroom"].contains(&id.source) && id.candidate.is_empty() {
                        suggestions(&x.rel, &names)
                    } else {
                        Vec::new()
                    };
                if hints.is_empty() {
                    warn.push("LMS_CONFIRM_AUTHOR".to_owned());
                } else {
                    warn.push(format!("LMS_SUGGEST: {}", hints.join(" / ")));
                }
            }
        }
        let repeated = id.bundle.as_ref().is_some_and(|b| {
            kinds
                .get(&(b.clone(), core::ext_of(&x.rel)))
                .copied()
                .unwrap_or_default()
                > 1
        });
        let bundle = if let Some(b) = id
            .bundle
            .filter(|_| !repeated && (mode == "source_project" || !who.is_empty()))
        {
            *bundles.entry(b).or_insert(i)
        } else {
            i
        };
        if repeated {
            warn.push("LMS_SEPARATE".to_owned())
        }
        // Path shown to the user is a relative member name, never an authorization to read a local file.
        rows.push(
            Json::obj()
                .with("name", x.rel.as_str())
                .with("path", x.rel.as_str())
                .with("hash", x.hash.as_str())
                .with("group", group.as_str())
                .with("semester", p.get("semester").str_or(""))
                .with("code", code.as_str())
                .with("student", who)
                .with("bundle", bundle)
                .with("kind", file_kind(&x.rel))
                .with("warnings", warn)
                .with("lms_source", id.source),
        );
    }
    (rows, skip, rosters)
}
// Повторная сдача комплекта с изменённым файлом должна сохранить и все его
// неизменённые вложения; пересборка ZIP с теми же данными не создаёт дубликаты.
fn versions(rows: &[Json]) -> HashMap<String, String> {
    let mut bundles = HashMap::<i64, Vec<u8>>::new();
    for row in rows {
        let buf = bundles.entry(row.get("bundle").i64_or(-1)).or_default();
        for field in ["path", "hash"] {
            buf.extend_from_slice(row.get(field).str_or("").as_bytes());
            buf.push(0)
        }
    }
    let ids = bundles
        .into_iter()
        .map(|(k, vals)| (k, digest(&vals)))
        .collect::<HashMap<_, _>>();
    rows.iter()
        .map(|r| {
            (
                r.get("path").str_or(""),
                ids[&r.get("bundle").i64_or(-1)].clone(),
            )
        })
        .collect()
}
pub(super) fn plan(core: &Core, p: &Json) -> Result<Json, String> {
    if p.get("group").str_or("").trim().is_empty() {
        return Err("LMS_GROUP".into());
    }
    let s = load(p)?;
    let (all, mut skipped, rosters) = items_for(core, p, &s);
    let versions = versions(&all);
    let prior = used(core);
    let project = p.get("lms_mode").as_str() == Some("source_project");
    let rows = all
        .into_iter()
        .zip(&s.items)
        .filter_map(|(r, x)| {
            if prior.contains(
                member_path(core, &r, x, &versions[&x.rel], project)
                    .to_string_lossy()
                    .as_ref(),
            ) {
                skipped.push(format!("{} · LMS_DUPLICATE", x.rel));
                None
            } else {
                Some(r)
            }
        })
        .collect::<Vec<_>>();
    let params = p.clone().with("lms_digest", s.signature.as_str());
    let revision = operations::revision(core, "import_planned", &params)?;
    Ok(Json::obj()
        .with("lms_digest", s.signature)
        .with("revision", revision)
        .with("rows", rows)
        .with("skipped", skipped)
        .with("rosters", rosters))
}
fn ensure_dir(path: &Path) -> Result<(), String> {
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.to_string()),
    }
    let m = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if link(&m) || !m.is_dir() {
        return Err(BAD.into());
    }
    Ok(())
}
pub(super) fn apply(core: &Core, p: &Json) -> Result<Json, String> {
    if p.get("rows").as_arr().is_empty() {
        return Err("LMS_EMPTY".into());
    }
    let s = load(p)?;
    if s.signature != p.get("lms_digest").str_or("") {
        return Err(STALE.into());
    }
    let prior = used(core);
    let versions = versions(&items_for(core, p, &s).0);
    let project = p.get("lms_mode").as_str() == Some("source_project");
    let mut allowed: BTreeMap<&str, &Item> = s.items.iter().map(|x| (x.rel.as_str(), x)).collect();
    let mut rows = Vec::new();
    let mut copies = Vec::new();
    let mut paths = HashSet::new();
    for input in p.get("rows").as_arr() {
        let key = input.get("path").str_or("");
        let x = allowed.remove(key.as_str()).ok_or(STALE)?;
        if x.hash != input.get("hash").str_or("")
            || !input.get("confirmed").bool_or(false)
            || input.get("student").str_or("").trim().is_empty()
        {
            return Err(STALE.into());
        }
        let dest = member_path(core, input, x, versions.get(&key).ok_or(STALE)?, project);
        let path = dest.to_string_lossy().to_string();
        if prior.contains(&path) {
            return Err(DUP.into());
        }
        if !paths.insert(path.clone()) {
            return Err(STALE.into());
        }
        rows.push(input.clone().with("path", path));
        copies.push((dest, x));
    }
    // Never reproduce a ZIP member path on disk. Names cannot escape or redirect
    // writes: all parents are app-owned, regular, and the per-file directory is
    // keyed by the verified content, member and assignment scope.
    let top = core.data_dir.join("imported");
    ensure_dir(&top)?;
    ensure_dir(&top.join("local-lms"))?;
    let mut newly = Vec::new();
    let save = (|| -> Result<(), String> {
        for (path, x) in &copies {
            ensure_dir(path.parent().ok_or(BAD)?)?;
            match std::fs::symlink_metadata(path) {
                Ok(m) => {
                    if link(&m)
                        || !m.is_file()
                        || digest(&vault::read_document(path).map_err(|e| e.to_string())?) != x.hash
                    {
                        return Err(STALE.into());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    vault::write_import_file(path, &x.bytes, true).map_err(|e| e.to_string())?;
                    newly.push(path.clone());
                    if x.mtime > 0 {
                        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
                            let _ = f.set_modified(
                                std::time::UNIX_EPOCH + std::time::Duration::from_secs(x.mtime),
                            );
                        }
                    }
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    })();
    let result = save.and_then(|_| apply_files(core, &p.clone().with("rows", rows), paths));
    if result.is_err() {
        let keep = used(core);
        for p in newly {
            if !keep.contains(p.to_string_lossy().as_ref()) {
                let _ = std::fs::remove_file(&p);
                if let Some(dir) = p.parent() {
                    let _ = std::fs::remove_dir(dir);
                }
            }
        }
    }
    result
}
