//! Filesystem locations used by the app.

use std::path::{Path, PathBuf};

const APP_DIR: &str = "cut-forge";

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// `config.json` in the OS config dir.
pub fn config_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(home_dir).join(APP_DIR).join("config.json")
}

/// Remembered segments per video.
pub fn sessions_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(home_dir).join(APP_DIR).join("sessions")
}

/// Waveforms of recently opened files.
pub fn waveforms_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(home_dir).join(APP_DIR).join("waveforms")
}

/// FNV-1a, for file names that stand for a path. Must not change between versions.
pub fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Where auto-downloaded ffmpeg/ffprobe builds live.
pub fn managed_bin_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(home_dir).join(APP_DIR).join("bin")
}

/// A fresh scratch folder for intermediate segments and concat lists.
pub fn new_temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!("{APP_DIR}-{}", uuid::Uuid::new_v4().simple()))
}

/// The executable name on this platform (`ffmpeg` / `ffmpeg.exe`).
pub fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

pub fn file_stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "output".into())
}

pub fn extension(p: &Path) -> String {
    p.extension().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}
