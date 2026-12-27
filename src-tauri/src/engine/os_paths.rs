//! GUI launches on macOS and Linux often use a shorter PATH than a terminal.
//! Never traverse a relative PATH entry (notably the current student folder).
use std::path::{Path, PathBuf};
pub(super) fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
pub(super) fn find(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    let env = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = std::env::split_paths(&env)
        .filter(|p| p.is_absolute())
        .collect();
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/bin".into())
    }
    if cfg!(unix) {
        dirs.extend([
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ])
    }
    dirs.into_iter()
        .map(|d| d.join(&file))
        .find(|p| executable(p))
}
#[cfg(unix)]
pub(super) fn imagemagick() -> Result<PathBuf, String> {
    find("magick").or_else(||find("convert"))
        .ok_or_else(||"Для обработки изображения установите ImageMagick / Install ImageMagick to process this image.".into())
}
