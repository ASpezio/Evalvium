//! Переносимое ядро. Tauri и сетевой транспорт оболочки не являются зависимостями.
#[cfg(all(feature = "desktop-host", not(windows)))]
compile_error!(
    "Evalvium desktop supports Windows only. Build the headless engine without desktop-host."
);
#[path = "mod.rs"]
pub mod engine;

#[cfg(feature = "desktop-host")]
static NATIVE_BUILD: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Вызывает только настоящий настольный хост до создания профиля.
#[cfg(feature = "desktop-host")]
pub fn initialize_desktop(build: &'static str) {
    let _ = NATIVE_BUILD.set(build);
}

fn native_build() -> Option<&'static str> {
    #[cfg(feature = "desktop-host")]
    return NATIVE_BUILD.get().copied();
    #[cfg(not(feature = "desktop-host"))]
    None
}

fn native_desktop_host() -> bool {
    native_build().is_some()
}

#[cfg(all(feature = "journal-crash-test", feature = "desktop-host"))]
compile_error!("Тестовые точки остановки запрещены в нативном приложении");

#[cfg(feature = "journal-crash-test")]
fn journal_storage_full_fixture(dir: &std::path::Path) -> bool {
    dir.join(".qa-full").is_file()
}
#[cfg(not(feature = "journal-crash-test"))]
fn journal_storage_full_fixture(_: &std::path::Path) -> bool {
    false
}

#[cfg(feature = "journal-crash-test")]
fn journal_storage_fault(dir: &std::path::Path, at: &str) {
    if std::fs::read_to_string(dir.join(".crash-armed"))
        .ok()
        .as_deref()
        .map(str::trim)
        == Some(at)
    {
        std::fs::write(dir.join(".crash-ready"), at).expect("fixture barrier");
        loop {
            std::thread::park();
        }
    }
}
#[cfg(not(feature = "journal-crash-test"))]
fn journal_storage_fault(_: &std::path::Path, _: &str) {}
