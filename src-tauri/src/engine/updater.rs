//! Stable Evalvium update channel. Windows stages only the exact current
//! edition's verified official release executable. macOS/Linux use manual packages.
use super::core::{now_s, Core};
use super::json::{self, Json};

pub const REPO: &str = "ASpezio/Evalvium";
#[cfg(any(windows, test))]
pub const EXE_ASSET: &str = if cfg!(feature = "journal-only") {
    "Evalvium-Journal.exe"
} else if cfg!(feature = "checking-only") {
    "Evalvium-Checking.exe"
} else {
    "Evalvium.exe"
};
#[cfg(any(windows, test))]
const SETUP_ASSET: &str = if cfg!(feature = "journal-only") {
    "Evalvium-Journal-Setup.exe"
} else if cfg!(feature = "checking-only") {
    "Evalvium-Checking-Setup.exe"
} else {
    "Evalvium-Setup.exe"
};
const MIN_EXECUTABLE: u64 = 500_000;
const MAX_ASSET: u64 = 512 * 1024 * 1024;
/// Keep the entire version stamp in native binaries, independent of OS
/// resources; black_box prevents the optimizer from retaining only its suffix.
const BUILD_STAMP: &str = concat!("EVALVIUM_BUILD=", env!("CARGO_PKG_VERSION"), ";");
fn current_version() -> &'static str {
    let stamp = std::hint::black_box(BUILD_STAMP);
    stamp
        .strip_prefix("EVALVIUM_BUILD=")
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or("")
}
fn version_tuple(v: &str) -> Option<[u32; 3]> {
    let mut parts = [0; 3];
    let mut fields = v.split('.');
    for value in &mut parts {
        let n = fields.next()?;
        if n.is_empty()
            || n.len() > 10
            || n.len() > 1 && n.starts_with('0')
            || !n.bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        *value = n.parse().ok()?;
    }
    fields.next().is_none().then_some(parts)
}
pub fn newer(remote: &str, local: &str) -> bool {
    version_tuple(remote.strip_prefix('v').unwrap_or(remote))
        .zip(version_tuple(local.strip_prefix('v').unwrap_or(local)))
        .is_some_and(|(r, l)| r > l)
}
fn page_url(tag: &str) -> String {
    format!("https://github.com/{REPO}/releases/tag/{tag}")
}
fn asset_url(tag: &str, name: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/{tag}/{name}")
}
fn latest_api() -> String {
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}
fn github_headers() -> Vec<(String, String)> {
    vec![
        ("User-Agent".into(), "Evalvium".into()),
        ("Accept".into(), "application/vnd.github+json".into()),
    ]
}
fn release_tag(j: &Json) -> Result<(String, String), String> {
    let tag = j.get("tag_name").str_or("");
    let ver = tag
        .strip_prefix('v')
        .filter(|v| version_tuple(v).is_some())
        .ok_or("Недопустимый номер стабильной версии Evalvium.")?
        .to_owned();
    if j.get("draft").as_bool() != Some(false)
        || j.get("prerelease").as_bool() != Some(false)
        || j.get("html_url").as_str() != Some(page_url(&tag).as_str())
    {
        return Err("Неверные данные стабильного релиза Evalvium.".into());
    }
    Ok((tag, ver))
}
fn digest_hex(d: &str) -> Option<&str> {
    let s = d.strip_prefix("sha256:")?;
    (s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())).then_some(s)
}
fn asset_size(a: &Json, min: u64) -> Option<u64> {
    let n = a.get("size").as_f64()?;
    (n.is_finite() && n.fract() == 0. && n >= min as f64 && n <= MAX_ASSET as f64)
        .then_some(n as u64)
}
/// Exact canonical URL, one non-ambiguous uploaded asset, integral bounded size
/// and the release API's SHA-256. Never trust a browser-supplied alternate URL.
fn verified_asset<'a>(j: &'a Json, tag: &str, name: &str, min: u64) -> Option<&'a Json> {
    let mut items = j
        .get("assets")
        .as_arr()
        .iter()
        .filter(|a| a.get("name").as_str() == Some(name));
    let a = items.next()?;
    if items.next().is_some()
        || a.get("state").as_str() != Some("uploaded")
        || a.get("browser_download_url").as_str() != Some(asset_url(tag, name).as_str())
        || asset_size(a, min).is_none()
        || digest_hex(a.get("digest").as_str()?).is_none()
    {
        return None;
    }
    Some(a)
}
/// Нужно ли проверять при запуске: режим start — всегда, weekly — раз в 7 дней.
pub fn due(settings: &Json) -> bool {
    let u = settings.get("updates");
    match u.get("mode").str_or("start").as_str() {
        "start" => true,
        "weekly" => now_s().saturating_sub(u.get("last_check").f64_or(0.0) as u64) >= 7 * 86400,
        _ => false,
    }
}

/// Последний релиз на GitHub.
pub fn check(core: &Core) -> Result<Json, String> {
    let url = latest_api();
    let h = github_headers();
    let r = core
        .http
        .request("GET", &url, &h, None, 20)
        .map_err(|e| format!("Не удалось связаться с GitHub: {}", e))?;
    if r.status == 404 {
        // 404 бывает в двух случаях: релизов ещё нет — или репозиторий закрыт (для приложения
        // закрытый репозиторий выглядит как несуществующий). Различаем по самому репозиторию.
        let repo = core
            .http
            .request(
                "GET",
                &format!("https://api.github.com/repos/{}", REPO),
                &h,
                None,
                20,
            )
            .map(|x| x.status)
            .unwrap_or(0);
        let msg = if repo == 404 {
            "Не удалось открыть страницу релизов: репозиторий на GitHub закрыт (приватный) или удалён. Обновления работают только у открытого репозитория — или скачайте новую версию со страницы Releases вручную."
        } else {
            "В репозитории ещё нет опубликованных версий"
        };
        return Ok(Json::obj()
            .with("available", false)
            .with("current", current_version())
            .with("message", msg)
            .with("closed", repo == 404));
    }
    if !(200..300).contains(&r.status) {
        return Err(format!("GitHub ответил ошибкой {}", r.status));
    }
    let j = json::parse(&r.body).map_err(|_| "Непонятный ответ GitHub".to_string())?;
    #[cfg(windows)]
    let result = release_info(&j, current_version())?;
    #[cfg(not(windows))]
    let result = unix_release(
        &j,
        current_version(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        core.settings().get("ui_language").as_str() == Some("en"),
    )?;
    // Публикация метаданных и загрузка EXE не атомарны. В этот момент
    // не сообщаем «уже последняя» и не откладываем следующую проверку на неделю.
    if result.get("pending").bool_or(false) {
        return Ok(result);
    }
    let checked = now_s();
    {
        let mut st = core.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut u = st.get("updates").clone();
        if u.is_null() {
            u = Json::obj();
        }
        u.set("last_check", checked);
        st.set("updates", u);
    }
    core.save_settings();
    Ok(result.with("last_check", checked))
}

// A package manager or the user updates Unix app bundles. Never use Windows
// download/apply, and never trust URLs or filenames supplied by release notes.
#[cfg(any(not(windows), test))]
fn unix_release(j: &Json, current: &str, os: &str, arch: &str, en: bool) -> Result<Json, String> {
    let (tag, ver) = release_tag(j)?;
    let upgrade = newer(&ver, current);
    let mut out = Json::obj()
        .with("available", false)
        .with("manual", upgrade)
        .with("pending", false)
        .with("current", current)
        .with("version", &ver)
        .with("page", page_url(&tag));
    if !upgrade {
        return Ok(out);
    }
    let edition = if cfg!(feature = "checking-only") {
        "Checking"
    } else if cfg!(feature = "journal-only") {
        "Journal"
    } else {
        "Full"
    };
    let extensions: &[(&str, &str)] = match (os, arch) {
        ("macos", "aarch64" | "x86_64") => &[(arch, "dmg"), ("universal", "dmg")],
        ("linux", "aarch64" | "x86_64") => &[(arch, "AppImage"), (arch, "deb")],
        _ => &[],
    };
    let matching = extensions.iter().find_map(|(a, ext)| {
        let name = format!("Evalvium-{edition}-{os}-{a}.{ext}");
        verified_asset(j, &tag, &name, MIN_EXECUTABLE).map(|a| (asset_url(&tag, &name), a))
    });
    let text=match(en,matching.is_some()){
        (true,true)=>format!("Version {ver} is available. Install the package for your system manually."),
        (true,false)=>format!("Version {ver} is published, but no verified package for this system and edition is available yet."),
        (false,true)=>format!("Вышла версия {ver}. Установите пакет для вашей системы вручную."),
        (false,false)=>format!("Вышла версия {ver}, но проверенный пакет для вашей системы и редакции пока недоступен."),
    };
    if let Some((url, a)) = matching {
        out.set("setup_url", url);
        out.set("setup_digest", a.get("digest").clone());
    } else {
        out.set("setup_url", "");
        out.set("pending", true);
    }
    out.set("message", text);
    Ok(out)
}

#[cfg(any(windows, test))]
fn release_info(j: &Json, cur: &str) -> Result<Json, String> {
    let (tag, version) = release_tag(j)?;
    let upgrade = newer(&version, cur);
    let exe = verified_asset(j, &tag, EXE_ASSET, MIN_EXECUTABLE);
    let setup = verified_asset(j, &tag, SETUP_ASSET, MIN_EXECUTABLE);
    let complete = exe.is_some() && setup.is_some();
    let mut out = Json::obj()
        .with("available", upgrade && complete)
        .with("pending", upgrade && !complete)
        .with("current", cur)
        .with("version", &version)
        .with("name", j.get("name").str_or(&tag))
        .with("notes", j.get("body").str_or(""))
        .with("published", j.get("published_at").str_or(""))
        .with("page", page_url(&tag));
    if let Some(a) = setup {
        out.set("setup_url", a.get("browser_download_url").clone());
        out.set("setup_digest", a.get("digest").clone());
    } else {
        out.set("setup_url", "");
    }
    if upgrade && complete {
        let a = exe.unwrap();
        out.set("url", a.get("browser_download_url").clone());
        out.set("size", a.get("size").clone());
        out.set("digest", a.get("digest").clone());
    } else if upgrade {
        out.set("message",format!("Вышла версия {version}, но проверенные файлы для вашей редакции ещё недоступны. Повторите проверку позже."));
    }
    Ok(out)
}

#[cfg(any(windows, test))]
fn compatible(bytes: &[u8], version: &str) -> bool {
    // Reject a text file with a copied marker or a PE for another architecture.
    // The full content still must match the release API SHA-256.
    if bytes.get(..2) != Some(b"MZ") {
        return false;
    }
    let Some(offset) = bytes
        .get(0x3c..0x40)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map(u32::from_le_bytes)
        .map(|x| x as usize)
    else {
        return false;
    };
    if offset < 0x40 || bytes.get(offset..offset.saturating_add(4)) != Some(b"PE\0\0") {
        return false;
    }
    let u16at = |n: usize| {
        bytes
            .get(n..n.saturating_add(2))
            .and_then(|b| <[u8; 2]>::try_from(b).ok())
            .map(u16::from_le_bytes)
    };
    let machine = match std::env::consts::ARCH {
        "x86_64" => 0x8664,
        "aarch64" => 0xaa64,
        _ => return false,
    };
    let Some(sections) = u16at(offset.saturating_add(6)) else {
        return false;
    };
    let Some(optional) = u16at(offset.saturating_add(20)) else {
        return false;
    };
    let Some(characteristics) = u16at(offset.saturating_add(22)) else {
        return false;
    };
    let Some(section_end) = offset
        .checked_add(24 + optional as usize)
        .and_then(|i| i.checked_add(40 * sections as usize))
    else {
        return false;
    };
    if u16at(offset.saturating_add(4)) != Some(machine)
        || sections == 0
        || sections > 96
        || optional < 112
        || characteristics & 2 == 0
        || u16at(offset.saturating_add(24)) != Some(0x20b)
        || section_end > bytes.len()
    {
        return false;
    }
    let marker = super::edition::MARKER.as_bytes();
    let stamp = format!("EVALVIUM_BUILD={version};");
    bytes.windows(marker.len()).any(|x| x == marker)
        && bytes.windows(stamp.len()).any(|x| x == stamp.as_bytes())
}
#[cfg(any(windows, test))]
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
#[cfg(any(windows, test))]
fn hash_bytes(bytes: &[u8]) -> String {
    super::vault::hex(&super::crypto::sha256(bytes))
}
#[cfg(any(windows, test))]
fn ordinary_file(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        m.file_type().is_file()
    })
}
#[cfg(any(windows, test))]
fn ordinary_dir(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        m.file_type().is_dir()
    })
}
#[cfg(any(windows, test))]
#[derive(Clone)]
struct Prepared {
    version: String,
    size: u64,
    digest: String,
    script: String,
    exe: std::path::PathBuf,
}
#[cfg(any(windows, test))]
fn prepared() -> &'static std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Prepared>>
{
    static M: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Prepared>>,
    > = std::sync::OnceLock::new();
    M.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
#[cfg(any(windows, test))]
static UPDATE_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(any(windows, test))]
fn verify_download_metadata(
    core: &Core,
    url: &str,
    version: &str,
    size: u64,
    digest: &str,
) -> Result<String, String> {
    if version_tuple(version).is_none()
        || !newer(version, current_version())
        || url != asset_url(&format!("v{version}"), EXE_ASSET)
        || !(MIN_EXECUTABLE..=MAX_ASSET).contains(&size)
        || digest_hex(digest).is_none()
    {
        return Err(
            "Неверный адрес, версия, размер или контрольная сумма обновления Evalvium.".into(),
        );
    }
    // Re-read official metadata just before staging; a stale or edited UI
    // confirmation cannot authorize arbitrary version, digest or asset.
    let response = core
        .http
        .request("GET", &latest_api(), &github_headers(), None, 20)
        .map_err(|_| "Не удалось подтвердить актуальный релиз Evalvium.")?;
    if response.status != 200 {
        return Err("Не удалось подтвердить актуальный релиз Evalvium.".into());
    }
    let j = json::parse(&response.body).map_err(|_| "Некорректные данные релиза Evalvium.")?;
    let info = release_info(&j, current_version())?;
    if !info.get("available").bool_or(false)
        || info.get("version").as_str() != Some(version)
        || info.get("url").as_str() != Some(url)
        || asset_size(&info, MIN_EXECUTABLE) != Some(size)
        || !info
            .get("digest")
            .as_str()
            .is_some_and(|x| x.eq_ignore_ascii_case(digest))
    {
        return Err("Релиз или файл обновления изменился. Повторите проверку обновлений.".into());
    }
    Ok(digest_hex(digest).unwrap().to_ascii_lowercase())
}

#[cfg(any(windows, test))]
fn replacement_script(
    exe: &std::path::Path,
    new: &std::path::Path,
    pid: u32,
    version: &str,
    sha: &str,
) -> String {
    let edition = if cfg!(feature = "journal-only") {
        "journal"
    } else if cfg!(feature = "checking-only") {
        "checking"
    } else {
        "full"
    };
    format!(
        r#"$ErrorActionPreference = 'Stop'
$exe = {exe}
$new = {new}
$want = {sha}
$version = {version}
$edition = {edition}
for ($i=0; $i -lt 120 -and (Get-Process -Id {pid} -ErrorAction SilentlyContinue); $i++) {{ Start-Sleep -Milliseconds 500 }}
if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ exit 1 }}
$candidate = $exe + '.evalvium-new.' + [Guid]::NewGuid().ToString('N')
$backup = $exe + '.evalvium-old.' + [Guid]::NewGuid().ToString('N')
$ok = $false
$previousHash = $null
try {{
  $previousHash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
  if ((Get-FileHash -LiteralPath $new -Algorithm SHA256).Hash -ine $want) {{ throw 'Invalid update hash' }}
  [IO.File]::Copy($new, $candidate, $false)
  if ((Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash -ine $want) {{ throw 'Invalid staged executable hash' }}
  for ($i=0; $i -lt 20 -and -not $ok; $i++) {{
    try {{ [IO.File]::Replace($candidate, $exe, $backup, $true); $ok = $true }}
    catch {{ if ((Test-Path -LiteralPath $exe) -and ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ieq $want)) {{ $ok=$true }} else {{ Start-Sleep -Milliseconds 500 }} }}
  }}
  if ($ok -and ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ine $want)) {{
    if (Test-Path -LiteralPath $backup) {{ [IO.File]::Replace($backup, $exe, $null, $true) }}
    $ok = $false
  }}
  if ($ok) {{
    if (Test-Path -LiteralPath $backup) {{ Move-Item -LiteralPath $backup -Destination ($exe + '.old') -Force -ErrorAction SilentlyContinue }}
    $installed = [IO.Path]::GetDirectoryName($exe).TrimEnd('\')
    foreach ($k in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ProverkaZadaniy','HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ProverkaZadaniy')) {{
      try {{
        $reg = Get-ItemProperty -LiteralPath $k
        if ($reg.InstallLocation -and $reg.Edition -eq $edition -and [IO.Path]::GetFullPath($reg.InstallLocation).TrimEnd('\') -ieq $installed) {{
          Set-ItemProperty -LiteralPath $k -Name DisplayVersion -Value $version
        }}
      }} catch {{}}
    }}
  }}
}} catch {{
  if ($previousHash -and (Test-Path -LiteralPath $backup)) {{
    try {{
      if ((Get-FileHash -LiteralPath $backup -Algorithm SHA256).Hash -ieq $previousHash -and
          (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ine $want) {{
        [IO.File]::Replace($backup, $exe, $null, $true)
      }}
    }} catch {{}}
  }}
}}
finally {{
  Remove-Item -LiteralPath $candidate -Force -ErrorAction SilentlyContinue
  # The existing executable is untouched on failed staging/replacement.
  if (Test-Path -LiteralPath $exe) {{
    try {{
      $actual = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
      if ($actual -ieq $want -or ($previousHash -and $actual -ieq $previousHash)) {{
        Start-Process -FilePath 'explorer.exe' -ArgumentList ('"' + $exe + '"')
      }}
    }} catch {{}}
  }}
}}
if (-not $ok) {{ exit 1 }}
"#,
        exe = ps_quote(&exe.to_string_lossy()),
        new = ps_quote(&new.to_string_lossy()),
        pid = pid,
        version = ps_quote(version),
        sha = ps_quote(sha),
        edition = ps_quote(edition)
    )
}

/// Download the exact official binary and prepare a verified replacement.
pub fn download(
    core: &Core,
    url: &str,
    version: &str,
    size: u64,
    digest: &str,
) -> Result<String, String> {
    #[cfg(windows)]
    {
        download_windows(core, url, version, size, digest)
    }
    #[cfg(not(windows))]
    {
        let _ = (core, url, version, size, digest);
        Err(manual_only(core))
    }
}
#[cfg(not(windows))]
fn manual_only(core: &Core) -> String {
    if core.settings().get("ui_language").as_str() == Some("en") {
        "Install your platform package manually.".into()
    } else {
        "Установите пакет для своей системы вручную.".into()
    }
}

#[cfg(any(windows, test))]
fn download_windows(
    core: &Core,
    url: &str,
    version: &str,
    expected_size: u64,
    digest: &str,
) -> Result<String, String> {
    let _guard = UPDATE_GATE
        .try_lock()
        .map_err(|_| "Проверка обновления уже выполняется.")?;
    prepared()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&core.data_dir);
    let sha = verify_download_metadata(core, url, version, expected_size, digest)?;
    let dir = core.data_dir.join("updates");
    if dir.try_exists().map_err(|e| e.to_string())? {
        if !ordinary_dir(&dir) {
            return Err("Папка обновления недоступна.".into());
        }
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = (|| -> Result<String, String> {
        let new = dir.join(EXE_ASSET);
        let last = std::sync::Mutex::new(std::time::Instant::now());
        let received = core.http.download(url, &new, &|got, total| {
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if l.elapsed().as_millis() > 250 || got == total {
                *l = std::time::Instant::now();
                (core.emit)(
                    "update_progress",
                    Json::obj()
                        .with("got", got)
                        .with("total", total)
                        .to_string(),
                );
            }
        })?;
        if received != expected_size
            || !ordinary_file(&new)
            || std::fs::metadata(&new).map(|m| m.len()).unwrap_or(0) != expected_size
        {
            return Err("Размер файла не совпадает с релизом. Приложение не изменено.".into());
        }
        let bytes = std::fs::read(&new).map_err(|e| e.to_string())?;
        if bytes.len() as u64 != expected_size || hash_bytes(&bytes) != sha {
            return Err(
                "Контрольная сумма файла не совпадает с релизом. Приложение не изменено.".into(),
            );
        }
        if !compatible(&bytes, version) {
            return Err(
                "Редакция, архитектура, формат или версия файла не соответствуют релизу Evalvium."
                    .into(),
            );
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let script = replacement_script(&exe, &new, std::process::id(), version, &sha);
        let sp = dir.join("apply.ps1");
        let mut encoded = vec![0xef, 0xbb, 0xbf];
        encoded.extend_from_slice(script.as_bytes());
        std::fs::write(&sp, &encoded).map_err(|e| e.to_string())?;
        prepared().lock().unwrap_or_else(|e| e.into_inner()).insert(
            core.data_dir.clone(),
            Prepared {
                version: version.into(),
                size: expected_size,
                digest: sha,
                script,
                exe,
            },
        );
        Ok(sp.to_string_lossy().to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

#[cfg(any(windows, test))]
fn verified_stage(core: &Core, script: &str) -> Result<Prepared, String> {
    let prepared = prepared()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&core.data_dir)
        .cloned()
        .ok_or("Сначала скачайте обновление заново в этом запуске приложения.")?;
    let dir = core.data_dir.join("updates");
    let sp = dir.join("apply.ps1");
    let new = dir.join(EXE_ASSET);
    if std::path::Path::new(script) != sp
        || !ordinary_dir(&dir)
        || !ordinary_file(&sp)
        || !ordinary_file(&new)
        || std::env::current_exe().ok().as_ref() != Some(&prepared.exe)
    {
        return Err("Файлы подготовленного обновления изменились.".into());
    }
    let mut expected_script = vec![0xef, 0xbb, 0xbf];
    expected_script.extend_from_slice(prepared.script.as_bytes());
    if !std::fs::read(&sp).is_ok_and(|x| x == expected_script)
        || std::fs::metadata(&new).map(|m| m.len()).unwrap_or(0) != prepared.size
    {
        return Err("Файлы подготовленного обновления изменились.".into());
    }
    let bytes = std::fs::read(&new).map_err(|e| e.to_string())?;
    if bytes.len() as u64 != prepared.size
        || hash_bytes(&bytes) != prepared.digest
        || !compatible(&bytes, &prepared.version)
    {
        return Err("Файл подготовленного обновления не прошёл повторную проверку.".into());
    }
    Ok(prepared)
}

/// Apply only a receipt generated during this process. Execute the verified
/// script from memory (encoded UTF-16), not a mutable file, including for UAC.
pub fn apply_and_exit(core: &Core, script: &str) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = script;
        return Err(manual_only(core));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _guard = UPDATE_GATE
            .try_lock()
            .map_err(|_| "Подготовка обновления ещё выполняется.")?;
        let stage = verified_stage(core, script)?;
        core.try_save_session()?;
        core.journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .save()?;
        core.try_save_settings()?;
        let encoded = super::api::b64(
            &stage
                .script
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        let writable = stage
            .exe
            .parent()
            .is_some_and(|d| tempfile::NamedTempFile::new_in(d).is_ok());
        if writable {
            std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-EncodedCommand",
                    &encoded,
                ])
                .creation_flags(0x08000000)
                .spawn()
                .map_err(|e| format!("Не удалось запустить обновление: {e}"))?;
        } else {
            let inner=format!("$ErrorActionPreference='Stop'; Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand','{encoded}'");
            let st = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    &inner,
                ])
                .creation_flags(0x08000000)
                .status()
                .map_err(|e| format!("Не удалось запустить обновление: {e}"))?;
            if !st.success() {
                return Err("Для установки для всех пользователей подтвердите запрос администратора или скачайте официальный установщик.".into());
            }
        }
        prepared()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&core.data_dir);
        #[cfg(not(feature = "journal-only"))]
        super::llamacpp::stop_all();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            std::process::exit(0);
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TAG: &str = "v9.8.7";
    const VER: &str = "9.8.7";
    const SIZE: u64 = 600_000;
    fn digest() -> String {
        format!("sha256:{}", "a".repeat(64))
    }
    fn asset(name: &str, tag: &str) -> Json {
        Json::obj()
            .with("name", name)
            .with("state", "uploaded")
            .with("browser_download_url", asset_url(tag, name))
            .with("size", SIZE)
            .with("digest", digest())
    }
    fn release(tag: &str, assets: Vec<Json>) -> Json {
        Json::obj()
            .with("tag_name", tag)
            .with("html_url", page_url(tag))
            .with("draft", false)
            .with("prerelease", false)
            .with("assets", Json::Arr(assets))
    }
    fn both() -> Vec<Json> {
        vec![asset(EXE_ASSET, TAG), asset(SETUP_ASSET, TAG)]
    }
    #[test]
    fn exact_release_identity_and_stable_version() {
        for bad in [
            "",
            "9.8.7",
            "V9.8.7",
            "v9",
            "v9.8",
            "v09.8.7",
            "v9.8.7-beta",
            "v9.8.7+build",
            "v9.8.7/abc",
            "v9.8.7\n",
            "v9.8.7?x",
            "v99999999999.0.0",
        ] {
            assert!(
                release_info(&release(bad, both()), "3.0.0").is_err(),
                "{bad}"
            );
        }
        let good = release(TAG, both());
        assert!(release_info(
            &good.clone().with(
                "html_url",
                "https://github.com/ASpezio/Other/releases/tag/v9.8.7"
            ),
            "3.0.0"
        )
        .is_err());
        assert!(release_info(&good.clone().with("draft", true), "3.0.0").is_err());
        assert!(release_info(&good.clone().with("prerelease", true), "3.0.0").is_err());
        for installed in [VER, "9.8.8"] {
            let info = release_info(&good, installed).unwrap();
            assert!(!info.get("available").bool_or(true));
            assert!(!info.get("pending").bool_or(true));
            assert!(info.get("url").is_null());
        }
    }

    #[test]
    fn windows_release_requires_exact_edition_and_both_verified_assets() {
        let mut files: Vec<_> = [
            "Evalvium.exe",
            "Evalvium-Checking.exe",
            "Evalvium-Journal.exe",
            "Evalvium-Setup.exe",
            "Evalvium-Checking-Setup.exe",
            "Evalvium-Journal-Setup.exe",
        ]
        .iter()
        .filter(|&&name| name != EXE_ASSET && name != SETUP_ASSET)
        .map(|name| asset(name, TAG))
        .collect();
        let info = |a: Vec<Json>| release_info(&release(TAG, a), "3.0.0").unwrap();
        assert!(info(files.clone()).get("pending").bool_or(false));
        files.push(asset(EXE_ASSET, TAG));
        let p = info(files.clone());
        assert!(p.get("pending").bool_or(false));
        assert!(!p.get("available").bool_or(true));
        assert!(p.get("url").is_null());
        files.push(asset(SETUP_ASSET, TAG));
        for _ in 0..files.len() {
            let r = info(files.clone());
            assert!(r.get("available").bool_or(false));
            assert!(!r.get("pending").bool_or(true));
            assert_eq!(
                r.get("url").as_str(),
                Some(asset_url(TAG, EXE_ASSET).as_str())
            );
            assert_eq!(
                r.get("setup_url").as_str(),
                Some(asset_url(TAG, SETUP_ASSET).as_str())
            );
            files.rotate_left(1);
        }
        let mut duplicate = files.clone();
        duplicate.push(asset(EXE_ASSET, TAG));
        assert!(info(duplicate).get("pending").bool_or(false));
    }

    #[test]
    fn windows_asset_metadata_rejects_malformed_and_foreign_paths() {
        let bad_urls = [
            format!("https://github.com/ASpezio/Other/releases/download/{TAG}/{EXE_ASSET}"),
            format!("https://github.com/{REPO}/releases/download/v9.8.8/{EXE_ASSET}"),
            format!("https://github.com/{REPO}/releases/download/{TAG}/Evalvium-Unknown.exe"),
            format!("https://github.com/{REPO}/releases/download/{TAG}/{EXE_ASSET}?x=1"),
            format!("https://github.com.evil.example/{REPO}/releases/download/{TAG}/{EXE_ASSET}"),
            format!("https://objects.githubusercontent.com/{EXE_ASSET}"),
            format!("http://github.com/{REPO}/releases/download/{TAG}/{EXE_ASSET}"),
        ];
        let make =
            |a| release_info(&release(TAG, vec![a, asset(SETUP_ASSET, TAG)]), "3.0.0").unwrap();
        for url in bad_urls {
            let r = make(asset(EXE_ASSET, TAG).with("browser_download_url", url));
            assert!(r.get("pending").bool_or(false));
            assert!(r.get("url").is_null());
        }
        for change in [
            asset(EXE_ASSET, TAG).with("digest", ""),
            asset(EXE_ASSET, TAG).with("digest", "sha256:bad"),
            asset(EXE_ASSET, TAG).with("digest", format!("sha256:{}", "z".repeat(64))),
            asset(EXE_ASSET, TAG).with("state", "starter"),
            asset(EXE_ASSET, TAG).with("size", 499_999),
            asset(EXE_ASSET, TAG).with("size", 600_000.1),
            asset(EXE_ASSET, TAG).with("size", MAX_ASSET + 1),
        ] {
            assert!(make(change).get("pending").bool_or(false))
        }
        let bad_setup = release(
            TAG,
            vec![
                asset(EXE_ASSET, TAG),
                asset(SETUP_ASSET, TAG)
                    .with("browser_download_url", "https://example.invalid/setup.exe"),
            ],
        );
        let r = release_info(&bad_setup, "3.0.0").unwrap();
        assert!(r.get("pending").bool_or(false));
        assert_eq!(r.get("setup_url").as_str(), Some(""));
    }

    fn fixture(version: &str) -> Vec<u8> {
        let mut b = vec![0u8; SIZE as usize];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let machine = match std::env::consts::ARCH {
            "aarch64" => 0xaa64u16,
            _ => 0x8664u16,
        };
        b[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
        b[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        b[0x94..0x96].copy_from_slice(&0xf0u16.to_le_bytes());
        b[0x96..0x98].copy_from_slice(&2u16.to_le_bytes());
        b[0x98..0x9a].copy_from_slice(&0x20bu16.to_le_bytes());
        let marks = format!("{}EVALVIUM_BUILD={version};", super::super::edition::MARKER);
        b[1024..1024 + marks.len()].copy_from_slice(marks.as_bytes());
        b
    }

    #[test]
    fn binary_checks_format_architecture_edition_and_version() {
        let ok = fixture(VER);
        assert!(compatible(&ok, VER));
        assert!(!compatible(&ok, "9.8.8"));
        assert!(!compatible(&[], VER));
        let mut bad = ok.clone();
        bad[0] = 0;
        assert!(!compatible(&bad, VER));
        let mut bad = ok.clone();
        bad[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!compatible(&bad, VER));
        let mut bad = ok.clone();
        bad[0x84..0x86].copy_from_slice(&0x014cu16.to_le_bytes());
        assert!(!compatible(&bad, VER));
        let mut bad = ok.clone();
        bad[1024] = 0;
        assert!(!compatible(&bad, VER));
    }

    #[test]
    fn windows_staging_rechecks_release_and_detects_tampering() {
        use super::super::http::{HttpClient, HttpResponse};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        struct Download {
            requests: AtomicUsize,
            downloads: AtomicUsize,
            body: std::sync::Mutex<Vec<u8>>,
        }
        let bytes = fixture(VER);
        let expected = format!("sha256:{}", hash_bytes(&bytes));
        let trusted = release(
            TAG,
            vec![
                asset(EXE_ASSET, TAG).with("digest", &expected),
                asset(SETUP_ASSET, TAG),
            ],
        )
        .to_string();
        struct Mock {
            state: Download,
            metadata: String,
        }
        impl HttpClient for Mock {
            fn request(
                &self,
                method: &str,
                url: &str,
                _: &[(String, String)],
                _: Option<&str>,
                _: u64,
            ) -> Result<HttpResponse, String> {
                assert_eq!(method, "GET");
                assert_eq!(url, latest_api());
                self.state.requests.fetch_add(1, Ordering::SeqCst);
                Ok(HttpResponse {
                    status: 200,
                    body: self.metadata.clone(),
                })
            }
            fn download(
                &self,
                url: &str,
                dest: &std::path::Path,
                _: &dyn Fn(u64, u64),
            ) -> Result<u64, String> {
                assert_eq!(url, asset_url(TAG, EXE_ASSET));
                self.state.downloads.fetch_add(1, Ordering::SeqCst);
                let b = self.state.body.lock().unwrap();
                std::fs::write(dest, &*b).unwrap();
                Ok(b.len() as u64)
            }
        }
        let mock = Arc::new(Mock {
            state: Download {
                requests: AtomicUsize::new(0),
                downloads: AtomicUsize::new(0),
                body: std::sync::Mutex::new(bytes.clone()),
            },
            metadata: trusted,
        });
        let dir = tempfile::tempdir().unwrap();
        let core = Core::new(dir.path().to_owned(), mock.clone(), Arc::new(|_, _| {}));
        let dir = dir.path();
        let sp = dir.join("updates/apply.ps1");
        let url = asset_url(TAG, EXE_ASSET);
        assert!(download_windows(
            &core,
            "https://objects.githubusercontent.com/file",
            VER,
            SIZE,
            &expected
        )
        .is_err());
        assert!(download_windows(&core, &url, "9.8.6", SIZE, &expected).is_err());
        assert!(download_windows(&core, &url, VER, SIZE, "").is_err());
        assert_eq!(mock.state.requests.load(Ordering::SeqCst), 0);
        assert!(download_windows(&core, &url, VER, SIZE + 1, &expected).is_err());
        assert!(download_windows(&core, &url, VER, SIZE, &digest()).is_err());
        assert_eq!(mock.state.downloads.load(Ordering::SeqCst), 0);
        assert!(!sp.exists());
        mock.state.body.lock().unwrap()[0] = 0;
        assert!(download_windows(&core, &url, VER, SIZE, &expected).is_err());
        assert!(!sp.exists());
        *mock.state.body.lock().unwrap() = bytes;
        let script = download_windows(&core, &url, VER, SIZE, &expected).unwrap();
        let prepared = verified_stage(&core, &script).unwrap();
        assert_eq!(prepared.exe, std::env::current_exe().unwrap());
        assert!(prepared.script.contains("[IO.File]::Replace"));
        assert!(prepared.script.contains("Get-FileHash"));
        assert!(
            prepared.script.contains("InstallLocation") && prepared.script.contains("$reg.Edition")
        );
        assert!(verified_stage(&core, "foreign.ps1").is_err());
        std::fs::write(&sp, b"tampered").unwrap();
        assert!(verified_stage(&core, &script).is_err());
        let script = download_windows(&core, &url, VER, SIZE, &expected).unwrap();
        let new = dir.join("updates").join(EXE_ASSET);
        let mut b = std::fs::read(&new).unwrap();
        let last = b.len() - 1;
        b[last] ^= 1;
        std::fs::write(new, b).unwrap();
        assert!(verified_stage(&core, &script).is_err());
    }

    #[test]
    fn unix_only_verified_native_packages() {
        let edition = if cfg!(feature = "checking-only") {
            "Checking"
        } else if cfg!(feature = "journal-only") {
            "Journal"
        } else {
            "Full"
        };
        let name = |suffix: &str| format!("Evalvium-{edition}-{suffix}");
        let mut assets = both();
        assets.extend([
            asset(&name("macos-universal.dmg"), TAG),
            asset(&name("linux-x86_64.deb"), TAG),
            asset(&name("linux-aarch64.AppImage"), TAG),
        ]);
        let j = release(TAG, assets);
        for (os, arch, ext) in [
            ("linux", "x86_64", ".deb"),
            ("macos", "aarch64", ".dmg"),
            ("macos", "x86_64", ".dmg"),
            ("linux", "aarch64", ".AppImage"),
            ("linux", "x86", ""),
            ("windows", "x86_64", ""),
        ] {
            let r = unix_release(&j, "3.0.0", os, arch, true).unwrap();
            assert!(r.get("manual").bool_or(false));
            assert!(!r.get("available").bool_or(true));
            assert!(r.get("url").is_null());
            let url = r.get("setup_url").str_or("");
            if ext.is_empty() {
                assert!(url.is_empty());
                assert!(r.get("pending").bool_or(false));
            } else {
                assert!(url.ends_with(ext));
                assert_eq!(r.get("setup_digest").as_str(), Some(digest().as_str()));
                assert!(!r.get("pending").bool_or(true));
            }
        }
        let own = name("linux-x86_64.AppImage");
        for bad in [
            asset(&own, TAG).with("browser_download_url", "https://example.invalid/file"),
            asset(&own, TAG).with("digest", "bad"),
            asset(&own, TAG).with("state", "starter"),
        ] {
            let r =
                unix_release(&release(TAG, vec![bad]), "3.0.0", "linux", "x86_64", false).unwrap();
            assert!(r.get("setup_url").str_or("").is_empty());
            assert!(r.get("pending").bool_or(false));
        }
    }
    #[cfg(not(windows))]
    #[test]
    fn unix_ipc_never_stages_or_executes_even_canonical_windows_asset() {
        use super::super::{api, http::StdHttp};
        let d = tempfile::tempdir().unwrap();
        let c = Core::new(
            d.path().to_owned(),
            std::sync::Arc::new(StdHttp),
            std::sync::Arc::new(|_, _| {}),
        );
        let req = Json::obj()
            .with("url", asset_url(TAG, EXE_ASSET))
            .with("version", VER)
            .with("size", SIZE)
            .with("digest", digest());
        assert!(api::dispatch(&c, "update_download", &req.to_string()).is_err());
        assert!(api::dispatch(
            &c,
            "update_apply",
            &Json::obj().with("script", "updates/apply.ps1").to_string()
        )
        .is_err());
        assert!(!d.path().join("updates").exists());
    }
    #[test]
    fn versions_and_schedule() {
        assert!(newer("v3.10.0", "3.9.9"));
        assert!(!newer("v3.0.0", "3.0.0"));
        assert!(!newer("2", "1.9.9"));
        assert!(!newer("v3.0.1-beta", "3.0.0"));
        let weekly = Json::obj().with(
            "updates",
            Json::obj().with("mode", "weekly").with("last_check", 0),
        );
        assert!(due(&weekly));
        assert!(!due(
            &Json::obj().with("updates", Json::obj().with("mode", "manual"))
        ));
    }
}
