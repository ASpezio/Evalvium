//! Запуск WinPython в AppContainer без сетевых возможностей. Ограничения Job Object
//! назначаются до первой инструкции дочернего процесса. При сбое обычного запуска нет.
use std::{
    ffi::{c_void, OsStr},
    mem::{size_of, zeroed},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::Command,
    ptr::{null, null_mut},
};

type Ptr = *mut c_void;
#[repr(C)]
struct SecurityCapabilities {
    sid: Ptr,
    caps: Ptr,
    count: u32,
    reserved: u32,
}
#[repr(C)]
struct StartupEx {
    cb: u32,
    reserved: Ptr,
    desktop: Ptr,
    title: Ptr,
    geometry: [u32; 7],
    flags: u32,
    show: u16,
    reserved2: u16,
    bytes: Ptr,
    input: Ptr,
    output: Ptr,
    error: Ptr,
    attrs: Ptr,
}
#[repr(C)]
struct ProcessInfo {
    process: Ptr,
    thread: Ptr,
    pid: u32,
    tid: u32,
}
#[repr(C)]
struct BasicLimits {
    process_time: i64,
    job_time: i64,
    flags: u32,
    min_set: usize,
    max_set: usize,
    active: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
}
#[repr(C)]
struct Limits {
    basic: BasicLimits,
    io: [u64; 6],
    process_memory: usize,
    job_memory: usize,
    peak_process: usize,
    peak_job: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn InitializeProcThreadAttributeList(list: Ptr, n: u32, flags: u32, bytes: *mut usize) -> i32;
    fn UpdateProcThreadAttribute(
        list: Ptr,
        flags: u32,
        attr: usize,
        value: Ptr,
        size: usize,
        prev: Ptr,
        len: Ptr,
    ) -> i32;
    fn DeleteProcThreadAttributeList(list: Ptr);
    fn SetHandleInformation(handle: Ptr, mask: u32, flags: u32) -> i32;
    fn CreateProcessW(
        exe: *const u16,
        cmd: *mut u16,
        pa: Ptr,
        ta: Ptr,
        inherit: i32,
        flags: u32,
        env: Ptr,
        dir: *const u16,
        si: *mut StartupEx,
        pi: *mut ProcessInfo,
    ) -> i32;
    fn CreateJobObjectW(attr: Ptr, name: *const u16) -> Ptr;
    fn SetInformationJobObject(job: Ptr, class: i32, info: Ptr, len: u32) -> i32;
    fn AssignProcessToJobObject(job: Ptr, process: Ptr) -> i32;
    fn ResumeThread(thread: Ptr) -> u32;
    fn WaitForSingleObject(handle: Ptr, ms: u32) -> u32;
    fn GetExitCodeProcess(handle: Ptr, code: *mut u32) -> i32;
    fn TerminateProcess(handle: Ptr, code: u32) -> i32;
    fn CloseHandle(handle: Ptr) -> i32;
    fn LocalFree(handle: Ptr) -> Ptr;
}
#[link(name = "userenv")]
extern "system" {
    fn CreateAppContainerProfile(
        name: *const u16,
        display: *const u16,
        description: *const u16,
        capabilities: Ptr,
        count: u32,
        sid: *mut Ptr,
    ) -> i32;
    fn DeriveAppContainerSidFromAppContainerName(name: *const u16, sid: *mut Ptr) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn FreeSid(sid: Ptr) -> Ptr;
    fn ConvertSidToStringSidW(sid: Ptr, out: *mut *mut u16) -> i32;
}
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn fail(step: &str) -> String {
    format!(
        "Изоляция Python ({step}): {}",
        std::io::Error::last_os_error()
    )
}
struct Handle(Ptr);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
struct Sid(Ptr);
impl Drop for Sid {
    fn drop(&mut self) {
        unsafe {
            FreeSid(self.0);
        }
    }
}
struct Attributes(Ptr);
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.0);
        }
    }
}

fn sid(worker: bool) -> Result<Sid, String> {
    sid_named(
        if worker {
            "ASpezio.Proverka.Solution.v1"
        } else {
            "ASpezio.Proverka.Subject.v1"
        },
        "Evalvium — Python",
    )
}

const PARSER: &str = "ASpezio.Evalvium.Document.v1";
fn sid_named(identifier: &str, title: &str) -> Result<Sid, String> {
    let mut p = null_mut();
    let name = wide(identifier);
    let display = wide(title);
    let code = unsafe {
        let hr = CreateAppContainerProfile(
            name.as_ptr(),
            display.as_ptr(),
            display.as_ptr(),
            null_mut(),
            0,
            &mut p,
        );
        if hr as u32 == 0x800700B7 {
            // HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)
            DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut p)
        } else {
            hr
        }
    };
    if code != 0 || p.is_null() {
        return Err(format!("Не удалось получить SID AppContainer ({code})"));
    }
    Ok(Sid(p))
}

/// Создаём разрешение на пустую папку до создания файлов. Исполняемая среда
/// доступна на чтение, запись нужна только внутри временной папки проверки.
pub fn grant(dir: &Path, write: bool) -> Result<(), String> {
    acl(dir, false, "/grant:r", if write { "M" } else { "RX" })?;
    if write {
        acl(dir, true, "/deny", "F")
    } else {
        grant_worker(dir)
    }
}

pub fn grant_worker(dir: &Path) -> Result<(), String> {
    acl(dir, true, "/grant:r", "RX")
}

fn acl(dir: &Path, worker: bool, action: &str, rights: &str) -> Result<(), String> {
    acl_sid(dir, sid(worker)?, action, rights)
}
fn acl_sid(dir: &Path, sid: Sid, action: &str, rights: &str) -> Result<(), String> {
    let mut s = null_mut();
    let id = unsafe {
        if ConvertSidToStringSidW(sid.0, &mut s) == 0 {
            return Err(fail("SID"));
        }
        let mut len = 0;
        while *s.add(len) != 0 {
            len += 1
        }
        let id = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
        LocalFree(s.cast());
        id
    };
    let root = std::env::var_os("SystemRoot").ok_or("Не найдена папка Windows")?;
    let icacls = |action: &str, rights: &str| -> Result<(), String> {
        let out = Command::new(Path::new(&root).join("System32/icacls.exe"))
            .arg(dir)
            .arg(action)
            .arg(rights)
            .creation_flags(0x08000000)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(
                "Не удалось ограничить доступ к папке Python. Нужен диск с поддержкой ACL.".into(),
            );
        }
        Ok(())
    };
    icacls(action, &format!("*{id}:(OI)(CI){rights}"))?;
    if rights == "M" {
        // Метка низкого уровня только на временной папке, до создания её содержимого.
        icacls("/setintegritylevel", "(OI)(CI)L")?;
    }
    Ok(())
}

// Для каждого процесса свой Job Object с лимитом в один процесс. Закрытие
// последнего дескриптора завершает и зависший процесс при любом раннем выходе.
struct Child {
    process: Handle,
    _job: Handle,
}

type Streams = (std::io::PipeReader, std::io::PipeWriter);

pub fn run(exe: &Path, dir: &Path, solution: Option<&Path>) -> Result<(), String> {
    run_isolated(exe, dir, solution).map_err(|e| format!("{e} (файл: {})", exe.display()))
}

fn run_isolated(exe: &Path, dir: &Path, solution: Option<&Path>) -> Result<(), String> {
    let start = std::time::Instant::now();
    let (worker, streams, ms) = if let Some(student) = solution {
        let (requests, send) = std::io::pipe().map_err(|e| e.to_string())?;
        let (replies, respond) = std::io::pipe().map_err(|e| e.to_string())?;
        let worker = spawn(exe, student, true, Some((requests, respond)))?;
        (Some(worker), Some((replies, send)), 3000u32)
    } else {
        (None, None, 15000u32)
    };
    let teacher = spawn(exe, dir, false, streams)?;
    let remaining = ms.saturating_sub(start.elapsed().as_millis() as u32);
    let status = unsafe { WaitForSingleObject(teacher.process.0, remaining) };
    if status != 0 {
        return Err(if status == 258 {
            format!("Превышено время проверки ({} с)", ms / 1000)
        } else {
            fail("ожидание")
        });
    }
    drop(worker);
    let mut code = 0;
    if unsafe { GetExitCodeProcess(teacher.process.0, &mut code) } == 0 || code != 0 {
        // Только для запуска без студенческого кода. Не выводим содержимое тестов.
        let mut message = format!("Среда завершилась без результата ({code})");
        if solution.is_none() {
            if let Ok(log) = std::fs::read_to_string(dir.join("startup.log")) {
                if let Some(line) = log.lines().rev().find(|line| !line.trim().is_empty()) {
                    message.push_str(&format!(": {}", line.chars().take(500).collect::<String>()));
                }
            }
        }
        return Err(message);
    }
    Ok(())
}

fn spawn(exe: &Path, dir: &Path, worker: bool, streams: Option<Streams>) -> Result<Child, String> {
    spawn_mode(exe, dir, worker, streams, false, false)
}
fn spawn_mode(
    exe: &Path,
    dir: &Path,
    worker: bool,
    streams: Option<Streams>,
    parser: bool,
    native_pdf: bool,
) -> Result<Child, String> {
    use std::os::windows::io::AsRawHandle;
    if !exe.is_absolute() || !exe.is_file() {
        return Err("Не найден исполняемый файл Python".into());
    }
    let sid = if parser {
        sid_named(PARSER, "Evalvium Document Reader")?
    } else {
        sid(worker)?
    };
    let root = std::env::var_os("SystemRoot").ok_or("Не найдена папка Windows")?;
    // При создании AppContainer Windows вычисляет каталоги профиля из блока
    // окружения дочернего процесса. Без них CreateProcessW возвращает ERROR_ENVVAR_NOT_FOUND.
    // Ключи, прокси и пользовательский PATH в блок не копируем.
    let mut env = Vec::new();
    let mut add = |name: &str, value: &OsStr| {
        env.extend(format!("{name}=").encode_utf16());
        env.extend(wide(value));
    };
    for name in ["APPDATA", "LOCALAPPDATA"] {
        add(
            name,
            &std::env::var_os(name).ok_or_else(|| format!("Не задан путь {name}"))?,
        );
    }
    if !parser {
        add("PYTEST_DISABLE_PLUGIN_AUTOLOAD", OsStr::new("1"));
    }
    add("SystemRoot", &root);
    add("TEMP", dir.as_os_str());
    add("TMP", dir.as_os_str());
    add(
        "USERPROFILE",
        &std::env::var_os("USERPROFILE").ok_or("Не задан путь USERPROFILE")?,
    );
    add("windir", &root);
    env.push(0);
    let mut command = std::ffi::OsString::from("\"");
    command.push(exe);
    if parser {
        command.push("\" ");
        command.push(if native_pdf {
            super::parser_worker::PDF_ARG
        } else {
            super::parser_worker::ARG
        });
    } else {
        command.push("\" -I -B -X utf8 runner.py");
        if worker {
            command.push(" --worker");
        }
    }
    let mut cmd = wide(command);
    let application = wide(exe);
    let working_dir = wide(dir);
    // Указатели принадлежат локальным переменным и живут до возврата CreateProcessW.
    unsafe {
        let n = if parser { 3 } else { 2 };
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), n, 0, &mut size);
        if size == 0 {
            return Err(fail("размер списка атрибутов"));
        }
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        let ptr = storage.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(ptr, n, 0, &mut size) == 0 {
            return Err(fail("атрибуты"));
        }
        let attrs = Attributes(ptr);
        let mut opt_out = 1u32; // Less Privileged AppContainer, no generic all-packages grants
        if parser
            && UpdateProcThreadAttribute(
                attrs.0,
                0,
                0x2000f,
                (&mut opt_out as *mut u32).cast(),
                size_of::<u32>(),
                null_mut(),
                null_mut(),
            ) == 0
        {
            return Err(fail("LPAC"));
        }
        let mut caps = SecurityCapabilities {
            sid: sid.0,
            caps: null_mut(),
            count: 0,
            reserved: 0,
        };
        if UpdateProcThreadAttribute(
            attrs.0,
            0,
            0x20009,
            (&mut caps as *mut SecurityCapabilities).cast(),
            size_of::<SecurityCapabilities>(),
            null_mut(),
            null_mut(),
        ) == 0
        {
            return Err(fail("AppContainer"));
        }
        let job = CreateJobObjectW(null_mut(), null());
        if job.is_null() {
            return Err(fail("Job Object"));
        }
        let job = Handle(job);
        let mut limits: Limits = zeroed();
        limits.basic.flags = 0x2000 | 0x8 | 0x100; // завершение при закрытии, один процесс, лимит памяти
        limits.basic.active = 1;
        limits.process_memory = if parser {
            super::parser_worker::HEAP_MB
        } else {
            384
        } << 20;
        if parser {
            limits.basic.flags |= 0x2; // JOB_OBJECT_LIMIT_PROCESS_TIME
            limits.basic.process_time = 20 * 10_000_000;
        }
        if SetInformationJobObject(
            job.0,
            9,
            (&mut limits as *mut Limits).cast(),
            size_of::<Limits>() as u32,
        ) == 0
        {
            return Err(fail("лимиты"));
        }
        let mut si: StartupEx = zeroed();
        si.cb = size_of::<StartupEx>() as u32;
        si.attrs = attrs.0;
        // Обмен JSON идёт только по stdin/stdout. Сообщения загрузчика Python
        // в stderr не должны превращаться в ответы воркера или запросы тестов.
        // Остальные дескрипторы, в частности файл результата, не наследуются.
        let (input, output);
        let null = || std::fs::OpenOptions::new().write(true).open("NUL");
        let errors = if !parser && (streams.is_none() || cfg!(test)) {
            std::fs::File::create(dir.join("startup.log"))
        } else {
            null()
        }
        .map_err(|e| e.to_string())?;
        let (read, write) = if let Some((reader, writer)) = &streams {
            (reader.as_raw_handle(), writer.as_raw_handle())
        } else {
            input = std::fs::File::open("NUL").map_err(|e| e.to_string())?;
            output = null().map_err(|e| e.to_string())?;
            (input.as_raw_handle(), output.as_raw_handle())
        };
        let mut handles = [read, write, errors.as_raw_handle()];
        for handle in handles {
            if SetHandleInformation(handle, 1, 1) == 0 {
                return Err(fail("наследование канала"));
            }
        }
        if UpdateProcThreadAttribute(
            attrs.0,
            0,
            0x20002,
            handles.as_mut_ptr().cast(),
            std::mem::size_of_val(&handles),
            null_mut(),
            null_mut(),
        ) == 0
        {
            return Err(fail("список каналов"));
        }
        si.flags = 0x100; // STARTF_USESTDHANDLES
        si.input = handles[0];
        si.output = handles[1];
        si.error = handles[2];
        let mut pi: ProcessInfo = zeroed();
        let flags = 0x08000000 | 0x80000 | 0x400 | 4;
        if CreateProcessW(
            application.as_ptr(),
            cmd.as_mut_ptr(),
            null_mut(),
            null_mut(),
            1,
            flags,
            env.as_mut_ptr().cast(),
            working_dir.as_ptr(),
            &mut si,
            &mut pi,
        ) == 0
        {
            return Err(fail("создание процесса"));
        }
        let proc = Handle(pi.process);
        let thread = Handle(pi.thread);
        if AssignProcessToJobObject(job.0, proc.0) == 0 || ResumeThread(thread.0) == u32::MAX {
            let error = fail("запуск");
            TerminateProcess(proc.0, 1);
            return Err(error);
        }
        Ok(Child {
            process: proc,
            _job: job,
        })
    }
}

// Dedicated capability-free profile; no Python or teacher-runtime access is shared.
// The only handles sent are two pipe ends and NUL. The private directory contains
// exactly a copy of the running executable, never documents, grades or an API key.
type Image = std::sync::Arc<tempfile::TempDir>;
struct BatchState {
    active: usize,
    image: Option<Image>,
    pdf_image: Option<Image>,
}
static IMAGES: std::sync::Mutex<BatchState> = std::sync::Mutex::new(BatchState {
    active: 0,
    image: None,
    pdf_image: None,
});
pub(super) struct Batch;
pub(super) fn document_batch() -> Batch {
    let mut state = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
    state.active += 1;
    Batch
}
impl Drop for Batch {
    fn drop(&mut self) {
        let mut state = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
        state.active -= 1;
        if state.active == 0 {
            let image = state.image.take();
            let pdf_image = state.pdf_image.take();
            drop(state);
            drop(image);
            drop(pdf_image);
        }
    }
}
fn reader_image() -> std::io::Result<Image> {
    let mut state = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(image) = &state.image {
        return Ok(image.clone());
    }
    let img = tempfile::Builder::new()
        .prefix("evalvium-reader-")
        .tempdir()?;
    acl_sid(
        img.path(),
        sid_named(PARSER, "Evalvium Document Reader").map_err(std::io::Error::other)?,
        "/grant:r",
        "RX",
    )
    .map_err(std::io::Error::other)?;
    std::fs::copy(std::env::current_exe()?, img.path().join("reader.exe"))?;
    let image = std::sync::Arc::new(img);
    if state.active > 0 {
        state.image = Some(image.clone());
    }
    Ok(image)
}
fn pdf_reader_image() -> std::io::Result<Image> {
    use std::io;
    let mut state = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = &state.pdf_image {
        return Ok(i.clone());
    }
    let b = super::parser_worker::pdf_bundle().map_err(io::Error::other)?;
    let d = tempfile::Builder::new()
        .prefix("evalvium-pdf-reader-")
        .tempdir()?;
    acl_sid(
        d.path(),
        sid_named(PARSER, "Evalvium Document Reader").map_err(io::Error::other)?,
        "/grant:r",
        "RX",
    )
    .map_err(io::Error::other)?;
    std::fs::copy(std::env::current_exe()?, d.path().join("reader.exe"))?;
    let assets = d.path().join("pdfium-runtime");
    std::fs::create_dir(&assets)?;
    std::fs::write(assets.join("pdfium.dll"), b)?;
    let image = std::sync::Arc::new(d);
    if state.active > 0 {
        state.pdf_image = Some(image.clone());
    }
    Ok(image)
}
pub(super) struct DocumentChild(
    Child,
    #[allow(
        dead_code,
        reason = "Retain private executable until the process exits"
    )]
    Image,
);
impl Drop for DocumentChild {
    fn drop(&mut self) {
        self.terminate();
    }
}
impl DocumentChild {
    fn exit_code(&self) -> std::io::Result<u32> {
        let mut code = 0;
        if unsafe { GetExitCodeProcess(self.0.process.0, &mut code) } == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(code)
        }
    }
    pub fn wait_status(&mut self, timeout: std::time::Duration) -> std::io::Result<Option<bool>> {
        // Округление вверх менее миллисекунды; INFINITE передавать нельзя.
        let ms = timeout
            .as_nanos()
            .div_ceil(1_000_000)
            .min((u32::MAX - 1) as u128) as u32;
        match unsafe { WaitForSingleObject(self.0.process.0, ms) } {
            258 => Ok(None),
            0 => self.exit_code().map(|code| Some(code == 0)),
            _ => Err(std::io::Error::last_os_error()),
        }
    }
    // Only fixed stage identifiers and the OS exit status; no file, path, or
    // student input. This also distinguishes loader failure from our guards.
    pub fn failure_reason(&self) -> String {
        match self.exit_code() {
            Ok(code) => {
                let stage = match code {
                    46 => "протокол или чтение",
                    50 => "Job Object",
                    51 => "токен процесса",
                    52 => "профиль изоляции",
                    53 => "SID AppContainer",
                    54 => "возможности AppContainer",
                    55 => "положительная проверка доступа LPAC",
                    56 => "отрицательная проверка доступа LPAC",
                    _ => "запуск или завершение процесса",
                };
                format!("({stage}, 0x{code:08X})")
            }
            Err(_) => "(код процесса недоступен)".into(),
        }
    }
    pub fn terminate(&mut self) {
        unsafe {
            TerminateProcess(self.0.process.0, 1);
            WaitForSingleObject(self.0.process.0, 5000);
        }
    }
}
pub(super) fn spawn_document(
    native_pdf: bool,
) -> std::io::Result<(DocumentChild, std::io::PipeWriter, std::io::PipeReader)> {
    // Bulk import shares one immutable image, not one executable copy per file.
    // Last request/child drops it; no application-wide static TempDir leaks.
    use std::io;
    let image = if native_pdf {
        pdf_reader_image()?
    } else {
        reader_image()?
    };
    let dir = image.path();
    let (reader, send) = io::pipe()?;
    let (receive, writer) = io::pipe()?;
    let child = spawn_mode(
        &dir.join("reader.exe"),
        dir,
        false,
        Some((reader, writer)),
        true,
        native_pdf,
    )
    .map_err(io::Error::other)?;
    Ok((DocumentChild(child, image), send, receive))
}

// Two in-memory access checks, no filesystem/network probes or user data.
// Win32 GetTokenInformation(TokenIsLessPrivilegedAppContainer) is not reliable:
// Windows 11 build 26200 returned ERROR_INVALID_PARAMETER (87) on both regular
// AC and real LPAC tokens, inside their processes and from the parent.
// The documented defining property of LPAC is opting out of ALL_APPLICATION_PACKAGES.
// https://learn.microsoft.com/windows/win32/secauthz/implementing-an-appcontainer
// AccessCheck requires an impersonation token and an owner/group in the descriptor.
// https://learn.microsoft.com/windows/win32/api/securitybaseapi/nf-securitybaseapi-accesscheck
#[repr(C)]
struct AccessMapping {
    read: u32,
    write: u32,
    execute: u32,
    all: u32,
}
struct LocalMemory(Ptr);
impl Drop for LocalMemory {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn verify_lpac_access(token: Ptr, expected_sid: Ptr) -> Result<(), u32> {
    #[link(name = "advapi32")]
    extern "system" {
        fn DuplicateToken(token: Ptr, level: i32, out: *mut Ptr) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: *const u16,
            revision: u32,
            desc: *mut Ptr,
            size: *mut u32,
        ) -> i32;
        fn AccessCheck(
            desc: Ptr,
            token: Ptr,
            desired: u32,
            mapping: *mut AccessMapping,
            privileges: Ptr,
            privilege_size: *mut u32,
            granted: *mut u32,
            allowed: *mut i32,
        ) -> i32;
    }
    unsafe {
        let mut string = null_mut();
        if ConvertSidToStringSidW(expected_sid, &mut string) == 0 || string.is_null() {
            return Err(55);
        }
        let _string = LocalMemory(string.cast());
        let mut n = 0;
        while *string.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(string, n));
        let mut imp = null_mut();
        // SecurityImpersonation. Never impersonate the token or execute on its behalf.
        if DuplicateToken(token, 2, &mut imp) == 0 || imp.is_null() {
            return Err(55);
        }
        let imp = Handle(imp);
        let probe = |descriptor: &str| -> Result<bool, ()> {
            let mut sd = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(descriptor).as_ptr(),
                1,
                &mut sd,
                null_mut(),
            ) == 0
                || sd.is_null()
            {
                return Err(());
            }
            let sd = LocalMemory(sd);
            // This descriptor exists only in memory. Desired access is the
            // object-specific bit 1, never a generic right or privilege.
            let mut mapping = AccessMapping {
                read: 1,
                write: 2,
                execute: 4,
                all: 7,
            };
            let mut privileges = [0usize; 32];
            let mut size = std::mem::size_of_val(&privileges) as u32;
            let (mut granted, mut allowed) = (0, 0);
            if AccessCheck(
                sd.0,
                imp.0,
                1,
                &mut mapping,
                privileges.as_mut_ptr().cast(),
                &mut size,
                &mut granted,
                &mut allowed,
            ) == 0
            {
                return Err(());
            }
            // A failed API call is not a denied access. The positive control
            // also rules out a broken verifier that denies every descriptor.
            match (allowed, granted) {
                (0, 0) => Ok(false),
                (nonzero, 1) if nonzero != 0 => Ok(true),
                _ => Err(()),
            }
        };
        // Everyone admits the ordinary user; this exact package SID admits
        // the restricting pass. The LPAC token MUST be able to read it.
        if probe(&format!("O:SYG:SYD:(A;;0x1;;;WD)(A;;0x1;;;{sid})")) != Ok(true) {
            return Err(55);
        }
        // The same descriptor, changing ONLY the package grant to
        // ALL_APPLICATION_PACKAGES (S-1-15-2-1), MUST deny a real LPAC.
        if probe("O:SYG:SYD:(A;;0x1;;;WD)(A;;0x1;;;S-1-15-2-1)") != Ok(false) {
            return Err(56);
        }
    }
    Ok(())
}

// Check before accepting stdin (and again after loading the pinned PDF engine).
// The parent still opts out of all application packages at process creation,
// attaches the one-process job before resume and grants only private code RX.
pub(super) fn verify_document() -> Result<(), u32> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> Ptr;
        fn IsProcessInJob(p: Ptr, j: Ptr, v: *mut i32) -> i32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(p: Ptr, access: u32, token: *mut Ptr) -> i32;
        fn GetTokenInformation(token: Ptr, kind: i32, buf: Ptr, len: u32, used: *mut u32) -> i32;
        fn EqualSid(a: Ptr, b: Ptr) -> i32;
    }
    unsafe {
        let process = GetCurrentProcess();
        let mut in_job = 0;
        if IsProcessInJob(process, null_mut(), &mut in_job) == 0 || in_job == 0 {
            return Err(50);
        }
        let mut token = null_mut();
        // TOKEN_QUERY | TOKEN_DUPLICATE (the latter is needed for AccessCheck).
        if OpenProcessToken(process, 0xA, &mut token) == 0 || token.is_null() {
            return Err(51);
        }
        let token = Handle(token);
        let mut app_container = 0u32;
        let mut size = 0;
        if GetTokenInformation(
            token.0,
            29,
            (&mut app_container as *mut u32).cast(),
            4,
            &mut size,
        ) == 0
            || size != 4
            || app_container != 1
        {
            return Err(52);
        }
        let mut expected = null_mut();
        let name = wide(PARSER);
        if DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut expected) != 0
            || expected.is_null()
        {
            return Err(53);
        }
        let expected = Sid(expected);
        let mut used = 0;
        // Variable-sized TOKEN_APPCONTAINER_INFORMATION/TOKEN_GROUPS; aligned,
        // sufficiently sized for the zero-capability token the parent creates.
        let mut info = [0usize; 64];
        if GetTokenInformation(
            token.0,
            31,
            info.as_mut_ptr().cast(),
            std::mem::size_of_val(&info) as _,
            &mut used,
        ) == 0
            || used < size_of::<Ptr>() as u32
            || info[0] == 0
            || EqualSid(info[0] as Ptr, expected.0) == 0
        {
            return Err(53);
        }
        info.fill(0);
        if GetTokenInformation(
            token.0,
            30,
            info.as_mut_ptr().cast(),
            std::mem::size_of_val(&info) as _,
            &mut used,
        ) == 0
            || used < 4
            || *(info.as_ptr().cast::<u32>()) != 0
        {
            return Err(54);
        }
        verify_lpac_access(token.0, expected.0)?;
    }
    Ok(())
}
