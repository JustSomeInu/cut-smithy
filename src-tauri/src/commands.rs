//! Tauri IPC commands. Errors reach the frontend as `{ message, code?, details? }`.

use std::future::Future;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

use crate::caption_editor::{self, Edited};
use crate::config;
use crate::detect::{self, DetectRequest};
use crate::error::{ApiError, ApiResult};
use crate::exact;
use crate::finish::{self, Ended, WhenFinished};
use crate::jobs::{self, JobResult, Progress};
use crate::media::{self, MediaInfo};
use crate::merge::{self, MergeRequest};
use crate::open;
use crate::paths;
use crate::process;
use crate::plan::{self, CutRequest, Engine, Plan};
use crate::project::{self, LoadedProject, Session};
use crate::report::Report;
use crate::subtitles;
use crate::suite;
use crate::tools::{self, ToolStatus, Tools};
use crate::transcript;
use crate::waveform::{self, WaveRequest, Waveform};

#[derive(Default)]
pub struct AppState {
    tools: RwLock<Option<Tools>>,
    status: RwLock<Option<ToolStatus>>,
    job: Mutex<Option<CancellationToken>>,
    keyframes: Mutex<Option<CancellationToken>>,
    waveform: Mutex<WaveSlot>,
    running: Arc<AtomicBool>,
    downloading: AtomicBool,
    library: exact::Library,
    exact_check: Mutex<Option<CancellationToken>>,
    pub opened: open::Opened,
    pub countdown: finish::Countdown,
    pub model: subtitles::Download,
    /// Every file this app exported since it started; only these may be sent on.
    made: Mutex<HashSet<PathBuf>>,
}

/// The waveform that is being made. Commands can arrive out of order, so a cancel
/// also counts for requests up to its number that are yet to come.
#[derive(Default)]
struct WaveSlot {
    cancelled: u64,
    current: Option<(u64, CancellationToken)>,
}

impl WaveSlot {
    fn cancel(&mut self, id: u64) {
        self.cancelled = self.cancelled.max(id);
        if let Some((_, token)) = self.current.take_if(|(current, _)| *current <= id) {
            token.cancel();
        }
    }

    /// Replaces older requests. `None` if this one is no longer wanted.
    fn begin(&mut self, id: u64) -> Option<CancellationToken> {
        self.cancel(id.checked_sub(1)?);
        if id <= self.cancelled || self.current.is_some() {
            return None;
        }
        let token = CancellationToken::new();
        self.current = Some((id, token.clone()));
        Some(token)
    }
}

impl AppState {
    pub fn new(countdown: finish::Countdown) -> Self {
        AppState { countdown, ..Default::default() }
    }

    /// Stop the running export and the scans (used on app exit).
    pub fn cancel_all(&self) {
        for slot in [&self.job, &self.keyframes, &self.exact_check] {
            if let Some(t) = slot.lock().ok().and_then(|mut g| g.take()) {
                t.cancel();
            }
        }
        if let Ok(mut w) = self.waveform.lock() {
            w.cancel(u64::MAX);
        }
        subtitles::cancel_download(&self.model);
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    async fn tools(&self) -> ApiResult<Tools> {
        if let Some(t) = self.tools.read().await.clone() {
            return Ok(t);
        }
        let status = self.refresh().await;
        match self.tools.read().await.clone() {
            Some(t) if status.ready() => Ok(t),
            _ => Err(ApiError::with_code("ffmpeg and ffprobe were not found. Open Settings to download them or choose their folder.", "no_tools")),
        }
    }

    async fn refresh(&self) -> ToolStatus {
        let status = tools::detect().await;
        let resolved = match (&status.ffmpeg, &status.ffprobe) {
            (Some(a), Some(b)) => {
                let ffmpeg = PathBuf::from(&a.path);
                let drops_packets = tools::drops_packets(&ffmpeg).await;
                let encoders = tools::encoders(&ffmpeg).await;
                Some(Tools { ffmpeg, ffprobe: PathBuf::from(&b.path), drops_packets, encoders })
            }
            _ => None,
        };
        *self.tools.write().await = resolved;
        *self.status.write().await = Some(status.clone());
        status
    }
}

/// Clears the running flag even if the job future errors or panics.
struct RunGuard(Arc<AtomicBool>);
impl Drop for RunGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

// ------------------------------------------------------------------ tools

#[tauri::command]
pub async fn tools_status(state: State<'_, AppState>, refresh: bool) -> ApiResult<ToolStatus> {
    if !refresh {
        if let Some(s) = state.status.read().await.clone() {
            return Ok(s);
        }
    }
    Ok(state.refresh().await)
}

#[tauri::command]
pub async fn download_tools(app: AppHandle, state: State<'_, AppState>) -> ApiResult<ToolStatus> {
    if state.downloading.swap(true, Ordering::SeqCst) {
        return Err(ApiError::new("a download is already running"));
    }
    let res = tools::download(&app).await;
    state.downloading.store(false, Ordering::SeqCst);
    res?;
    let status = state.refresh().await;
    if !status.ready() {
        return Err(ApiError::new("downloaded ffmpeg could not be started on this system"));
    }
    Ok(status)
}

// ------------------------------------------------------------------ media

/// Probe a file and allow the webview to stream it through the asset protocol.
#[tauri::command]
pub async fn probe_media(app: AppHandle, state: State<'_, AppState>, path: String) -> ApiResult<MediaInfo> {
    let tools = state.tools().await?;
    let info = media::probe(&tools.ffprobe, &path).await?;
    app.asset_protocol_scope()
        .allow_file(&path)
        .map_err(|e| ApiError::new(format!("could not open the file for preview: {e}")))?;
    Ok(info)
}

/// Where the player finds a probed file, if `asset:` does not work here (see stream.rs).
#[tauri::command]
pub async fn stream_url(app: AppHandle, path: String) -> ApiResult<Option<String>> {
    #[cfg(target_os = "linux")]
    if app.asset_protocol_scope().is_allowed(&path) {
        let url = app.state::<crate::stream::Streamer>().url(std::path::Path::new(&path));
        return url.map(Some).map_err(|e| ApiError::new(format!("could not open the file for preview: {e}")));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (app, path);
    Ok(None)
}

/// Keyframe times of the first video stream. A new scan cancels the previous one.
#[tauri::command]
pub async fn scan_keyframes(state: State<'_, AppState>, path: String) -> ApiResult<Vec<f64>> {
    let tools = state.tools().await?;
    let token = CancellationToken::new();
    if let Some(prev) = state.keyframes.lock().map_err(|_| ApiError::new("state poisoned"))?.replace(token.clone()) {
        prev.cancel();
    }
    Ok(state.library.get(&tools.ffprobe, &path, &token).await?.keyframes())
}

/// The waveform of an audio track. Pieces of it are sent as events while it is
/// made; it waits while a job runs. A new request cancels the previous one.
#[tauri::command]
pub async fn scan_waveform(app: AppHandle, state: State<'_, AppState>, request: WaveRequest) -> ApiResult<Waveform> {
    let token = state.waveform.lock().map_err(|_| ApiError::new("state poisoned"))?.begin(request.id);
    let token = token.ok_or_else(|| ApiError::with_code("waveform cancelled", "cancelled"))?;
    let tools = state.tools().await?;
    let send = |chunk| {
        let _ = app.emit(waveform::CHUNK_EVENT, chunk);
    };
    waveform::load(&tools.ffmpeg, &paths::waveforms_dir(), &request, token, || state.is_running(), send).await
}

/// Cancel the waveform request with this number, and older ones.
#[tauri::command]
pub fn cancel_waveform(state: State<'_, AppState>, id: u64) {
    if let Ok(mut w) = state.waveform.lock() {
        w.cancel(id);
    }
}

/// See `media::open_gop`.
#[tauri::command]
pub async fn open_gop(state: State<'_, AppState>, path: String, codec: String, time: f64) -> ApiResult<bool> {
    let tools = state.tools().await?;
    media::open_gop(&tools.ffmpeg, &path, &codec, time).await
}

#[tauri::command]
pub async fn grab_frame(state: State<'_, AppState>, path: String, time: f64, height: u32) -> ApiResult<String> {
    let tools = state.tools().await?;
    media::grab_frame(&tools.ffmpeg, &path, time, height).await
}

/// Save one frame as a full-resolution PNG and return its path. `seek` is where
/// ffmpeg starts looking; `time` is the position shown to the user, used in the name.
#[tauri::command]
pub async fn save_frame(state: State<'_, AppState>, path: String, stream: u32, seek: f64, time: f64, output_dir: Option<String>, rotate: Option<u32>) -> ApiResult<String> {
    let tools = state.tools().await?;
    media::save_frame(&tools.ffmpeg, &path, stream, seek, time, output_dir.as_deref(), rotate.unwrap_or(0)).await
}

// ------------------------------------------------------------------- plans

fn engine(tools: &ApiResult<Tools>) -> Engine {
    // Previews show plain `ffmpeg` unless a non-PATH binary will run.
    match tools {
        Ok(t) => t.engine(),
        Err(_) => Engine { program: "ffmpeg".into(), drops_packets: true },
    }
}

/// Put the commands of exact cuts into a preview, for files that were scanned.
async fn show_exact(state: &AppState, tools: Option<&Tools>, mut plan: Plan) -> Plan {
    let Some(tools) = tools else { return plan };
    for (step, command) in plan.steps.iter().zip(&mut plan.commands) {
        let Some(spec) = step.exact.as_ref().filter(|s| state.library.knows(&s.input)) else { continue };
        let ext = paths::extension(std::path::Path::new(&step.output));
        if let Ok(a) = exact::analyse(tools, &state.library, spec, &ext, &CancellationToken::new()).await {
            let program = tools.ffmpeg.to_string_lossy();
            let lines: Vec<String> = exact::commands(spec, &a, &step.output).iter().map(|args| process::display_command(&program, args)).collect();
            *command = lines.join("\n");
        }
    }
    plan
}

/// Which segments can be cut exactly. A new question cancels the previous one.
#[tauri::command]
pub async fn exact_check(state: State<'_, AppState>, request: exact::CheckRequest) -> ApiResult<Vec<exact::Verdict>> {
    let tools = state.tools().await?;
    let token = CancellationToken::new();
    if let Some(prev) = state.exact_check.lock().map_err(|_| ApiError::new("state poisoned"))?.replace(token.clone()) {
        prev.cancel();
    }
    exact::verdicts(&tools, &state.library, &request, &token).await
}

#[tauri::command]
pub async fn plan_cut(state: State<'_, AppState>, request: CutRequest) -> ApiResult<Plan> {
    let tools = state.tools().await;
    Ok(show_exact(&state, tools.as_ref().ok(), plan::plan_cut(&request, &engine(&tools))?).await)
}

#[tauri::command]
pub async fn plan_merge(state: State<'_, AppState>, request: MergeRequest) -> ApiResult<Plan> {
    let tools = state.tools().await;
    Ok(show_exact(&state, tools.as_ref().ok(), merge::plan_merge(&request, &engine(&tools))?).await)
}

// -------------------------------------------------------------------- jobs

/// Run one cancellable ffmpeg job; only one can run at a time.
async fn exclusive<T, F: Future<Output = ApiResult<T>>>(state: &AppState, job: impl FnOnce(Tools, CancellationToken) -> F) -> ApiResult<T> {
    let tools = state.tools().await?;
    if state.running.swap(true, Ordering::SeqCst) {
        return Err(ApiError::new("another job is already running"));
    }
    let _guard = RunGuard(state.running.clone());
    let token = CancellationToken::new();
    *state.job.lock().map_err(|_| ApiError::new("state poisoned"))? = Some(token.clone());
    let res = job(tools, token).await;
    if let Ok(mut g) = state.job.lock() {
        *g = None;
    }
    res
}

async fn run_job(app: AppHandle, state: State<'_, AppState>, finish: Option<WhenFinished>, captions: Option<subtitles::Request>, make: impl FnOnce(&Engine) -> ApiResult<Plan>) -> ApiResult<JobResult> {
    // Before the export, which may take long.
    let model = captions.as_ref().map(|c| c.validate()).transpose()?;
    let library = state.library.clone();
    finish::stop(&app);
    let app2 = app.clone();
    let done = exclusive(&state, |tools, token| async move {
        let plan = make(&tools.engine())?;
        let mut result = jobs::run(&tools, &library, plan, token.clone(), |p| {
            let _ = app2.emit(jobs::PROGRESS_EVENT, p);
        })
        .await?;
        if let (Some(request), Some(model)) = (captions, model) {
            let names: Vec<String> = result.outputs.iter().map(|f| Path::new(f).file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
            let show = move |i: usize, fraction: f64| {
                let progress = Progress { step: i + 1, steps: names.len(), label: names[i].clone(), fraction, speed: None, captions: true };
                let _ = app2.emit(jobs::PROGRESS_EVENT, progress);
            };
            result.captions = Some(subtitles::make(&tools, &request, &model, &result.outputs, &token, subtitles::recognise, show).await);
        }
        Ok(result)
    })
    .await;
    ended(&app, &state, finish, &done);
    done
}

/// After a job: remember its files, and do what the user wants to happen then.
fn ended(app: &AppHandle, state: &AppState, finish: Option<WhenFinished>, done: &ApiResult<JobResult>) {
    let how = match done {
        Ok(r) => {
            let first = r.outputs.first().map(PathBuf::from);
            match &r.captions {
                Some(c) if c.cancelled => Ended::Cancelled,
                Some(c) if c.notes.iter().any(|n| n.failed) => Ended::Partly(first),
                _ => Ended::Good(first),
            }
        }
        Err(e) if e.code.as_deref() == Some("cancelled") => Ended::Cancelled,
        Err(_) => Ended::Failed,
    };
    if let (Ok(r), Ok(mut made)) = (done, state.made.lock()) {
        made.extend(r.outputs.iter().map(PathBuf::from));
    }
    finish::ended(app, finish.unwrap_or_default(), &how, |folder| {
        let _ = app.opener().open_path(folder.to_string_lossy(), None::<&str>);
    });
}

/// Scene changes, black sections or silence, for splitting automatically.
#[tauri::command]
pub async fn detect_splits(app: AppHandle, state: State<'_, AppState>, request: DetectRequest) -> ApiResult<Vec<detect::Range>> {
    finish::stop(&app);
    exclusive(&state, |tools, token| async move {
        detect::run(&tools.ffmpeg, &request, token, |label, fraction, speed| {
            let _ = app.emit(jobs::PROGRESS_EVENT, Progress { step: 1, steps: 1, label: label.into(), fraction, speed, captions: false });
        })
        .await
    })
    .await
}

/// The speech of a video as words with their times, for cutting by text.
#[tauri::command]
pub async fn transcribe(app: AppHandle, state: State<'_, AppState>, request: transcript::Request) -> ApiResult<transcript::Transcript> {
    let model = request.validate()?;
    finish::stop(&app);
    exclusive(&state, |tools, token| async move {
        let show = move |label: &str, fraction: f64| {
            let _ = app.emit(jobs::PROGRESS_EVENT, Progress { step: 1, steps: 1, label: label.into(), fraction, speed: None, captions: false });
        };
        show("Reading the sound", 0.0);
        transcript::make(&tools, &request, &model, &token, transcript::recognise, move |f| show("Writing down the speech", f)).await
    })
    .await
}

#[tauri::command]
pub async fn run_cut(app: AppHandle, state: State<'_, AppState>, request: CutRequest, finish: Option<WhenFinished>, captions: Option<subtitles::Request>) -> ApiResult<JobResult> {
    run_job(app, state, finish, captions, |engine| plan::plan_cut(&request, engine)).await
}

#[tauri::command]
pub async fn run_merge(app: AppHandle, state: State<'_, AppState>, request: MergeRequest, finish: Option<WhenFinished>, captions: Option<subtitles::Request>) -> ApiResult<JobResult> {
    run_job(app, state, finish, captions, |engine| merge::plan_merge(&request, engine)).await
}

// ---------------------------------------------------------- caption editor

/// The captions that are there for a video, if any.
#[tauri::command]
pub async fn find_captions(state: State<'_, AppState>, path: String) -> ApiResult<Option<caption_editor::Found>> {
    let tools = state.tools().await?;
    let info = media::probe(&tools.ffprobe, &path).await?;
    Ok(caption_editor::find(&tools, &info).await)
}

#[tauri::command]
pub async fn read_captions(path: String) -> ApiResult<Vec<caption_editor::Line>> {
    blocking(move || caption_editor::read_file(Path::new(&path))).await?
}

/// Turn the speech of a video into captions, without saving them.
#[tauri::command]
pub async fn make_captions(app: AppHandle, state: State<'_, AppState>, path: String, request: subtitles::Request) -> ApiResult<Edited> {
    let model = request.validate()?;
    finish::stop(&app);
    exclusive(&state, |tools, token| async move {
        let show = move |label: &str, fraction: f64| {
            let _ = app.emit(jobs::PROGRESS_EVENT, Progress { step: 1, steps: 1, label: label.into(), fraction, speed: None, captions: false });
        };
        show("Reading the sound", 0.0);
        let heard = subtitles::hear(&tools, &request, &model, &path, &token, subtitles::recognise, move |f| show("Writing down the speech", f)).await?;
        heard.map(Edited::from).ok_or_else(|| ApiError::new("the file has no sound"))
    })
    .await
}

/// Save an .srt file and return its path. `target` is the one being edited.
#[tauri::command]
pub async fn save_captions(video: String, target: Option<String>, captions: Edited) -> ApiResult<String> {
    blocking(move || caption_editor::save_file(Path::new(&video), target.as_deref().map(Path::new), &captions).map(|p| p.to_string_lossy().into_owned())).await?
}

/// Make a copy of a video with the captions as a track or drawn into the picture.
#[tauri::command]
pub async fn run_captions(app: AppHandle, state: State<'_, AppState>, request: caption_editor::Request, finish: Option<WhenFinished>) -> ApiResult<JobResult> {
    if request.how == caption_editor::How::Burn {
        let tools = state.tools().await?;
        if !caption_editor::can_burn(&tools).await {
            return Err(ApiError::new("this ffmpeg cannot draw captions; choose another one in Settings or save the captions another way"));
        }
        let info = media::probe(&tools.ffprobe, &request.input).await?;
        return run_job(app, state, finish, None, |engine| caption_editor::plan_burn(&request, &info, engine)).await;
    }
    finish::stop(&app);
    let started = std::time::Instant::now();
    let app2 = app.clone();
    let done = exclusive(&state, |tools, token| async move {
        let label = "Copying the video with its captions".to_string();
        let _ = app2.emit(jobs::PROGRESS_EVENT, Progress { step: 1, steps: 1, label, fraction: 0.0, speed: None, captions: false });
        let out = caption_editor::save_track(&tools, &request, &token).await?;
        let outputs = vec![out.to_string_lossy().into_owned()];
        Ok(JobResult { outputs, ms: started.elapsed().as_millis() as u64, warnings: String::new(), inexact: Vec::new(), captions: None })
    })
    .await;
    ended(&app, &state, finish, &done);
    done
}

/// Unsaved captions of a video.
#[tauri::command]
pub async fn load_caption_draft(path: String) -> ApiResult<Option<Value>> {
    blocking(move || caption_editor::load_draft(&path)).await
}

/// Remember unsaved captions; `null` forgets them.
#[tauri::command]
pub async fn save_caption_draft(path: String, data: Option<Value>) -> ApiResult<()> {
    blocking(move || project::save_session(&caption_editor::drafts_dir(), &path, data)).await?
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>) -> bool {
    match state.job.lock().ok().and_then(|g| g.clone()) {
        Some(t) => {
            t.cancel();
            true
        }
        None => false,
    }
}

// ------------------------------------------------------------ config & os

#[tauri::command]
pub fn get_config() -> Value {
    config::load_config()
}

#[tauri::command]
pub async fn put_config(config: Value) -> ApiResult<()> {
    blocking(move || config::save_config(&config)).await?
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError::new(e.to_string()))
}

/// The remembered edits of a video, if there are any.
#[tauri::command]
pub async fn load_session(path: String) -> ApiResult<Option<Session>> {
    blocking(move || project::load_session(&paths::sessions_dir(), &path)).await
}

/// Remember the edits of a video; `null` forgets them.
#[tauri::command]
pub async fn save_session(path: String, data: Option<Value>) -> ApiResult<()> {
    blocking(move || project::save_session(&paths::sessions_dir(), &path, data)).await?
}

#[tauri::command]
pub async fn clear_sessions() -> ApiResult<usize> {
    blocking(|| {
        waveform::clear_cache(&paths::waveforms_dir());
        project::clear_sessions(&caption_editor::drafts_dir());
        project::clear_sessions(&paths::sessions_dir())
    })
    .await
}

/// Write a project file and return its final path.
#[tauri::command]
pub async fn save_project(path: String, data: Value) -> ApiResult<String> {
    blocking(move || project::save_project(&path, data)).await?
}

#[tauri::command]
pub async fn load_project(path: String) -> ApiResult<LoadedProject> {
    blocking(move || project::load_project(&path)).await?
}

#[tauri::command]
pub async fn find_near(near: String, missing: Vec<String>) -> ApiResult<Vec<Option<String>>> {
    blocking(move || project::find_near(&near, &missing)).await
}

#[tauri::command]
pub fn open_path(app: AppHandle, path: String) -> ApiResult<()> {
    app.opener().open_path(path, None::<&str>).map_err(|e| ApiError::new(e.to_string()))
}

#[tauri::command]
pub fn reveal_path(app: AppHandle, path: String) -> ApiResult<()> {
    app.opener().reveal_item_in_dir(path).map_err(|e| ApiError::new(e.to_string()))
}

// ----------------------------------------------------- around the window

/// Files opened with this app since the last call.
#[tauri::command]
pub fn take_opened(state: State<'_, AppState>) -> Vec<String> {
    open::take(&state.opened)
}

#[tauri::command]
pub fn cancel_sleep(app: AppHandle) {
    finish::stop(&app);
}

/// Whether captions work here, the speech models and the languages.
#[tauri::command]
pub async fn caption_info() -> ApiResult<subtitles::Info> {
    blocking(subtitles::info).await
}

/// Downloads a speech model the user agreed to; false when cancelled.
#[tauri::command]
pub async fn download_model(app: AppHandle, id: String) -> ApiResult<bool> {
    subtitles::download(&app, &id).await
}

#[tauri::command]
pub fn cancel_model_download(state: State<'_, AppState>) {
    subtitles::cancel_download(&state.model);
}

const APP_ID: &str = "cut-forge";
/// The app of the suite that goes on with exported videos, and the one for sound alone.
const VIDEO_APP: &str = "handbrake-gui";
const SOUND_APP: &str = "audio-editor";
const SOUND: [&str; 8] = ["mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "mka"];

pub fn suite_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(suite::DIR))
}

/// Lets the other apps offer to send files here.
pub fn register() {
    if let Some(dir) = suite_dir().filter(|_| !cfg!(debug_assertions)) {
        let _ = suite::register(&dir, APP_ID, "Cut Smithy", env!("CARGO_PKG_VERSION"), &open::MEDIA);
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Target {
    id: String,
    name: String,
}

fn targets_in(dir: &Path, files: &[PathBuf]) -> Vec<Target> {
    let sound = |f: &PathBuf| f.extension().is_some_and(|e| SOUND.iter().any(|s| e.eq_ignore_ascii_case(s)));
    let wanted = match files.iter().filter(|f| sound(f)).count() {
        0 => VIDEO_APP,
        n if n == files.len() => SOUND_APP,
        _ => return Vec::new(),
    };
    let found = suite::targets(dir, APP_ID, files).into_iter();
    found.filter(|e| e.id == wanted).map(|e| Target { id: e.id, name: e.name }).collect()
}

/// `files` as paths, if this app exported all of them.
fn made(state: &AppState, files: &[String]) -> Option<Vec<PathBuf>> {
    let made = state.made.lock().ok()?;
    let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    files.iter().all(|f| made.contains(f)).then_some(files)
}

/// The installed apps that exported files can be sent to.
#[tauri::command]
pub fn send_targets(state: State<'_, AppState>, files: Vec<String>) -> Vec<Target> {
    match (suite_dir(), made(&state, &files)) {
        (Some(dir), Some(files)) => targets_in(&dir, &files),
        _ => Vec::new(),
    }
}

#[tauri::command]
pub fn send_to(state: State<'_, AppState>, target: String, files: Vec<String>) -> ApiResult<()> {
    let files = made(&state, &files).ok_or_else(|| ApiError::new("only exported files can be sent"))?;
    let dir = suite_dir().filter(|d| targets_in(d, &files).iter().any(|t| t.id == target)).ok_or_else(|| ApiError::new("that app was not found"))?;
    suite::send(&dir, APP_ID, &target, &files).map_err(|e| ApiError::new(e.to_string()))
}

#[derive(Deserialize)]
pub struct ReportRequest {
    message: String,
    details: Option<String>,
    /// What the app was doing, as name and value.
    context: Vec<(String, String)>,
    /// The user's files, whose names stay out of the report.
    files: Vec<String>,
}

/// Text about an error for the clipboard. Nothing is sent anywhere.
#[tauri::command]
pub async fn error_report(app: AppHandle, state: State<'_, AppState>, request: ReportRequest) -> ApiResult<String> {
    let ffmpeg = state.status.read().await.as_ref().and_then(|s| s.ffmpeg.as_ref().map(|f| f.version.clone()));
    let version = app.package_info().version.to_string();
    let mut context = vec![("ffmpeg", ffmpeg.unwrap_or_default())];
    context.extend(request.context.iter().map(|(k, v)| (k.as_str(), v.clone())));
    let names: Vec<String> = (1..=request.files.len()).map(|i| format!("<file {i}>")).collect();
    let report = Report {
        app: "Cut Smithy",
        version: &version,
        context,
        error: &request.message,
        log: request.details.as_deref(),
        files: request.files.iter().map(String::as_str).zip(names.iter().map(String::as_str)).collect(),
    };
    Ok(report.text())
}

/// The newest release, if it is newer than this app.
#[tauri::command]
pub async fn newer_version(app: tauri::AppHandle) -> Option<String> {
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || crate::update::check("cut-smithy", &current)).await.ok().flatten()
}

#[tauri::command]
pub fn open_download_page() {
    crate::update::open_page("cut-smithy", suite_dir());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exported_files_go_to_the_apps_meant_for_them() {
        let tmp = tempfile::tempdir().unwrap();
        for id in ["cut-forge", "audio-editor", "handbrake-gui"] {
            suite::register(tmp.path(), id, id, "1.0.0", &["mp4", "mp3"]).unwrap();
        }
        let ids = |files: &[&str]| {
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            targets_in(tmp.path(), &files).into_iter().map(|t| t.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(&["/v/a.mp4"]), ["handbrake-gui"]);
        assert_eq!(ids(&["/v/a.MP3", "/v/b.mp3"]), ["audio-editor"]);
        assert!(ids(&["/v/a.mp4", "/v/a.mp3"]).is_empty(), "no app is meant for both");
        assert!(ids(&["/v/a.mka"]).is_empty(), "it does not open that");
        let state = AppState::default();
        state.made.lock().unwrap().insert("/v/a.mp4".into());
        assert!(made(&state, &["/v/a.mp4".into()]).is_some());
        assert!(made(&state, &["/v/a.mp4".into(), "/etc/passwd".into()]).is_none());
    }

    #[test]
    fn waveform_requests_replace_and_cancel_older_ones() {
        let mut w = WaveSlot::default();
        let first = w.begin(5).unwrap();
        let second = w.begin(6).unwrap();
        assert!(first.is_cancelled() && !second.is_cancelled());
        assert!(w.begin(4).is_none(), "an older request arrives late");
        assert!(!second.is_cancelled());
        w.cancel(5);
        assert!(!second.is_cancelled());
        w.cancel(6);
        assert!(second.is_cancelled());
        w.cancel(8);
        assert!(w.begin(8).is_none(), "cancelled before it arrived");
        assert!(w.begin(9).is_some());
    }
}
