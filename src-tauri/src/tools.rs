//! Locating ffmpeg / ffprobe and, if they are missing, downloading static
//! builds into the app's data folder.
//!
//! Lookup order: the user's custom folder → the app-managed download folder →
//! sidecars bundled next to the executable → `PATH` → well-known install
//! locations (GUI apps on macOS do not inherit the shell's `PATH`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

use crate::config;
use crate::error::{ApiError, ApiResult};
use crate::paths;
use crate::plan::Engine;
use crate::process;

pub const DOWNLOAD_EVENT: &str = "tools://download";

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ToolSource {
    Custom,
    Downloaded,
    Bundled,
    System,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolInfo {
    pub path: String,
    pub version: String,
    pub source: ToolSource,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ToolStatus {
    pub ffmpeg: Option<ToolInfo>,
    pub ffprobe: Option<ToolInfo>,
    /// Whether this platform has a known download source.
    pub download_supported: bool,
    pub managed_dir: String,
}

impl ToolStatus {
    pub fn ready(&self) -> bool {
        self.ffmpeg.is_some() && self.ffprobe.is_some()
    }
}

/// Resolved executable paths, cached in app state.
#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    /// Whether ffmpeg can drop single packets while copying (5.0 or newer).
    pub drops_packets: bool,
    /// Pixel formats that ffmpeg can encode, for exact cuts.
    pub encoders: Encoders,
}

#[derive(Debug, Clone, Default)]
pub struct Encoders {
    pub h264: Vec<String>,
    pub hevc: Vec<String>,
}

impl Tools {
    pub fn engine(&self) -> Engine {
        Engine { program: self.ffmpeg.to_string_lossy().into_owned(), drops_packets: self.drops_packets }
    }
}

fn candidates(base: &str, custom: Option<&Path>) -> Vec<(PathBuf, ToolSource)> {
    let name = paths::exe_name(base);
    let mut out = Vec::new();
    if let Some(dir) = custom {
        out.push((dir.join(&name), ToolSource::Custom));
    }
    out.push((paths::managed_bin_dir().join(&name), ToolSource::Downloaded));
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        out.push((dir.join(&name), ToolSource::Bundled));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            out.push((dir.join(&name), ToolSource::System));
        }
    }
    #[cfg(unix)]
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/opt/local/bin", "/snap/bin"] {
        out.push((Path::new(dir).join(&name), ToolSource::System));
    }
    #[cfg(windows)]
    for dir in [r"C:\ffmpeg\bin", r"C:\Program Files\ffmpeg\bin"] {
        out.push((Path::new(dir).join(&name), ToolSource::System));
    }
    out
}

/// `ffmpeg version 7.1.1 Copyright …` → `7.1.1`.
pub fn parse_version(first_line: &str) -> Option<String> {
    let mut words = first_line.split_whitespace();
    while let Some(w) = words.next() {
        if w == "version" {
            return words.next().map(str::to_string);
        }
    }
    None
}

async fn probe_version(path: &Path) -> Option<String> {
    let mut cmd = process::command(path);
    cmd.arg("-version");
    let out = tokio::time::timeout(Duration::from_secs(8), cmd.output()).await.ok()?.ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Some(parse_version(text.lines().next().unwrap_or_default()).unwrap_or_else(|| "unknown".into()))
}

/// Joins drop overlapping audio packets with the `noise` filter's `drop` option.
pub async fn drops_packets(ffmpeg: &Path) -> bool {
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-h", "bsf=noise"]);
    match tokio::time::timeout(Duration::from_secs(8), cmd.output()).await {
        Ok(Ok(out)) => String::from_utf8_lossy(&out.stdout).split_whitespace().any(|w| w == "-drop"),
        _ => false,
    }
}

/// `    Supported pixel formats: yuv420p yuvj420p …`
fn parse_pixel_formats(help: &str) -> Vec<String> {
    let list = help.lines().find_map(|l| l.trim().strip_prefix("Supported pixel formats:"));
    list.unwrap_or_default().split_whitespace().map(str::to_string).collect()
}

pub async fn encoders(ffmpeg: &Path) -> Encoders {
    let ask = |name: &'static str| async move {
        let mut cmd = process::command(ffmpeg);
        cmd.args(["-hide_banner", "-h", name]);
        match tokio::time::timeout(Duration::from_secs(8), cmd.output()).await {
            Ok(Ok(out)) => parse_pixel_formats(&String::from_utf8_lossy(&out.stdout)),
            _ => Vec::new(),
        }
    };
    let (h264, hevc) = tokio::join!(ask("encoder=libx264"), ask("encoder=libx265"));
    Encoders { h264, hevc }
}

async fn locate(base: &str, custom: Option<&Path>) -> Option<ToolInfo> {
    let mut seen = std::collections::HashSet::new();
    for (path, source) in candidates(base, custom) {
        if !path.is_file() || !seen.insert(path.clone()) {
            continue;
        }
        if let Some(version) = probe_version(&path).await {
            return Some(ToolInfo { path: path.to_string_lossy().into_owned(), version, source });
        }
    }
    None
}

pub async fn detect() -> ToolStatus {
    let custom = config::custom_tools_dir();
    let (ffmpeg, ffprobe) = tokio::join!(locate("ffmpeg", custom.as_deref()), locate("ffprobe", custom.as_deref()));
    ToolStatus {
        ffmpeg,
        ffprobe,
        download_supported: !download_sources().is_empty(),
        managed_dir: paths::managed_bin_dir().to_string_lossy().into_owned(),
    }
}

// ---------------------------------------------------------------- download

/// One archive to fetch: mirror URLs tried in order, and the executables to
/// pull out of it.
struct Source {
    urls: &'static [&'static str],
    members: &'static [&'static str],
}

#[allow(unreachable_code)]
fn download_sources() -> Vec<Source> {
    // Static builds: martin-riedl.de (macOS / Linux, one zip per tool) and
    // BtbN/FFmpeg-Builds (Windows, both tools in one zip).
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    return vec![
        Source {
            urls: &[
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffmpeg.zip",
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/snapshot/ffmpeg.zip",
            ],
            members: &["ffmpeg"],
        },
        Source {
            urls: &[
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffprobe.zip",
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/snapshot/ffprobe.zip",
            ],
            members: &["ffprobe"],
        },
    ];
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    return vec![
        Source {
            urls: &[
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffmpeg.zip",
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/snapshot/ffmpeg.zip",
            ],
            members: &["ffmpeg"],
        },
        Source {
            urls: &[
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffprobe.zip",
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/snapshot/ffprobe.zip",
            ],
            members: &["ffprobe"],
        },
    ];
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return vec![
        Source {
            urls: &[
                "https://ffmpeg.martin-riedl.de/redirect/latest/linux/amd64/release/ffmpeg.zip",
                "https://ffmpeg.martin-riedl.de/redirect/latest/linux/amd64/snapshot/ffmpeg.zip",
            ],
            members: &["ffmpeg"],
        },
        Source {
            urls: &[
                "https://ffmpeg.martin-riedl.de/redirect/latest/linux/amd64/release/ffprobe.zip",
                "https://ffmpeg.martin-riedl.de/redirect/latest/linux/amd64/snapshot/ffprobe.zip",
            ],
            members: &["ffprobe"],
        },
    ];
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    return vec![
        Source {
            urls: &["https://ffmpeg.martin-riedl.de/redirect/latest/linux/arm64/release/ffmpeg.zip"],
            members: &["ffmpeg"],
        },
        Source {
            urls: &["https://ffmpeg.martin-riedl.de/redirect/latest/linux/arm64/release/ffprobe.zip"],
            members: &["ffprobe"],
        },
    ];
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    return vec![Source {
        urls: &["https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"],
        members: &["ffmpeg.exe", "ffprobe.exe"],
    }];
    Vec::new()
}

#[derive(Clone, Serialize)]
struct DownloadProgress {
    stage: &'static str,
    file: String,
    received: u64,
    total: Option<u64>,
}

async fn fetch(app: &AppHandle, client: &reqwest::Client, url: &str, dest: &Path, file: &str) -> ApiResult<()> {
    let resp = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| ApiError::new(format!("download failed: {e}")))?;
    let total = resp.content_length();
    let mut out = tokio::fs::File::create(dest).await?;
    let mut received = 0u64;
    let mut last = Instant::now();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ApiError::new(format!("download interrupted: {e}")))?;
        out.write_all(&chunk).await?;
        received += chunk.len() as u64;
        if last.elapsed() > Duration::from_millis(120) {
            last = Instant::now();
            let _ = app.emit(DOWNLOAD_EVENT, DownloadProgress { stage: "download", file: file.into(), received, total });
        }
    }
    out.flush().await?;
    Ok(())
}

/// Extract the wanted executables (matched by file name anywhere in the archive).
fn extract(archive: &Path, members: &[&str], into: &Path) -> ApiResult<Vec<PathBuf>> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| ApiError::new(format!("bad archive: {e}")))?;
    let mut written = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| ApiError::new(format!("bad archive: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().rsplit(['/', '\\']).next().unwrap_or_default().to_string();
        if !members.contains(&name.as_str()) {
            continue;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;
        let target = into.join(&name);
        let tmp = into.join(format!(".{name}.part"));
        std::fs::write(&tmp, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&tmp, &target)?;
        written.push(target);
    }
    let missing: Vec<_> = members.iter().filter(|m| !written.iter().any(|w| w.ends_with(m))).collect();
    if !missing.is_empty() {
        return Err(ApiError::new(format!("archive did not contain {missing:?}")));
    }
    Ok(written)
}

/// Download and install ffmpeg + ffprobe into the managed folder.
pub async fn download(app: &AppHandle) -> ApiResult<()> {
    let sources = download_sources();
    if sources.is_empty() {
        return Err(ApiError::new("no automatic download is available for this platform; install ffmpeg and choose its folder in Settings"));
    }
    let dir = paths::managed_bin_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let client = reqwest::Client::builder()
        .user_agent(concat!("cut-forge/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| ApiError::new(e.to_string()))?;

    for source in sources {
        let label = source.members.join(" + ");
        let archive = dir.join(format!(".download-{}.zip", uuid::Uuid::new_v4().simple()));
        let mut last_err = None;
        for url in source.urls {
            match fetch(app, &client, url, &archive, &label).await {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        if let Some(e) = last_err {
            let _ = tokio::fs::remove_file(&archive).await;
            return Err(e);
        }
        let _ = app.emit(DOWNLOAD_EVENT, DownloadProgress { stage: "extract", file: label.clone(), received: 0, total: None });
        let (archive_c, dir_c, members) = (archive.clone(), dir.clone(), source.members);
        let res = tokio::task::spawn_blocking(move || extract(&archive_c, members, &dir_c))
            .await
            .map_err(|e| ApiError::new(e.to_string()))?;
        let _ = tokio::fs::remove_file(&archive).await;
        res?;
    }
    let _ = app.emit(DOWNLOAD_EVENT, DownloadProgress { stage: "done", file: String::new(), received: 0, total: None });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("ffmpeg version 7.1.1 Copyright (c) 2000-2025").as_deref(), Some("7.1.1"));
        assert_eq!(parse_version("ffprobe version N-118000-g1234 Copyright").as_deref(), Some("N-118000-g1234"));
        assert_eq!(parse_version("garbage"), None);
    }

    #[test]
    fn reads_what_an_encoder_takes() {
        let help = "Encoder libx264 [H.264]:\n    Threading capabilities: other\n    Supported pixel formats: yuv420p yuv422p10le\nlibx264 AVOptions:\n";
        assert_eq!(parse_pixel_formats(help), ["yuv420p", "yuv422p10le"]);
        assert!(parse_pixel_formats("Codec 'libx264' is not recognized by FFmpeg.").is_empty());
    }

    #[test]
    fn this_platform_has_a_download_source() {
        if cfg!(any(target_os = "macos", target_os = "linux", target_os = "windows")) {
            assert!(!download_sources().is_empty());
        }
    }
}
