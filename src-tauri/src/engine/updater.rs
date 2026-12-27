//! 2.6.4 is the migration bridge. 2.x binaries continue to use their old names;
//! 3.x is an installer hand-off, never an in-place replacement by an installer.
use super::core::{now_s, Core};
use super::json::{self, Json};
use std::path::{Path, PathBuf};

pub const REPO: &str = "ASpezio/Proverka-Zadaniy";
pub const NEW_REPO: &str = "ASpezio/Evalvium";
pub const EXE_ASSET: &str = if cfg!(feature = "journal-only") { "Proverka-Journal.exe" }
    else if cfg!(feature = "checking-only") { "Proverka-Checking.exe" } else { "ProverkaZadaniy.exe" };
const SETUP_ASSET: &str = if cfg!(feature = "journal-only") { "Proverka-Journal-Setup.exe" }
    else if cfg!(feature = "checking-only") { "Proverka-Checking-Setup.exe" } else { "Proverka-Setup.exe" };
const NEW_EXE_ASSET: &str = if cfg!(feature = "journal-only") { "Evalvium-Journal.exe" }
    else if cfg!(feature = "checking-only") { "Evalvium-Checking.exe" } else { "Evalvium.exe" };
const NEW_SETUP_ASSET: &str = if cfg!(feature = "journal-only") { "Evalvium-Journal-Setup.exe" }
    else if cfg!(feature = "checking-only") { "Evalvium-Checking-Setup.exe" } else { "Evalvium-Setup.exe" };
const EDITION: &str = if cfg!(feature = "journal-only") { "journal" }
    else if cfg!(feature = "checking-only") { "checking" } else { "full" };
const LEGACY_INSTALLED_EXE: &str = "Проверка заданий.exe";
const MIN_SIZE: u64 = 500_000;
pub(super) const MAX_SIZE: u64 = 512 * 1024 * 1024;

fn compatible(bytes: &[u8]) -> bool {
    let marker = super::edition::MARKER.as_bytes();
    bytes.windows(marker.len()).any(|window| window == marker)
}

fn stable(s: &str) -> Option<[u64; 3]> {
    let v = s.strip_prefix('v').unwrap_or(s);
    let p: Vec<_> = v.split('.').collect();
    if p.len()!=3 || p.iter().any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len()>1 && s.starts_with('0'))) {return None;}
    Some([p[0].parse().ok()?,p[1].parse().ok()?,p[2].parse().ok()?])
}
pub fn newer(remote: &str, local: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim().trim_start_matches(['v', 'V']).split(|c: char| c == '.' || c == '-' || c == '+').take(3).map(|x| x.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect()
    };
    let (mut a, mut b) = (parse(remote), parse(local)); a.resize(3,0);b.resize(3,0); a>b
}
pub fn due(settings: &Json) -> bool {
    let u=settings.get("updates");match u.get("mode").str_or("start").as_str(){
        "start"=>true,"weekly"=>now_s().saturating_sub(u.get("last_check").f64_or(0.0) as u64)>=7*86400,_=>false,
    }
}
fn page_url(repo: &str, tag: &str) -> String { format!("https://github.com/{repo}/releases/tag/{tag}") }
fn asset_url(repo: &str, tag: &str, name: &str) -> String { format!("https://github.com/{repo}/releases/download/{tag}/{name}") }
/// A fixed HTTPS allowlist for the initial asset and GitHub's documented
/// release CDN. No credentials, ports, suffix tricks or alternate schemes.
#[allow(dead_code)]
pub fn allowed_download_host(url:&str)->bool {
    if url.chars().any(|c|c.is_control()||c=='\\'||c=='#'){return false;}
    url.strip_prefix("https://").and_then(|s|s.split_once('/')).is_some_and(|(host,path)|
        matches!(host,"github.com"|"objects.githubusercontent.com"|"release-assets.githubusercontent.com")&&!path.is_empty())
}
fn sha256_valid(digest: &str) -> bool {
    digest.strip_prefix("sha256:").is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit()))
}
fn asset_size(a: &Json) -> Option<u64> {
    let n=a.get("size").as_f64()?;
    if n.fract()!=0.0 || n < MIN_SIZE as f64 || n > MAX_SIZE as f64 {return None;}
    Some(n as u64)
}
fn asset<'a>(j:&'a Json,repo:&str,tag:&str,name:&str,mandatory_hash:bool)->Option<&'a Json> {
    let mut iter=j.get("assets").as_arr().iter().filter(|a|a.get("name").as_str()==Some(name));
    let a=iter.next()?;
    if iter.next().is_some() || a.get("state").as_str()!=Some("uploaded") || asset_size(a).is_none()
        || a.get("browser_download_url").as_str()!=Some(asset_url(repo,tag,name).as_str()) { return None; }
    let digest=a.get("digest").str_or("");
    if (mandatory_hash||!digest.is_empty())&&!sha256_valid(&digest){return None;}
    Some(a)
}
/// Release URLs and file names are derived, not trusted as arbitrary links.
fn release_info(j:&Json,cur:&str)->Result<Json,String> {
    let tag=j.get("tag_name").str_or("");
    let v=stable(&tag).ok_or("GitHub не вернул номер стабильной версии.")?;
    let version=tag.strip_prefix('v').unwrap_or(&tag);
    if j.get("draft").bool_or(false)||j.get("prerelease").bool_or(false){return Err("Релиз ещё не опубликован как стабильный.".into());}
    let bridge=v[0]>=3;
    let page=j.get("html_url").str_or("");
    let repo=if page==page_url(NEW_REPO,&tag){NEW_REPO}
        else if !bridge&&page==page_url(REPO,&tag){REPO}
        else {return Err("GitHub вернул страницу другого репозитория или тега.".into());};
    if bridge {
        // GitHub Release REST object has an API URL bound to the same owner/repo.
        let api=j.get("url").str_or("");
        let prefix=format!("https://api.github.com/repos/{NEW_REPO}/releases/");
        if !api.strip_prefix(&prefix).is_some_and(|s|!s.is_empty()&&s.bytes().all(|b|b.is_ascii_digit())){
            return Err("Не подтверждён канонический выпуск Evalvium.".into());
        }
    }
    let needed=if bridge{NEW_SETUP_ASSET}else{EXE_ASSET};
    let setup_name=if bridge{NEW_SETUP_ASSET}else{SETUP_ASSET};
    let binary=asset(j,repo,&tag,needed,bridge);
    let setup=asset(j,repo,&tag,setup_name,bridge);
    let manual_exe=if bridge{asset(j,repo,&tag,NEW_EXE_ASSET,true)}else{None};
    let more=newer(&tag,cur);
    let mut out=Json::obj().with("available",more&&binary.is_some())
        .with("current",cur).with("version",version).with("name",j.get("name").str_or(&tag))
        .with("notes",j.get("body").str_or("")).with("published",j.get("published_at").str_or(""))
        .with("page",page).with("repo",repo).with("tag",tag.as_str()).with("bridge",bridge)
        .with("url",binary.map(|a|a.get("browser_download_url").str_or("")).unwrap_or_default())
        .with("size",binary.and_then(asset_size).unwrap_or(0))
        .with("digest",binary.map(|a|a.get("digest").str_or("")).unwrap_or_default())
        .with("setup_url",setup.map(|a|a.get("browser_download_url").str_or("")).unwrap_or_default())
        .with("manual_exe",manual_exe.map(|_|NEW_EXE_ASSET).unwrap_or_default());
    if more&&binary.is_none(){
        out.set("pending",true);
        out.set("message",format!("Вышла версия {version}, но проверенный файл для вашей редакции пока недоступен. Повторите проверку позже."));
    }
    Ok(out)
}

fn latest(core:&Core,cur:&str)->Result<Json,String> {
    let h=vec![("User-Agent".into(),"proverka-zadaniy".into()),("Accept".into(),"application/vnd.github+json".into())];
    let fetch=|repo:&str| core.http.request("GET",&format!("https://api.github.com/repos/{repo}/releases/latest"),&h,None,20)
        .map_err(|e|format!("Не удалось связаться с GitHub: {e}"));
    // The transport intentionally has no automatic redirects; after the rename
    // use only the exact new endpoint. No following a redirect into other repos.
    let mut r=fetch(NEW_REPO)?;
    if matches!(r.status,404|410) {
        r=fetch(REPO)?;
        if matches!(r.status,301|302|307|308){ r=fetch(NEW_REPO)?; }
    }
    if matches!(r.status,404|410) {
        return Ok(Json::obj().with("available",false).with("current",cur).with("pending",true)
            .with("message","Страница релизов пока недоступна. Повторите проверку позже."));
    }
    if !(200..300).contains(&r.status){return Err(format!("GitHub ответил ошибкой {}",r.status));}
    release_info(&json::parse(&r.body).map_err(|_|"Непонятный ответ GitHub".to_string())?,cur)
}

#[derive(Clone,Debug,PartialEq,Eq)]
struct Install { dir:PathBuf, all_users:bool }
#[derive(Clone,Debug,PartialEq,Eq)]
enum Destination { Installed(Install), Portable, Unknown }
fn same_dir(a:&Path,b:&Path)->bool{
    a.is_absolute()&&b.is_absolute()&&std::fs::canonicalize(a).ok().zip(std::fs::canonicalize(b).ok()).is_some_and(|(a,b)|{
        if cfg!(windows){a.to_string_lossy().to_lowercase()==b.to_string_lossy().to_lowercase()}else{a==b}
    })
}
fn classify(exe:&Path, current:Option<(&Path,&str)>, machine:Option<(&Path,&str)>)->Destination{
    let Some(dir)=exe.parent() else{return Destination::Unknown;};
    if dir.join("portable.txt").exists()||dir.join("Данные/settings.json").exists()||dir.join("proverka-portable.json").exists(){
        return Destination::Portable;
    }
    if exe.file_name().and_then(|n|n.to_str())!=Some(LEGACY_INSTALLED_EXE){return Destination::Unknown;}
    if cfg!(windows) {
        let path=dir.to_string_lossy();let path=path.strip_prefix(r"\\?\").unwrap_or(&path);
        let b=path.as_bytes();
        if b.len()<3||!b[0].is_ascii_alphabetic()||b[1]!=b':'||b[2]!=b'\\' {return Destination::Unknown;}
    }
    let current=current.filter(|(p,_)|same_dir(dir,p));
    let machine=machine.filter(|(p,_)|same_dir(dir,p));
    let all=dir.join("allusers.flag").exists();
    // Reject even dual records of different editions, mismatch or an unknown edition.
    match (current,machine,all) {
        (Some((_,EDITION)),None,false)=>Destination::Installed(Install{dir:dir.into(),all_users:false}),
        (None,Some((_,EDITION)),true)=>Destination::Installed(Install{dir:dir.into(),all_users:true}),
        _=>Destination::Unknown,
    }
}

#[cfg(windows)]
fn registered(machine:bool)->Option<(PathBuf,String)>{
    use std::{ffi::c_void,os::windows::ffi::OsStringExt};
    #[link(name="advapi32")]
    extern "system" {fn RegGetValueW(hkey:isize,sub:*const u16,value:*const u16,flags:u32,kind:*mut u32,data:*mut c_void,bytes:*mut u32)->i32;}
    fn get(hkey:isize,name:&str)->Option<std::ffi::OsString>{
        let sub:Vec<u16>=r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ProverkaZadaniy".encode_utf16().chain([0]).collect();
        let name:Vec<u16>=name.encode_utf16().chain([0]).collect();
        let mut data=[0u16;32768];let mut bytes=(data.len()*2) as u32;
        // REG_SZ and explicit 64-bit registry view, as used by the installer.
        let rc=unsafe{RegGetValueW(hkey,sub.as_ptr(),name.as_ptr(),0x0001_0002,std::ptr::null_mut(),data.as_mut_ptr().cast(),&mut bytes)};
        if rc!=0||bytes<2||bytes as usize>data.len()*2||bytes%2!=0{return None;}
        let data=&data[..bytes as usize/2];
        let len=data.iter().position(|&x|x==0)?;
        if len==0||data[len..].iter().any(|&x|x!=0){return None;}
        Some(std::ffi::OsString::from_wide(&data[..len]))
    }
    let hkey=if machine{-2147483646i32 as isize}else{-2147483647i32 as isize};
    Some((PathBuf::from(get(hkey,"InstallLocation")?),get(hkey,"Edition").and_then(|s|s.into_string().ok()).unwrap_or_default()))
}
fn destination()->Destination{
    let Ok(exe)=std::env::current_exe() else{return Destination::Unknown;};
    #[cfg(windows)]
    {
        let c=registered(false);let m=registered(true);
        classify(&exe,c.as_ref().map(|(p,e)|(p.as_path(),e.as_str())),m.as_ref().map(|(p,e)|(p.as_path(),e.as_str())))
    }
    #[cfg(not(windows))]
    {classify(&exe,None,None)}
}
pub fn check(core:&Core)->Result<Json,String>{
    let mut result=latest(core,env!("CARGO_PKG_VERSION"))?;
    if result.get("available").bool_or(false)&&result.get("bridge").bool_or(false){
        match destination(){
            Destination::Installed(install)=>{result.set("all_users",install.all_users);},
            Destination::Portable=>{result.set("manual",true);result.set("portable",true);result.set("url","");},
            Destination::Unknown=>{result.set("manual",true);result.set("url","");},
        }
    }
    if result.get("pending").bool_or(false){return Ok(result);}
    let checked=now_s();
    {let mut st=core.settings.lock().unwrap_or_else(|e|e.into_inner());let mut u=st.get("updates").clone();if u.is_null(){u=Json::obj();}u.set("last_check",checked);st.set("updates",u);}
    core.save_settings();Ok(result.with("last_check",checked))
}

fn ps_quote(s:&str)->String{format!("'{}'",s.replace('\'',"''"))}
fn script_bytes(s:&str)->Vec<u8>{let mut b=vec![0xef,0xbb,0xbf];b.extend_from_slice(s.as_bytes());b}
fn hash_file(p:&Path,size:u64)->Result<String,String>{
    use sha2::{Sha256,Digest};
    use std::io::Read;
    let mut f=std::fs::File::open(p).map_err(|e|e.to_string())?;
    if f.metadata().map_err(|e|e.to_string())?.len()!=size||!(MIN_SIZE..=MAX_SIZE).contains(&size){
        return Err("Размер файла не совпадает с данными релиза.".into());
    }
    let mut hasher=Sha256::new();let mut total=0u64;let mut buf=[0u8;65536];
    loop{let n=f.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}total+=n as u64;
        if total>size{return Err("Размер файла изменился.".into());}hasher.update(&buf[..n]);}
    if total!=size{return Err("Размер файла изменился.".into());}
    Ok(format!("sha256:{}",super::vault::hex(&hasher.finalize())))
}
fn verify_file(p:&Path,size:u64,digest:&str,bridge:bool)->Result<String,String>{
    let actual=hash_file(p,size)?;
    if (bridge||!digest.is_empty())&&(!sha256_valid(digest)||!actual.eq_ignore_ascii_case(digest)){
        return Err("Контрольная сумма файла не совпадает с данными релиза. Обновление не установлено.".into());
    }
    if bridge {
        use std::io::Read;
        let mut magic=[0u8;2];std::fs::File::open(p).and_then(|mut f|f.read_exact(&mut magic)).map_err(|e|e.to_string())?;
        if &magic!=b"MZ"{return Err("Скачанный файл не является установщиком Windows.".into());}
    }else if !std::fs::read(p).is_ok_and(|bytes|compatible(&bytes)){
        return Err("Файл обновления не соответствует установленной сборке. Приложение не изменено.".into());
    }
    Ok(actual)
}

/// A unique private staging directory held by the live Core — no caller-supplied
/// script or old files are trusted; after successful handoff the script owns it.
pub(super) struct Prepared {
    #[cfg_attr(not(windows),allow(dead_code))]
    dir:tempfile::TempDir, payload:PathBuf, script:PathBuf, script_hash:[u8;32],
    size:u64,digest:String,install:Option<Install>,
}
fn script_header(exe:&Path,payload:&Path,size:u64,digest:&str,pid:u32)->String{
    format!(r#"$ErrorActionPreference = 'Stop'
$exe = {exe}
$payload = {payload}
$expectedSize = {size}
$expectedHash = {digest}
$oldPid = {pid}
$locked = $null
function Recover([string]$message) {{
  try {{ Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.MessageBox]::Show($message, 'Обновление') | Out-Null }} catch {{}}
  if ((-not (Get-Process -Id $oldPid -ErrorAction SilentlyContinue)) -and (Test-Path -LiteralPath $exe -PathType Leaf)) {{
    try {{ Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList ('"' + $exe + '"') }} catch {{}}
  }}
}}
try {{
  for ($i=0; $i -lt 240 -and (Get-Process -Id $oldPid -ErrorAction SilentlyContinue); $i++) {{ Start-Sleep -Milliseconds 500 }}
  if (Get-Process -Id $oldPid -ErrorAction SilentlyContinue) {{ throw 'Программа ещё работает. Установка не начата.' }}
  # Deny write/delete sharing through the hash check, UAC prompt and execution.
  $locked = [IO.File]::Open($payload, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
  if ($locked.Length -ne $expectedSize -or
      (Get-FileHash -InputStream $locked -Algorithm SHA256).Hash -ine $expectedHash) {{ throw 'Скачанный файл изменился. Установка отменена.' }}
  $locked.Position = 0
"#,exe=ps_quote(&exe.to_string_lossy()),payload=ps_quote(&payload.to_string_lossy()),size=size,
digest=ps_quote(digest.strip_prefix("sha256:").unwrap_or("")),pid=pid)
}
fn bridge_script(exe:&Path,payload:&Path,size:u64,digest:&str,pid:u32,install:&Install)->String{
    let mut s=script_header(exe,payload,size,digest,pid);
    // NSIS /D= takes all remaining characters (without surrounding quotes).
    let dir=install.dir.to_string_lossy();
    let dir=dir.strip_prefix(r"\\?\").unwrap_or(&dir);
    let args=format!("/EVALVIUMBRIDGE{} /D={dir}",if install.all_users{" /ALLUSERS"}else{""});
    s.push_str(&format!(r#"
  $arguments = {args}
  $p = Start-Process -FilePath $payload -ArgumentList $arguments {verb}-Wait -PassThru
  if ($p.ExitCode -ne 0) {{ throw 'Установка отменена или завершилась с ошибкой. Открываю прежнюю программу.' }}
  $locked.Dispose()
  try {{ Remove-Item -LiteralPath $payload -Force; Remove-Item -LiteralPath (Join-Path (Split-Path -Parent $payload) 'apply.ps1') -Force; Remove-Item -LiteralPath (Split-Path -Parent $payload) }} catch {{}}
}} catch {{ if ($locked) {{ $locked.Dispose() }}; Recover ([string]$_.Exception.Message); exit 1 }}
"#,args=ps_quote(&args),verb=if install.all_users{"-Verb RunAs "}else{""}));
    s
}
fn legacy_script(exe:&Path,payload:&Path,size:u64,digest:&str,pid:u32,version:&str)->String{
    let mut s=script_header(exe,payload,size,digest,pid);
    s.push_str(&format!(r#"
  $stage = $exe + '.update-' + [Guid]::NewGuid().ToString('N')
  $backup = $exe + '.old-' + [Guid]::NewGuid().ToString('N')
  Copy-Item -LiteralPath $payload -Destination $stage -ErrorAction Stop
  if ((Get-FileHash -LiteralPath $stage -Algorithm SHA256).Hash -ine $expectedHash) {{ throw 'Файл изменился. Обновление отменено.' }}
  [IO.File]::Replace($stage,$exe,$backup,$true)
  foreach ($k in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ProverkaZadaniy','HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ProverkaZadaniy')) {{
    try {{ if (Test-Path $k) {{ $loc=(Get-ItemProperty $k -Name InstallLocation).InstallLocation
      if ($loc -ieq (Split-Path -Parent $exe)) {{ Set-ItemProperty -Path $k -Name DisplayVersion -Value {ver} }} }} }} catch {{}}
  }}
  $locked.Dispose()
  Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList ('"' + $exe + '"')
  try {{ Remove-Item -LiteralPath $payload -Force; Remove-Item -LiteralPath (Join-Path (Split-Path -Parent $payload) 'apply.ps1') -Force; Remove-Item -LiteralPath (Split-Path -Parent $payload) }} catch {{}}
}} catch {{ if ($locked) {{ $locked.Dispose() }}; Recover ([string]$_.Exception.Message); exit 1 }}
"#,ver=ps_quote(version)));
    s
}

fn legacy_url(url:&str,version:&str)->bool{
    stable(version).is_some_and(|v|v[0]==2) && [REPO,NEW_REPO].iter().any(|r|
        [version.to_string(),format!("v{version}")].iter().any(|tag|url==asset_url(r,tag,EXE_ASSET)))
}
fn validate_bridge_request(result:&Json,url:&str,version:&str,size:u64,digest:&str)->Result<(),String>{
    if !result.get("available").bool_or(false)||!result.get("bridge").bool_or(false)
        ||result.get("url").as_str()!=Some(url)||result.get("version").as_str()!=Some(version)
        ||result.get("size").i64_or(-1)!=size as i64||result.get("digest").as_str()!=Some(digest)||!sha256_valid(digest){
        return Err("Выпуск Evalvium изменился или не соответствует вашей редакции. Проверьте обновления снова.".into());
    }
    Ok(())
}
fn requested_bridge(core:&Core,url:&str,version:&str,size:u64,digest:&str)->Result<Install,String>{
    validate_bridge_request(&latest(core,env!("CARGO_PKG_VERSION"))?,url,version,size,digest)?;
    match destination(){
        Destination::Installed(install)=>Ok(install),
        _=>Err("Переносимая или нераспознанная установка. Скачайте нужную редакцию вручную; профиль не перемещается.".into())
    }
}
pub fn download(core:&Core,url:&str,version:&str,size:u64,digest:&str)->Result<String,String>{
    *core.update_prepared.lock().unwrap_or_else(|e|e.into_inner())=None;
    let v=stable(version).ok_or("Некорректный номер версии.")?;
    if !(MIN_SIZE..=MAX_SIZE).contains(&size)||!newer(version,env!("CARGO_PKG_VERSION")){return Err("Некорректная версия или размер файла обновления.".into());}
    let bridge=v[0]>=3;
    let install=if bridge{Some(requested_bridge(core,url,version,size,digest)?)}else{
        if !legacy_url(url,version)||(!digest.is_empty()&&!sha256_valid(digest)){return Err("Для этой сборки нужен файл обновления с официальной страницы соответствующей версии.".into());}
        None
    };
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    stage_download(core,url,version,size,digest,install,&exe)
}
fn stage_download(core:&Core,url:&str,version:&str,size:u64,digest:&str,install:Option<Install>,exe:&Path)->Result<String,String>{
    let bridge=install.is_some();
    // Only one staged update per process. Never recursively delete a caller's path.
    let mut prepared=core.update_prepared.lock().unwrap_or_else(|e|e.into_inner());
    *prepared=None;
    // Do not stage executable code in a potentially shared/custom profile directory.
    let dir=tempfile::Builder::new().prefix("pv-update-").tempdir().map_err(|e|e.to_string())?;
    let payload=dir.path().join(if bridge{NEW_SETUP_ASSET}else{EXE_ASSET});
    let last=std::sync::Mutex::new(std::time::Instant::now());
    core.http.download_update(url,&payload,size,&|got,total|{
        let mut l=last.lock().unwrap_or_else(|e|e.into_inner());
        if l.elapsed().as_millis()>250||got==total{*l=std::time::Instant::now();(core.emit)("update_progress",Json::obj().with("got",got).with("total",total).to_string());}
    })?;
    let actual=verify_file(&payload,size,digest,bridge)?;
    let pid=std::process::id();
    let script=dir.path().join("apply.ps1");
    let bytes=script_bytes(&match &install{Some(i)=>bridge_script(exe,&payload,size,&actual,pid,i),None=>legacy_script(exe,&payload,size,&actual,pid,version)});
    std::fs::write(&script,&bytes).map_err(|e|e.to_string())?;
    let result=script.to_string_lossy().to_string();
    *prepared=Some(Prepared{dir,payload,script,script_hash:super::crypto::sha256(&bytes),size,digest:actual,install});
    Ok(result)
}
pub fn apply_and_exit(core:&Core,script:&str)->Result<(),String>{
    #[allow(unused_mut)] // Windows consumes the staged directory on successful handoff.
    let mut guard=core.update_prepared.lock().unwrap_or_else(|e|e.into_inner());
    let p=guard.as_ref().filter(|p|p.script==Path::new(script)).ok_or("Сначала скачайте обновление.")?;
    let script_bytes=std::fs::read(&p.script).map_err(|_|"Подготовленный сценарий недоступен.")?;
    if super::crypto::sha256(&script_bytes)!=p.script_hash{
        return Err("Подготовленный сценарий изменился. Скачайте обновление заново.".into());
    }
    verify_file(&p.payload,p.size,&p.digest,p.install.is_some())?;
    if let Some(install)=&p.install{if destination()!=Destination::Installed(install.clone()){return Err("Место установки изменилось. Обновление отменено.".into());}}
    #[cfg(not(feature="journal-only"))]
    if core.running.load(std::sync::atomic::Ordering::SeqCst)||super::grader::TRIAL.load(std::sync::atomic::Ordering::SeqCst)||super::chat::busy(core)||super::validation::busy(core){
        return Err("Завершите проверку, валидацию и диалог с ИИ перед обновлением.".into());
    }
    use std::sync::atomic::Ordering;
    core.update_exiting.store(true,Ordering::SeqCst);
    let result:Result<(),String>=(||{
    core.ensure_loaded()?;core.try_save_session()?;
    core.journal.lock().unwrap_or_else(|e|e.into_inner()).save()?;
    core.try_save_settings()?;
    #[cfg(not(windows))]
    { return Err("Обновление поддерживается только в Windows.".into()); }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let powershell=PathBuf::from(std::env::var_os("SystemRoot").ok_or("Не найдена системная папка Windows.")?)
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let writable=std::env::current_exe().ok().and_then(|e|e.parent().and_then(|d|tempfile::NamedTempFile::new_in(d).ok())).is_some();
        // Execute the exact hash-checked script bytes, not a mutable file at
        // a caller-controlled path. PowerShell expects UTF-16LE for EncodedCommand.
        let script_text=std::str::from_utf8(script_bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(&script_bytes))
            .map_err(|_|"Неверная кодировка сценария.")?;
        let encoded=super::api::b64(&script_text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
        if encoded.len()>24000 {return Err("Путь установки слишком длинный для автоматического обновления.".into());}
        let mut command=std::process::Command::new(&powershell);
        command.args(["-NoProfile","-ExecutionPolicy","Bypass","-WindowStyle","Hidden"]);
        if p.install.is_some()||writable {
            // Bridge script always runs with current rights. Only the verified
            // installer receives RunAs (if all-users), after the old PID exits.
            command.arg("-EncodedCommand").arg(&encoded).creation_flags(0x08000000).spawn().map_err(|e|format!("Не удалось запустить обновление: {e}"))?;
        }else{
            // Historical 2.x direct updates in Program Files need elevation.
            let args=format!("-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand {encoded}");
            let inner=format!("Start-Process -FilePath {} -Verb RunAs -ArgumentList {}",
                ps_quote(&powershell.to_string_lossy()),ps_quote(&args));
            if !command.args(["-Command",&inner]).creation_flags(0x08000000).status().map_err(|e|e.to_string())?.success(){
                return Err("Для обновления нужны права администратора.".into());
            }
        }
        Ok(())
    }
    })();
    #[cfg(windows)]
    if result.is_ok(){
        let p=guard.take().expect("prepared update");
        let _dir=p.dir.keep();
        #[cfg(not(feature="journal-only"))]
        super::llamacpp::stop_all();
        std::thread::spawn(||{std::thread::sleep(std::time::Duration::from_millis(300));std::process::exit(0);});
    }
    if result.is_err(){core.update_exiting.store(false,Ordering::SeqCst);}
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{api,http::{HttpClient,HttpResponse}};
    use std::{fs,sync::{Arc,Mutex}};
    fn digest(bytes:&[u8])->String{format!("sha256:{}",super::super::vault::hex(&super::super::crypto::sha256(bytes)))}
    fn file(repo:&str,tag:&str,name:&str,hash:&str)->Json{
        Json::obj().with("name",name).with("state","uploaded")
            .with("browser_download_url",asset_url(repo,tag,name)).with("size",600_000).with("digest",hash)
    }
    fn release(repo:&str,tag:&str,assets:Vec<Json>)->Json{
        Json::obj().with("tag_name",tag).with("html_url",page_url(repo,tag))
            .with("url",format!("https://api.github.com/repos/{repo}/releases/123"))
            .with("draft",false).with("prerelease",false).with("assets",Json::Arr(assets))
    }
    fn mock_release()->Json{
        let hash=digest(&installer_fixture());let tag="v3.0.0";
        let names=["Evalvium-Setup.exe","Evalvium-Journal-Setup.exe","Evalvium-Checking-Setup.exe","Evalvium.exe","Evalvium-Journal.exe","Evalvium-Checking.exe"];
        release(NEW_REPO,tag,names.into_iter().map(|n|file(NEW_REPO,tag,n,&hash)).collect())
    }
    fn installer_fixture()->Vec<u8>{let mut b=b"MZ bridge synthetic installer".to_vec();b.resize(600_000,0);b}
    fn legacy_fixture()->Vec<u8>{let mut b=super::super::edition::MARKER.as_bytes().to_vec();b.resize(600_000,0);b}
    #[test]
    fn edition_and_exact_release_identity(){
        let j=mock_release();let result=release_info(&j,"2.6.4").unwrap();
        assert!(result.get("available").bool_or(false));assert!(result.get("bridge").bool_or(false));
        assert_eq!(result.get("url").as_str(),Some(asset_url(NEW_REPO,"v3.0.0",NEW_SETUP_ASSET).as_str()));
        assert_eq!(result.get("manual_exe").as_str(),Some(NEW_EXE_ASSET));
        let asset=result.get("url").str_or("");let hash=result.get("digest").str_or("");
        validate_bridge_request(&result,&asset,"3.0.0",600_000,&hash).unwrap();
        assert!(validate_bridge_request(&result,&asset,"3.0.1",600_000,&hash).is_err());
        assert!(validate_bridge_request(&result,&asset,"3.0.0",600_001,&hash).is_err());
        assert!(validate_bridge_request(&result,&asset,"3.0.0",600_000,&digest(b"foreign")).is_err());
        assert!(validate_bridge_request(&result,&format!("{asset}?a"),"3.0.0",600_000,&hash).is_err());
        assert!(release_info(&j.clone().with("html_url",page_url("other/Evalvium","v3.0.0")),"2.6.4").is_err());
        assert!(release_info(&j.clone().with("url","https://api.github.com/repos/other/Evalvium/releases/123"),"2.6.4").is_err());
        assert!(release_info(&j.clone().with("html_url",page_url(REPO,"v3.0.0")),"2.6.4").is_err());
        assert!(release_info(&j.clone().with("draft",true),"2.6.4").is_err());
        assert!(release_info(&j.clone().with("prerelease",true),"2.6.4").is_err());
        for v in ["","v3","v3.0","v3.0.0-beta","v03.0.0","v3.0.0/x","NaN"]{
            assert!(release_info(&j.clone().with("tag_name",v),"2.6.4").is_err(),"{v}");
        }
        assert!(!release_info(&j,"3.0.0").unwrap().get("available").bool_or(false));
    }
    #[test]
    fn pending_missing_wrong_edition_digest_state_or_size(){
        let tag="v3.0.0";let hash=digest(&installer_fixture());let j=mock_release();
        let correct=file(NEW_REPO,tag,NEW_SETUP_ASSET,&hash);
        let all_else:Vec<_>=j.get("assets").as_arr().iter().filter(|a|a.get("name").as_str()!=Some(NEW_SETUP_ASSET)).cloned().collect();
        let pending=|files|{let r=release_info(&release(NEW_REPO,tag,files),"2.6.4").unwrap();assert!(r.get("pending").bool_or(false));assert!(!r.get("available").bool_or(false));};
        pending(all_else.clone());
        for replacement in [
            correct.clone().with("digest",""),
            correct.clone().with("digest","sha256:bad"),
            correct.clone().with("state","starter"),
            correct.clone().with("size",0),
            correct.clone().with("size",600000.5),
            correct.clone().with("size",MAX_SIZE+1),
            correct.clone().with("browser_download_url",asset_url("other/Evalvium",tag,NEW_SETUP_ASSET)),
            correct.clone().with("browser_download_url",asset_url(NEW_REPO,"v3.0.1",NEW_SETUP_ASSET)),
        ]{let mut files=all_else.clone();files.push(replacement);pending(files);}
        let mut files=all_else;files.extend([correct.clone(),correct]);pending(files);
    }
    #[test]
    fn old_channels_and_redirect_urls(){
        let tag="v2.9.9";
        for repo in [REPO,NEW_REPO] {
            let hash="";
            let j=release(repo,tag,vec![file(repo,tag,EXE_ASSET,hash),file(repo,tag,SETUP_ASSET,hash)]);
            let r=release_info(&j,"2.6.4").unwrap();
            assert!(r.get("available").bool_or(false));assert!(!r.get("bridge").bool_or(false));
            assert_eq!(r.get("setup_url").as_str(),Some(asset_url(repo,tag,SETUP_ASSET).as_str()));
            assert!(legacy_url(&asset_url(repo,tag,EXE_ASSET),"2.9.9"));
            assert!(!legacy_url(&asset_url(repo,tag,SETUP_ASSET),"2.9.9"));
            assert!(!legacy_url(&asset_url("other/Evalvium",tag,EXE_ASSET),"2.9.9"));
        }
        for u in ["https://github.com/x","https://objects.githubusercontent.com/x?a=b","https://release-assets.githubusercontent.com/github-production-release-asset/x"]{assert!(allowed_download_host(u));}
        for u in ["http://github.com/x","https://github.com.evil.test/x","https://github.com@evil.test/x","https://evil@github.com/x","https://github.com:443/x","https://github.com/x#f","https://github.com/\\x","/x"]{assert!(!allowed_download_host(u));}
        assert!(newer("v1.1.0","1.0.0"));assert!(newer("1.10.0","1.9.9"));assert!(!newer("v1.0.0","1.0.0"));assert!(!newer("garbage","1.0.0"));
        assert!(due(&json::parse(r#"{"updates":{"mode":"weekly","last_check":0}}"#).unwrap()));
        assert!(!due(&json::parse(r#"{"updates":{"mode":"manual"}}"#).unwrap()));
    }
    struct Fake {
        answers:Mutex<Vec<(String,u16,Json)>>,
        bytes:Vec<u8>
    }
    impl HttpClient for Fake {
        fn request(&self,method:&str,url:&str,_:&[(String,String)],_:Option<&str>,_:u64)->Result<HttpResponse,String>{
            let (expected,status,j)=self.answers.lock().unwrap().remove(0);assert_eq!(method,"GET");assert_eq!(url,expected);
            Ok(HttpResponse{status,body:j.to_string()})
        }
        fn download(&self,_:&str,dest:&Path,_:&dyn Fn(u64,u64))->Result<u64,String>{
            fs::write(dest,&self.bytes).map_err(|e|e.to_string())?;Ok(self.bytes.len() as u64)
        }
    }
    fn endpoint(repo:&str)->String{format!("https://api.github.com/repos/{repo}/releases/latest")}
    #[test]
    fn lookup_new_old_and_redirect_no_foreign_follow(){
        let tmp=tempfile::tempdir().unwrap();
        let fake=|answers|Arc::new(Fake{answers:Mutex::new(answers),bytes:vec![]});
        let old=release(REPO,"v2.6.4",vec![file(REPO,"v2.6.4",EXE_ASSET,"")]);
        for answers in [
            vec![(endpoint(NEW_REPO),200,mock_release())],
            vec![(endpoint(NEW_REPO),404,Json::Null),(endpoint(REPO),301,Json::Null),(endpoint(NEW_REPO),200,mock_release())]
        ]{
            let http=fake(answers);let c=Core::new(tmp.path().join("p"),http.clone(),Arc::new(|_,_|{}));
            assert!(latest(&c,"2.6.4").unwrap().get("bridge").bool_or(false));assert!(http.answers.lock().unwrap().is_empty());
        }
        let http=fake(vec![(endpoint(NEW_REPO),404,Json::Null),(endpoint(REPO),200,old)]);
        let c=Core::new(tmp.path().join("q"),http.clone(),Arc::new(|_,_|{}));
        assert_eq!(latest(&c,"2.6.3").unwrap().get("version").as_str(),Some("2.6.4"));
        assert!(http.answers.lock().unwrap().is_empty());
        let http=fake(vec![(endpoint(NEW_REPO),302,Json::Null)]);
        let c=Core::new(tmp.path().join("r"),http.clone(),Arc::new(|_,_|{}));
        assert!(latest(&c,"2.6.4").is_err());assert!(http.answers.lock().unwrap().is_empty());
    }
    #[test]
    fn installed_scope_uses_real_path_and_portable_is_manual(){
        let tmp=tempfile::tempdir().unwrap();let dir=tmp.path().join("custom 'Папка'");fs::create_dir(&dir).unwrap();
        let exe=dir.join(LEGACY_INSTALLED_EXE);fs::write(&exe,b"old").unwrap();
        let other=tmp.path();let current=Some((dir.as_path(),EDITION));let machine=current;
        let installed=|all_users|Destination::Installed(Install{dir:dir.clone(),all_users});
        assert_eq!(classify(&exe,current,None),installed(false));
        assert_eq!(classify(&exe,None,machine),Destination::Unknown);
        assert_eq!(classify(&exe,current,machine),Destination::Unknown);
        assert_eq!(classify(&exe,Some((other,EDITION)),None),Destination::Unknown);
        assert_eq!(classify(&exe,Some((&dir,"wrong")),None),Destination::Unknown);
        fs::write(dir.join("allusers.flag"),b"").unwrap();
        assert_eq!(classify(&exe,None,machine),installed(true));assert_eq!(classify(&exe,current,None),Destination::Unknown);
        fs::write(dir.join("portable.txt"),b"").unwrap();assert_eq!(classify(&exe,None,machine),Destination::Portable);
        fs::remove_file(dir.join("portable.txt")).unwrap();
        fs::create_dir(dir.join("Данные")).unwrap();fs::write(dir.join("Данные/settings.json"),b"old").unwrap();
        assert_eq!(classify(&exe,None,machine),Destination::Portable);
        assert_eq!(fs::read(&exe).unwrap(),b"old");assert_eq!(fs::read(dir.join("Данные/settings.json")).unwrap(),b"old");
    }
    #[test]
    fn actual_download_verification_and_safe_script_handoff(){
        let temp=tempfile::tempdir().unwrap();let dir=temp.path().join("profile");let install=Install{dir:temp.path().join("Custom 'Путь'"),all_users:true};
        fs::create_dir(&install.dir).unwrap();let exe=install.dir.join(LEGACY_INSTALLED_EXE);fs::write(&exe,b"old").unwrap();
        let custom_marker=install.dir.join("data_location.txt");fs::write(&custom_marker,b"do not change").unwrap();
        let data=installer_fixture();let sha=digest(&data);
        let c=Core::new(dir.clone(),Arc::new(Fake{answers:Mutex::new(vec![]),bytes:data}),Arc::new(|_,_|{}));
        let u=asset_url(NEW_REPO,"v3.0.0",NEW_SETUP_ASSET);
        assert!(stage_download(&c,&u,"3.0.0",600_001,&sha,Some(install.clone()),&exe).is_err());
        assert!(stage_download(&c,&u,"3.0.0",600_000,"sha256:bad",Some(install.clone()),&exe).is_err());
        assert!(stage_download(&c,&u,"3.0.0",600_000,"",Some(install.clone()),&exe).is_err());
        assert!(c.update_prepared.lock().unwrap().is_none());
        let script=stage_download(&c,&u,"3.0.0",600_000,&sha,Some(install.clone()),&exe).unwrap();
        let code=fs::read_to_string(&script).unwrap();
        assert!(code.contains("/EVALVIUMBRIDGE /ALLUSERS /D="));assert!(code.contains("Custom ''Путь''"));
        assert!(code.contains("-Verb RunAs -Wait -PassThru"));assert!(code.contains("Get-FileHash"));assert!(code.contains("[IO.FileShare]::Read"));
        assert!(code.contains("if (Get-Process -Id $oldPid"));assert!(code.contains("$p.ExitCode -ne 0"));
        assert!(!code.contains("Copy-Item"));assert!(!code.contains("taskkill"));assert!(!code.contains("/DATA="));
        assert_eq!(fs::read(&exe).unwrap(),b"old");assert_eq!(fs::read(&custom_marker).unwrap(),b"do not change");
        assert!(apply_and_exit(&c,"foreign.ps1").is_err());
        fs::write(&script,"changed").unwrap();assert!(apply_and_exit(&c,&script).unwrap_err().contains("сценарий изменился"));
        let script=stage_download(&c,&u,"3.0.0",600_000,&sha,Some(install.clone()),&exe).unwrap();
        let payload=c.update_prepared.lock().unwrap().as_ref().unwrap().payload.clone();
        let mut changed=installer_fixture();changed[23]=7;fs::write(payload,changed).unwrap();
        assert!(apply_and_exit(&c,&script).unwrap_err().contains("Контрольная сумма"));
        assert_eq!(fs::read(&exe).unwrap(),b"old");
        let user=bridge_script(&exe,Path::new("installer.exe"),600_000,&sha,77,&Install{all_users:false,..install});
        assert!(!user.contains("/ALLUSERS"));assert!(!user.contains("-Verb RunAs"));
    }
    #[test]
    fn legacy_api_prepares_only_edition_and_good_size(){
        let temp=tempfile::tempdir().unwrap();
        let c=Core::new(temp.path().join("profile"),Arc::new(Fake{answers:Mutex::new(vec![]),bytes:legacy_fixture()}),Arc::new(|_,_|{}));
        let probe=|s:u64,h:&str|api::dispatch(&c,"update_download",&Json::obj()
            .with("url",asset_url(REPO,"v2.9.9",EXE_ASSET)).with("version","2.9.9").with("size",s).with("digest",h).to_string());
        assert!(probe(610_000,"").is_err());assert!(probe(600_000,"sha256:bad").is_err());
        let answer=json::parse(&probe(600_000,&digest(&legacy_fixture())).unwrap()).unwrap();
        let script=PathBuf::from(answer.get("script").str_or(""));
        assert!(script.exists());let body=fs::read_to_string(&script).unwrap();
        assert!(body.contains("[IO.File]::Replace($stage,$exe,$backup,$true)"));assert!(!body.contains("/EVALVIUMBRIDGE"));
        assert!(probe(600_000,&digest(b"bad")).is_err());assert!(!script.exists());
    }
}
