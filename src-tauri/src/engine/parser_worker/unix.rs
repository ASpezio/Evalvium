use std::{
    io,
    process::{Command, Stdio},
};
pub(super) struct Child(std::process::Child);
impl Child {
    pub fn status(&mut self) -> io::Result<Option<bool>> {
        if let Some(s) = self.0.try_wait()? {
            return Ok(Some(s.success()));
        }
        #[cfg(target_os = "macos")]
        {
            // Darwin's RSS/AS limits alone do not measure committed physical
            // footprint consistently across OS releases. Poll from the parent;
            // deny continued parsing if the kernel won't provide the accounting.
            let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::uninit();
            let rc = unsafe {
                libc::proc_pid_rusage(
                    self.0.id() as _,
                    libc::RUSAGE_INFO_V2,
                    usage.as_mut_ptr().cast(),
                )
            };
            if rc != 0 {
                let err = io::Error::last_os_error();
                return match self.0.try_wait()? {
                    Some(s) => Ok(Some(s.success())),
                    None => Err(err),
                };
            }
            if unsafe { usage.assume_init() }.ri_phys_footprint > (super::HEAP_MB as u64) << 20 {
                self.terminate();
                return Ok(Some(false));
            }
        }
        Ok(None)
    }
    pub fn terminate(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        self.terminate()
    }
}
pub(super) fn spawn(
    native_pdf: bool,
) -> io::Result<(Child, std::process::ChildStdin, std::process::ChildStdout)> {
    let mut c = Command::new(std::env::current_exe()?)
        .arg(if native_pdf {
            super::PDF_ARG
        } else {
            super::ARG
        })
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let i = c.stdin.take().ok_or_else(io::Error::last_os_error)?;
    let o = c.stdout.take().ok_or_else(io::Error::last_os_error)?;
    Ok((Child(c), i, o))
}
fn limit(resource: libc::c_int, n: libc::rlim_t) -> Result<(), ()> {
    let mut old = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe { libc::getrlimit(resource as _, &mut old) } != 0 {
        return Err(());
    }
    let n = n.min(old.rlim_cur).min(old.rlim_max);
    let limit = libc::rlimit {
        rlim_cur: n,
        rlim_max: n,
    };
    (unsafe { libc::setrlimit(resource as _, &limit) } == 0)
        .then_some(())
        .ok_or(())
}
pub(super) fn restrict() -> Result<(), ()> {
    limit(libc::RLIMIT_CPU as _, 20)?;
    limit(libc::RLIMIT_AS as _, (super::HEAP_MB << 20) as _)?;
    limit(libc::RLIMIT_CORE as _, 0)?;
    limit(libc::RLIMIT_FSIZE as _, 0)?;
    #[cfg(target_os = "linux")]
    {
        return linux::seal();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::seal();
    }
    #[allow(unreachable_code)]
    Err(())
}
#[cfg(target_os = "linux")]
mod linux {
    use libc::{sock_filter as Filter, sock_fprog as Prog};
    // Только текущая 64-битная ABI; неизвестная архитектура не получает доступ.
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc00000b7;
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    const ARCH: u32 = 0;
    fn ins(code: u16, jt: u8, jf: u8, k: u32) -> Filter {
        Filter { code, jt, jf, k }
    }
    pub(super) fn seal() -> Result<(), ()> {
        if ARCH == 0 {
            return Err(());
        }
        // Остаются только stdin (данные), stdout (ответ) и пустой stderr.
        if unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32) } != 0 {
            return Err(());
        }
        if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
            return Err(());
        }
        let mut f = vec![
            ins(0x20, 0, 0, 4),
            ins(0x15, 1, 0, ARCH),
            ins(6, 0, 0, 0x80000000),
            ins(0x20, 0, 0, 0),
        ];
        // После загрузки образа не нужны файловые пути, сеть, создание процессов,
        // signal другим процессам, ptrace, ioctl или доступ к устройствам.
        for n in [
            libc::SYS_read,
            libc::SYS_write,
            libc::SYS_writev,
            libc::SYS_close,
            libc::SYS_brk,
            libc::SYS_mmap,
            libc::SYS_mremap,
            libc::SYS_munmap,
            libc::SYS_mprotect,
            libc::SYS_madvise,
            libc::SYS_futex,
            libc::SYS_clock_gettime,
            libc::SYS_getrandom,
            libc::SYS_rt_sigreturn,
            libc::SYS_exit,
            libc::SYS_exit_group,
        ] {
            f.push(ins(0x15, 0, 1, n as u32));
            f.push(ins(6, 0, 0, 0x7fff0000));
        }
        f.push(ins(6, 0, 0, 0x00050000 | libc::EPERM as u32));
        let p = Prog {
            len: f.len() as u16,
            filter: f.as_mut_ptr(),
        };
        // TSYNC применяет правила ко всем потокам, в том числе запущенным
        // загрузчиком до main. Положительный TID тоже означает отказ TSYNC.
        (unsafe { libc::syscall(libc::SYS_seccomp, 1u32, 1u32, &p) } == 0)
            .then_some(())
            .ok_or(())
    }
}
#[cfg(target_os = "macos")]
mod macos {
    use libc::{c_char, c_int};
    #[link(name = "sandbox")]
    extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(p: *mut c_char);
    }
    pub(super) fn seal() -> Result<(), ()> {
        let n = unsafe { libc::getdtablesize() };
        if !(3..=1_048_576).contains(&n) {
            return Err(());
        }
        for fd in 3..n {
            unsafe {
                libc::close(fd);
            }
        }
        let mut error = std::ptr::null_mut();
        let status = unsafe {
            sandbox_init(
                c"(version 1)(deny default)(allow sysctl-read)".as_ptr(),
                0,
                &mut error,
            )
        };
        if !error.is_null() {
            unsafe { sandbox_free_error(error) }
        }
        (status == 0).then_some(()).ok_or(())
    }
}
