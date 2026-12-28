//! Optional native PDF reader. Loaded from the pinned application bundle only;
//! no document path, URL, system search or PDFium package download at runtime.
use super::{BAD, LARGE};
use crate::engine::{api, json::Json, zip};
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, c_ulong, c_void},
    path::{Path, PathBuf},
    ptr,
};
const MAX_PAGES: i32 = 600;
const MAX_PAGE_CHARS: i32 = 200_000;
const MAX_TEXT: usize = 2_000_000;
const MAX_SIDE: i32 = 1600;
type H = *mut c_void;
fn pin() -> Option<&'static str> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return Some("8ce04d95762c702e1ca4ad22dc32cb3fbc196db80d77dfc9b5682059cb127eaa");
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return Some("4c90e31276e9a7121ebe4c2a36b24d24cc18fea30ea1012e42e4e07ba138a2b0");
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    return Some("3d49b1f6b424a03b8bde5a467172d27f5750551ceafe6ff9e9d104cea3e8603c");
    #[allow(unreachable_code)]
    None
}
const UNAVAILABLE:&str="Изолированное чтение PDF недоступно: нужна проверенная библиотека PDFium для этой системы. Просмотр возможен отдельно; автоматическая оценка не выполнена.";
// The Windows package and the headless Linux test runner both colocate the
// runtime with their own executable. No system search, user path, or download.
fn runtime_directory() -> Result<PathBuf, String> {
    pin().ok_or(UNAVAILABLE)?;
    let exe = std::env::current_exe().map_err(|_| UNAVAILABLE)?;
    Ok(exe.parent().ok_or(UNAVAILABLE)?.join("pdfium-runtime"))
}
fn bundle() -> Result<(PathBuf, Vec<u8>), String> {
    let lib = match std::env::consts::OS {
        "windows" => "pdfium.dll",
        "linux" => "libpdfium.so",
        _ => return Err(UNAVAILABLE.into()),
    };
    let directory = runtime_directory()?;
    let dir_meta = std::fs::symlink_metadata(&directory).map_err(|_| UNAVAILABLE)?;
    if !dir_meta.file_type().is_dir() || dir_meta.file_type().is_symlink() {
        return Err(UNAVAILABLE.into());
    }
    let p = directory.join(lib);
    let md = std::fs::symlink_metadata(&p).map_err(|_| UNAVAILABLE)?;
    if !md.file_type().is_file() || md.file_type().is_symlink() || md.len() > 15 << 20 {
        return Err(UNAVAILABLE.into());
    }
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(&p)
        .map_err(|_| UNAVAILABLE)?
        .take((15 << 20) + 1)
        .read_to_end(&mut b)
        .map_err(|_| UNAVAILABLE)?;
    verify_pin(&b)?;
    Ok((p, b))
}
fn verify_pin(b: &[u8]) -> Result<(), String> {
    if b.len() > 15 << 20 || format!("{:x}", Sha256::digest(b)) != pin().ok_or(UNAVAILABLE)? {
        Err(UNAVAILABLE.into())
    } else {
        Ok(())
    }
}
#[cfg(all(windows, feature = "embedded-pdfium"))]
static EMBEDDED_DLL: &[u8] = include_bytes!(env!("EVALVIUM_PDFIUM_EMBEDDED_PATH"));
#[cfg(all(windows, feature = "embedded-pdfium"))]
static EMBEDDED_NOTICES: &str = include_str!(env!("EVALVIUM_PDFIUM_NOTICES_PATH"));
#[cfg(windows)]
pub(in crate::engine) fn parent_pdf_bytes() -> Result<Vec<u8>, String> {
    #[cfg(feature = "embedded-pdfium")]
    {
        verify_pin(EMBEDDED_DLL)?;
        return Ok(EMBEDDED_DLL.to_vec());
    }
    #[cfg(not(feature = "embedded-pdfium"))]
    bundle().map(|(_, b)| b)
}
pub(super) fn verify_parent_bundle() -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = parent_pdf_bytes()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = bundle()?;
        Ok(())
    }
}
pub(super) fn notices() -> Result<String, String> {
    #[cfg(all(windows, feature = "embedded-pdfium"))]
    {
        return Ok(EMBEDDED_NOTICES.to_owned());
    }
    #[cfg(not(all(windows, feature = "embedded-pdfium")))]
    {
        use std::io::Read;
        let p = runtime_directory()?.join("notices-combined.txt");
        let md = std::fs::symlink_metadata(&p)
            .map_err(|_| "Уведомления о лицензиях PDFium не найдены")?;
        if !md.file_type().is_file() || md.len() > 2 << 20 {
            return Err("Неполный комплект лицензий PDFium".into());
        }
        let mut b = Vec::new();
        std::fs::File::open(p)
            .map_err(|_| UNAVAILABLE)?
            .take((2 << 20) + 1)
            .read_to_end(&mut b)
            .map_err(|_| UNAVAILABLE)?;
        if b.len() > 2 << 20 {
            return Err(UNAVAILABLE.into());
        }
        String::from_utf8(b).map_err(|_| UNAVAILABLE.into())
    }
}
struct Lib(H);
impl Lib {
    fn open(path: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let p = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| UNAVAILABLE)?;
            let h = unsafe { libc::dlopen(p.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if h.is_null() {
                Err(UNAVAILABLE.into())
            } else {
                Ok(Self(h))
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            #[link(name = "kernel32")]
            extern "system" {
                fn LoadLibraryExW(p: *const u16, file: H, flags: u32) -> H;
            }
            let p: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            // No current directory/PATH search, only the library's verified
            // directory and Windows System32 for its operating-system imports.
            let h = unsafe { LoadLibraryExW(p.as_ptr(), ptr::null_mut(), 0x100 | 0x800) };
            if h.is_null() {
                Err(UNAVAILABLE.into())
            } else {
                Ok(Self(h))
            }
        }
    }
    fn symbol(&self, name: &std::ffi::CStr) -> Result<H, String> {
        #[cfg(unix)]
        let h = unsafe { libc::dlsym(self.0, name.as_ptr()) };
        #[cfg(windows)]
        let h = {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetProcAddress(m: H, p: *const c_char) -> H;
            }
            unsafe { GetProcAddress(self.0, name.as_ptr()) }
        };
        if h.is_null() {
            Err(UNAVAILABLE.into())
        } else {
            Ok(h)
        }
    }
}
impl Drop for Lib {
    fn drop(&mut self) {
        unsafe {
            #[cfg(unix)]
            {
                libc::dlclose(self.0);
            }
            #[cfg(windows)]
            {
                #[link(name = "kernel32")]
                extern "system" {
                    fn FreeLibrary(h: H) -> i32;
                }
                FreeLibrary(self.0);
            }
        }
    }
}
macro_rules! ffi {
    ($($name:ident:$($arg:ty),* => $ret:ty;)*) => {
        #[allow(non_snake_case)] pub(super) struct Pdfium{_lib:Lib,$($name:unsafe extern "system" fn($($arg),*)->$ret,)*}
        impl Pdfium{#[allow(non_snake_case,reason="Names mirror ABI symbols")] pub(super) fn load()->Result<Self,String>{
            let (path,verified)=bundle()?;
            #[cfg(target_os="linux")] let lib={let _=path;load_verified_memory(&verified)?};
            #[cfg(not(target_os="linux"))] let lib={let _=verified;Lib::open(&path)?};
            // The source is an application-controlled directory, not input or
            // user-selected paths. Exact hash is checked before library loading.
            $(let $name=unsafe{std::mem::transmute::<H,unsafe extern "system" fn($($arg),*)->$ret>(lib.symbol(std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name),"\0").as_bytes()).map_err(|_|UNAVAILABLE)?)?)};)*
            Ok(Self{_lib:lib,$($name,)*})
        }}
    }
}
ffi! {
 FPDF_InitLibrary: => (); FPDF_DestroyLibrary: => (); FPDF_SetSandBoxPolicy:c_ulong,i32=>();
 FPDF_LoadMemDocument64:*const c_void,usize,*const c_char=>H; FPDF_GetPageCount:H=>i32; FPDF_CloseDocument:H=>();
 FPDF_LoadPage:H,i32=>H;FPDF_ClosePage:H=>();FPDF_GetPageWidthF:H=>f32;FPDF_GetPageHeightF:H=>f32;
 FPDFText_LoadPage:H=>H;FPDFText_ClosePage:H=>(); FPDFText_CountChars:H=>i32; FPDFText_GetText:H,i32,i32,*mut u16=>i32;
 FPDFText_GetFontSize:H,i32=>f64;
 FPDFPage_CountObjects:H=>i32;FPDFPage_GetObject:H,i32=>H;FPDFPageObj_GetType:H=>i32;FPDFFormObj_CountObjects:H=>i32;FPDFFormObj_GetObject:H,c_ulong=>H;
 FPDFBitmap_CreateEx:i32,i32,i32,*mut c_void,i32=>H;FPDFBitmap_FillRect:H,i32,i32,i32,i32,c_ulong=>i32;FPDFBitmap_Destroy:H=>();FPDF_RenderPageBitmap:H,H,i32,i32,i32,i32,i32,i32=>();
}
struct Owned(H, unsafe extern "system" fn(H));
impl Owned {
    fn new(h: H, close: unsafe extern "system" fn(H)) -> Result<Self, String> {
        if h.is_null() {
            Err("Не удалось прочитать PDF (повреждён или защищён паролем)".into())
        } else {
            Ok(Self(h, close))
        }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
struct Init(unsafe extern "system" fn());
impl Drop for Init {
    fn drop(&mut self) {
        unsafe { (self.0)() }
    }
}
impl Pdfium {
    // Text-only means that the actual PDFium page-object tree contained only text
    // (including nested form contents). Unknown or bounded-out trees conservatively
    // request a visual sample, never assert absence of non-text graphics.
    unsafe fn has_visual(&self, page: H) -> bool {
        let n = (self.FPDFPage_CountObjects)(page);
        if !(0..=50_000).contains(&n) {
            return true;
        }
        let mut budget = 50_000usize;
        (0..n).any(|i| self.visual_object((self.FPDFPage_GetObject)(page, i), 0, &mut budget))
    }
    unsafe fn visual_object(&self, o: H, level: usize, budget: &mut usize) -> bool {
        if o.is_null() || level > 16 || *budget == 0 {
            return true;
        }
        *budget -= 1;
        match (self.FPDFPageObj_GetType)(o) {
            1 => false,
            5 => {
                let n = (self.FPDFFormObj_CountObjects)(o);
                if n < 0 || n as usize > *budget {
                    return true;
                }
                (0..n).any(|i| {
                    self.visual_object(
                        (self.FPDFFormObj_GetObject)(o, i as c_ulong),
                        level + 1,
                        budget,
                    )
                })
            }
            _ => true,
        }
    }
    // This is invoked only by the sealed document reader and never in the app.
    pub(super) fn read(&self, bytes: &[u8], page: Option<i32>) -> Result<Json, String> {
        unsafe {
            (self.FPDF_InitLibrary)();
            let _init = Init(self.FPDF_DestroyLibrary);
            (self.FPDF_SetSandBoxPolicy)(0, 0);
            let doc = Owned::new(
                (self.FPDF_LoadMemDocument64)(bytes.as_ptr().cast(), bytes.len(), ptr::null()),
                self.FPDF_CloseDocument,
            )?;
            let n = (self.FPDF_GetPageCount)(doc.0);
            if !(1..=MAX_PAGES).contains(&n) {
                return Err("PDF пуст или превышает 600 страниц".into());
            }
            if let Some(page) = page {
                if !(1..=n).contains(&page) {
                    return Err(BAD.into());
                }
                let p = Owned::new((self.FPDF_LoadPage)(doc.0, page - 1), self.FPDF_ClosePage)?;
                let w = (self.FPDF_GetPageWidthF)(p.0);
                let h = (self.FPDF_GetPageHeightF)(p.0);
                if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
                    return Err(BAD.into());
                }
                let k = (MAX_SIDE as f32 / w.max(h)).min(2.);
                let w = (w * k).ceil().max(1.) as i32;
                let h = (h * k).ceil().max(1.) as i32;
                if w > MAX_SIDE || h > MAX_SIDE {
                    return Err(LARGE.into());
                }
                let stride = w * 4;
                let mut data = vec![255u8; stride as usize * h as usize];
                let bm = Owned::new(
                    (self.FPDFBitmap_CreateEx)(w, h, 4, data.as_mut_ptr().cast(), stride),
                    self.FPDFBitmap_Destroy,
                )?;
                if (self.FPDFBitmap_FillRect)(bm.0, 0, 0, w, h, 0xffffffff) == 0 {
                    return Err(BAD.into());
                }
                (self.FPDF_RenderPageBitmap)(bm.0, p.0, 0, 0, w, h, 0, 1);
                drop(bm);
                let img = png(w as u32, h as u32, &data)?;
                return Ok(Json::obj()
                    .with("backend", "pdfium-8216-confined")
                    .with("page", page as usize)
                    .with("width", w as usize)
                    .with("height", h as usize)
                    .with("mime", "image/png")
                    .with("b64", api::b64(&img)));
            }
            let mut pages = Vec::new();
            let mut total = 0usize;
            for i in 0..n {
                let p = Owned::new((self.FPDF_LoadPage)(doc.0, i), self.FPDF_ClosePage)?;
                let t = Owned::new((self.FPDFText_LoadPage)(p.0), self.FPDFText_ClosePage)?;
                let count = (self.FPDFText_CountChars)(t.0);
                if !(0..=MAX_PAGE_CHARS).contains(&count) {
                    return Err(LARGE.into());
                }
                // UTF-16 output; reserve for surrogate pairs as well as terminating NUL.
                let mut u = vec![0u16; 2 * count as usize + 2];
                let got = if count == 0 {
                    0
                } else {
                    (self.FPDFText_GetText)(t.0, 0, count, u.as_mut_ptr())
                };
                if got < 0 || got as usize > u.len() {
                    return Err(BAD.into());
                }
                let u = &u[..got as usize];
                let text = String::from_utf16_lossy(u.strip_suffix(&[0]).unwrap_or(u));
                total += text.chars().count();
                if total > MAX_TEXT {
                    return Err(LARGE.into());
                }
                let mut sizes = std::collections::BTreeMap::<i32, usize>::new();
                // Observed font-size histogram is advisory; no CSS-size inference.
                for k in 0..count {
                    let f = (self.FPDFText_GetFontSize)(t.0, k);
                    if f.is_finite() && f > 0. && f <= 300. {
                        *sizes.entry((10. * f).round() as i32).or_default() += 1;
                    }
                }
                let stats = Json::Arr(
                    sizes
                        .into_iter()
                        .map(|(f, c)| Json::obj().with("pt", f as f64 / 10.).with("chars", c))
                        .collect(),
                );
                pages.push(
                    Json::obj()
                        .with("page", (1 + i) as usize)
                        .with("text", text)
                        .with("visual", self.has_visual(p.0))
                        .with("font_samples", stats),
                );
            }
            Ok(Json::obj()
                .with("backend", "pdfium-8216-confined")
                .with("pages", Json::Arr(pages))
                .with("page_count", n as usize))
        }
    }
}
fn png(w: u32, h: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    if bgra.len() != w as usize * h as usize * 4 || w > MAX_SIDE as u32 || h > MAX_SIDE as u32 {
        return Err(BAD.into());
    }
    let mut raw = Vec::with_capacity((w as usize * 3 + 1) * h as usize);
    for row in bgra.chunks_exact(w as usize * 4) {
        raw.push(0);
        for px in row.as_chunks::<4>().0 {
            raw.extend_from_slice(&[px[2], px[1], px[0]]);
        }
    }
    // Use existing audited ZIP raw deflate; PNG IDAT wraps it in RFC 1950.
    let (mut a, mut b) = (1u32, 0u32);
    for ch in &raw {
        a = (a + *ch as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01];
    z.extend_from_slice(&zip::deflate(&raw));
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], b: &[u8]) {
        out.extend_from_slice(&(b.len() as u32).to_be_bytes());
        let i = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(b);
        let c = zip::crc32(&out[i..]);
        out.extend_from_slice(&c.to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

#[cfg(target_os = "linux")]
fn load_verified_memory(bytes: &[u8]) -> Result<Lib, String> {
    use std::{
        io::Write,
        os::fd::{AsRawFd, FromRawFd},
    };
    // The verified bytes, not a mutable path, are the ELF loaded on Linux.
    // Seal against writes before dlopen, then drop descriptor before seccomp.
    let fd = unsafe {
        libc::memfd_create(
            c"evalvium-pdfium8216".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        )
    };
    if fd < 0 {
        return Err(UNAVAILABLE.into());
    }
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    file.write_all(bytes).map_err(|_| UNAVAILABLE)?;
    let seals = libc::F_SEAL_WRITE | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, seals) } != 0 {
        return Err(UNAVAILABLE.into());
    }
    Lib::open(Path::new(&format!("/proc/self/fd/{}", file.as_raw_fd())))
}
