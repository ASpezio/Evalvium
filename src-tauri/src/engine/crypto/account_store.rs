//! Unix account protection. The public token on disk is not a key: a copied
//! profile cannot open the payload without the original OS credential store.
use super::{open, random_array, seal};
use zeroize::Zeroizing;
const FORMAT: &[u8; 5] = b"PVOS1";
const ID_LEN: usize = 16;

#[cfg(not(test))]
fn store_id() -> Option<[u8; ID_LEN]> {
    // Separate from portable/relocated profiles. A fresh random slot never
    // overwrites another account's key, including on concurrent first starts.
    use std::{fs, io::Write, path::PathBuf};
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if !home.is_absolute() {
        return None;
    }
    #[cfg(target_os = "macos")]
    let base = home.join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    // Keep an existing account's slot in place. New profiles use the new
    // directory name, but the OS service identifier and wrapped-token format
    // stay stable so previously encrypted profiles remain decryptable.
    let current = base.join("evalvium-system-store");
    let legacy = base.join("proverka-system-store");
    let dir = if !current.join("slot").try_exists().ok()? && legacy.try_exists().ok()? {
        legacy
    } else {
        current
    };
    let path = dir.join("slot");
    match fs::read(&path) {
        Ok(b) => return b.try_into().ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return None,
    }
    fs::create_dir_all(&dir).ok()?;
    // Re-check under a short OS lock so two editions cannot create duplicate
    // entries or publish another process's slot before its key exists.
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("init.lock"))
        .ok()?;
    let _guard = super::super::file_lock::HeldFileLock::exclusive(lock).ok()?;
    if path.exists() {
        return fs::read(path).ok()?.try_into().ok();
    }
    let id = random_array::<ID_LEN>().ok()?;
    let key = Zeroizing::new(random_array::<32>().ok()?);
    os::insert(&id, &key)?;
    let checked = Zeroizing::new(os::read(&id)?);
    if *checked != *key {
        return None;
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).ok()?;
    tmp.write_all(&id).ok()?;
    tmp.as_file().sync_all().ok()?;
    tmp.persist_noclobber(path).ok()?;
    Some(id)
}

#[cfg(test)]
fn store_id() -> Option<[u8; ID_LEN]> {
    Some([0; ID_LEN])
}

#[cfg(test)]
mod os {
    use super::*;
    // Unit tests never touch the developer's desktop keychain. Unlike the old
    // non-Windows pass-through this process-only key cannot open cleartext.
    pub(super) fn read(id: &[u8; ID_LEN]) -> Option<[u8; 32]> {
        static KEY: std::sync::OnceLock<Option<[u8; 32]>> = std::sync::OnceLock::new();
        if *id != [0; ID_LEN] {
            return None;
        }
        *KEY.get_or_init(|| random_array::<32>().ok())
    }
}

#[cfg(all(not(test), not(target_os = "macos")))]
mod os {
    use super::*;
    use std::process::{Command, Stdio};
    // libsecret-tools talks to the desktop's Secret Service over session D-Bus.
    // No shell, secret arguments, stdio logging, or insecure file fallback.
    fn call(id: &[u8; ID_LEN], key: Option<&[u8; 32]>) -> Option<Zeroizing<Vec<u8>>> {
        use std::{
            io::Write,
            time::{Duration, Instant},
        };
        // Distributions such as Nix may bind the system helper at build
        // time. Never use an inherited runtime PATH to find a key custodian.
        let helper = option_env!("PROVERKA_LIBSECRET_TOOL").unwrap_or("/usr/bin/secret-tool");
        if !std::path::Path::new(helper).is_absolute() {
            return None;
        }
        let mut cmd = Command::new(helper);
        if key.is_some() {
            cmd.args(["store", "--label=Evalvium: local profile protection"])
                .stdin(Stdio::piped());
        } else {
            cmd.arg("lookup").stdin(Stdio::null());
        }
        let mut child = cmd
            .args([
                "application",
                "ru.pspu.proverka",
                "slot",
                &super::super::super::vault::hex(id),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        if let Some(key) = key {
            let text = Zeroizing::new(super::super::super::vault::hex(key));
            if !child
                .stdin
                .take()
                .is_some_and(|mut w| w.write_all(text.as_bytes()).is_ok())
            {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if start.elapsed() < Duration::from_secs(30) => {
                    std::thread::sleep(Duration::from_millis(25))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let output = child.wait_with_output().ok()?;
        let bytes = Zeroizing::new(output.stdout);
        output.status.success().then_some(bytes)
    }
    pub(super) fn read(id: &[u8; ID_LEN]) -> Option<[u8; 32]> {
        let bytes = call(id, None)?;
        let text = std::str::from_utf8(&bytes).ok()?.trim_end();
        if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let decoded = Zeroizing::new(super::super::super::vault::unhex(text));
        decoded.as_slice().try_into().ok()
    }
    pub(super) fn insert(id: &[u8; ID_LEN], key: &[u8; 32]) -> Option<()> {
        call(id, Some(key)).map(|_| ())
    }
}

#[cfg(all(not(test), target_os = "macos"))]
mod os {
    use super::*;
    use std::{ffi::c_void, ptr};
    const SERVICE: &[u8] = b"ru.pspu.proverka";
    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainAddGenericPassword(
            keychain: *const c_void,
            sl: u32,
            service: *const u8,
            al: u32,
            account: *const u8,
            len: u32,
            data: *const u8,
            item: *mut *mut c_void,
        ) -> i32;
        fn SecKeychainFindGenericPassword(
            keychain: *const c_void,
            sl: u32,
            service: *const u8,
            al: u32,
            account: *const u8,
            len: *mut u32,
            data: *mut *mut u8,
            item: *mut *mut c_void,
        ) -> i32;
        fn SecKeychainItemFreeContent(attr: *const c_void, data: *mut u8) -> i32;
    }
    pub(super) fn read(id: &[u8; ID_LEN]) -> Option<[u8; 32]> {
        let slot = super::super::super::vault::hex(id);
        let (mut len, mut data) = (0, ptr::null_mut());
        // Null keychain selects the user's default search list. Security owns
        // the returned bytes until SecKeychainItemFreeContent; no secret argv.
        unsafe {
            if SecKeychainFindGenericPassword(
                ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr(),
                slot.len() as u32,
                slot.as_ptr(),
                &mut len,
                &mut data,
                ptr::null_mut(),
            ) != 0
                || data.is_null()
            {
                return None;
            }
            let key = if len == 32 {
                std::slice::from_raw_parts(data, 32).try_into().ok()
            } else {
                None
            };
            SecKeychainItemFreeContent(ptr::null(), data);
            key
        }
    }
    pub(super) fn insert(id: &[u8; ID_LEN], key: &[u8; 32]) -> Option<()> {
        let slot = super::super::super::vault::hex(id);
        (unsafe {
            SecKeychainAddGenericPassword(
                ptr::null(),
                SERVICE.len() as u32,
                SERVICE.as_ptr(),
                slot.len() as u32,
                slot.as_ptr(),
                32,
                key.as_ptr(),
                ptr::null_mut(),
            )
        } == 0)
            .then_some(())
    }
}

pub(super) fn protect(data: &[u8]) -> Option<Vec<u8>> {
    let id = store_id()?;
    let key = Zeroizing::new(os::read(&id)?);
    let nonce = random_array::<12>().ok()?;
    let mut header = Vec::from(FORMAT.as_slice());
    header.extend(id);
    header.extend(nonce);
    let bytes = seal(true, &key, &nonce, &header, data).ok()?;
    header.extend(bytes);
    Some(header)
}
pub(super) fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    // No raw-key fallback, including for grants written by the old test server.
    let rest = data.strip_prefix(FORMAT)?;
    let id: [u8; ID_LEN] = rest.get(..ID_LEN)?.try_into().ok()?;
    let nonce: [u8; 12] = rest.get(ID_LEN..ID_LEN + 12)?.try_into().ok()?;
    let key = Zeroizing::new(os::read(&id)?);
    let (header, bytes) = data.split_at(FORMAT.len() + ID_LEN + 12);
    open(true, &key, &nonce, header, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_plaintext_or_wrong_slot_is_not_an_account_grant() {
        let value = b"fixture only";
        assert!(unprotect(value).is_none());
        let mut wrapped = protect(value).unwrap();
        assert_ne!(wrapped, value);
        assert_eq!(unprotect(&wrapped).as_deref(), Some(value.as_slice()));
        wrapped[FORMAT.len()] ^= 1;
        assert!(unprotect(&wrapped).is_none());
    }
}
