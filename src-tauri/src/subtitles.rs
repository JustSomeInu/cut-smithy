//! Captions for exported files: the sound of a finished file is turned into text on
//! this computer (`captions.rs`) and saved next to it or as a subtitle track in it.
//! Also the download of speech models, which only the user starts.
//!
//! The finished file is what is listened to, so the times fit whatever was cut or
//! joined, and nothing that goes wrong here can cost the export.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::io::{AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::captions::{self, Cancel, Captions, Error, Options};
use crate::commands::AppState;
use crate::error::{ApiError, ApiResult};
use crate::tools::Tools;
use crate::{media, paths, process};

/// Progress of a model download: the id of the model and the bytes that are here.
pub const MODEL_EVENT: &str = "captions://model";

/// What the user asked for.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Request {
    /// Two-letter code of the spoken language; None = find out.
    pub language: Option<String>,
    /// Id of one of `captions::MODELS`.
    pub model: String,
    /// English captions whatever is spoken.
    pub translate: bool,
    /// An .srt file next to the video.
    pub file: bool,
    /// A subtitle track in the video.
    pub track: bool,
}

impl Request {
    /// Looks for the model too, so that a missing one is noticed before the export.
    pub fn validate(&self) -> ApiResult<PathBuf> {
        let file = check(&self.model, self.language.as_deref());
        if self.translate && !captions::model(&self.model).is_some_and(|m| m.translates) {
            return Err(ApiError::new("this speech model cannot translate"));
        }
        if !self.file && !self.track {
            return Err(ApiError::new("choose where the captions go"));
        }
        file
    }
}

/// The file of a speech model, if speech in this language can be recognised here.
pub fn check(model: &str, language: Option<&str>) -> ApiResult<PathBuf> {
    captions::supported().map_err(failed)?;
    let model = captions::model(model).ok_or_else(|| ApiError::new("unknown speech model"))?;
    if language.is_some_and(|l| !captions::languages().iter().any(|(code, _)| *code == l)) {
        return Err(ApiError::new("unknown language"));
    }
    model_file(model.id).ok_or_else(|| ApiError::with_code("the speech model is not on this computer", "no_model"))
}

fn failed(e: Error) -> ApiError {
    match e {
        Error::Cancelled => ApiError::with_code("cancelled", "cancelled"),
        Error::Failed(m) => ApiError::new(m),
    }
}

/// How the captions of an export went.
#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Outcome {
    /// Files that got captions.
    pub done: usize,
    /// New .srt files.
    pub files: Vec<String>,
    /// The videos that have captions now, each with its .srt file if it got one.
    pub made: Vec<(String, Option<String>)>,
    pub cancelled: bool,
    /// Why a file has no captions, or not the kind that was asked for.
    pub notes: Vec<Note>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Note {
    pub file: String,
    pub text: String,
    /// Something broke, as opposed to a file without speech.
    pub failed: bool,
}

// ------------------------------------------------------------ speech models

/// The model download that is running.
pub type Download = Mutex<Option<Cancel>>;

#[derive(Serialize)]
pub struct ModelInfo {
    #[serde(flatten)]
    model: &'static captions::Model,
    installed: bool,
}

#[derive(Serialize)]
pub struct Info {
    /// Why this computer cannot make captions.
    problem: Option<String>,
    models: Vec<ModelInfo>,
    /// Code and English name.
    languages: Vec<(&'static str, String)>,
}

fn model_file(id: &str) -> Option<PathBuf> {
    captions::installed(&captions::model_dir()?, captions::model(id)?)
}

pub fn info() -> Info {
    Info {
        problem: captions::supported().err().map(|e| failed(e).message),
        models: captions::MODELS.iter().map(|m| ModelInfo { model: m, installed: model_file(m.id).is_some() }).collect(),
        languages: captions::languages(),
    }
}

/// Downloads a speech model; false if it was cancelled. What is there by then stays
/// under another name, and the next download goes on from it.
pub async fn download<R: Runtime>(app: &AppHandle<R>, id: &str) -> ApiResult<bool> {
    let model = captions::model(id).ok_or_else(|| ApiError::new("unknown speech model"))?;
    let dir = captions::model_dir().ok_or_else(|| ApiError::new("no folder for downloads on this system"))?;
    let state = app.state::<AppState>();
    let cancel = Cancel::default();
    {
        let mut running = state.model.lock().map_err(|_| ApiError::new("state poisoned"))?;
        if running.is_some() {
            return Err(ApiError::new("a download is already running"));
        }
        *running = Some(cancel.clone());
    }
    let app2 = app.clone();
    let done = tokio::task::spawn_blocking(move || {
        let mut last: Option<Instant> = None;
        captions::download(&dir, model, &cancel, |bytes| {
            if bytes >= model.size || last.is_none_or(|t| t.elapsed() >= Duration::from_millis(200)) {
                last = Some(Instant::now());
                let _ = app2.emit(MODEL_EVENT, (model.id, bytes));
            }
        })
    })
    .await;
    if let Ok(mut running) = state.model.lock() {
        *running = None;
    }
    match done.map_err(|e| ApiError::new(e.to_string()))? {
        Ok(_) => Ok(true),
        Err(Error::Cancelled) => Ok(false),
        Err(e) => Err(failed(e)),
    }
}

pub fn cancel_download(download: &Download) {
    if let Some(cancel) = download.lock().ok().and_then(|d| d.clone()) {
        cancel.store(true, Ordering::Relaxed);
    }
}

// ------------------------------------------------------------------ captions

fn stop() -> ApiError {
    failed(Error::Cancelled)
}

/// The sound of a file from its start, as the recogniser wants it. `None` without
/// an audio track. `stream` picks one, otherwise it is the first. Gaps and a late start become silence, so that times stay right.
pub async fn samples(tools: &Tools, file: &str, stream: Option<u32>, cancel: &CancellationToken) -> ApiResult<Option<Vec<f32>>> {
    let info = media::probe_json(&tools.ffprobe, file).await?;
    let streams = info["streams"].as_array().cloned().unwrap_or_default();
    if !streams.iter().any(|s| s["codec_type"] == "audio") {
        return Ok(None);
    }
    let mut cmd = process::command(&tools.ffmpeg);
    let rate = captions::RATE.to_string();
    // Left alone, ffmpeg counts from the first sound in some formats.
    let start: f64 = info["format"]["start_time"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let filter = format!("asetpts=PTS-{start:.6}/TB,aresample=async=1:first_pts=0");
    let track = stream.map_or("0:a:0".into(), |i| format!("0:{i}"));
    cmd.args(["-nostdin", "-v", "error", "-copyts", "-i", file, "-map", &track, "-af", &filter, "-ac", "1", "-ar", &rate, "-f", "f32le", "-"]);
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut out = BufReader::new(child.stdout.take().ok_or_else(|| ApiError::new("ffmpeg produced no output"))?);
    let mut all = Vec::new();
    let mut block = vec![0u8; 1 << 16];
    let mut held = 0;
    loop {
        let n = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                return Err(stop());
            }
            n = out.read(&mut block[held..]) => n?,
        };
        held += n;
        let whole = held - held % 4;
        all.extend(captions::samples_from_f32le(&block[..whole]));
        block.copy_within(whole..held, 0);
        held -= whole;
        if n == 0 {
            break;
        }
    }
    if !child.wait().await?.success() {
        return Err(ApiError::new("ffmpeg could not read the sound"));
    }
    Ok(Some(all))
}

/// How a container stores text; `None` if it cannot, or players do not expect it.
fn track_codec(file: &Path) -> Option<&'static str> {
    match paths::extension(file).as_str() {
        "mp4" | "m4v" | "mov" => Some("mov_text"),
        "mkv" => Some("srt"),
        "webm" => Some("webvtt"),
        _ => None,
    }
}

/// Stream, time and size of every packet, as far as they belong to `streams`. They
/// are numbered by their place there.
async fn packets(tools: &Tools, file: &str, streams: &[usize]) -> ApiResult<Vec<(usize, Option<f64>, u64)>> {
    let mut cmd = process::command(&tools.ffprobe);
    cmd.args(["-v", "error", "-show_entries", "packet=stream_index,pts_time,size", "-of", "csv=p=0", file]);
    let out = cmd.output().await?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut all: Vec<_> = text
        .lines()
        .filter_map(|l| {
            let mut f = l.split(',');
            let index: usize = f.next()?.parse().ok()?;
            Some((streams.iter().position(|s| *s == index)?, f.next()?.parse().ok(), f.next()?.trim().parse().ok()?))
        })
        .collect();
    all.sort_by_key(|p| p.0); // stable: the order within a stream stays
    Ok(all)
}

/// Puts the captions into the file as a track. The file is replaced only by one
/// that has all of its packets at the same times.
async fn add_track(tools: &Tools, file: &str, text: &Captions, cancel: &CancellationToken) -> ApiResult<()> {
    copy_with_track(tools, file, text, None, Path::new(file), cancel).await
}

/// Writes `out`, which is `file` with the captions as another track, or in place of
/// the subtitle track with the number `instead`. `out` is only written if it has
/// all other packets at the same times.
pub async fn copy_with_track(tools: &Tools, file: &str, text: &Captions, instead: Option<usize>, out: &Path, cancel: &CancellationToken) -> ApiResult<()> {
    let codec = track_codec(out).ok_or_else(|| ApiError::new("this format has no subtitle tracks"))?;
    let info = media::probe_json(&tools.ffprobe, file).await?;
    let streams = info["streams"].as_array().cloned().unwrap_or_default();
    let kept: Vec<usize> = (0..streams.len()).filter(|i| Some(*i) != instead).collect();
    let subtitles = kept.iter().filter(|i| streams[**i]["codec_type"] == "subtitle").count();
    let dir = tempfile_dir(out)?;
    let srt = dir.0.join("captions.srt");
    tokio::fs::write(&srt, text.to_srt()).await?;
    let new = dir.0.join(format!("new.{}", paths::extension(out)));
    let (srt, new) = (srt.to_string_lossy().into_owned(), new.to_string_lossy().into_owned());

    let mut cmd = process::command(&tools.ffmpeg);
    cmd.args(["-nostdin", "-v", "error", "-n", "-i", file, "-f", "srt", "-i", &srt, "-map", "0"]);
    if let Some(old) = instead {
        cmd.arg("-map").arg(format!("-0:{old}"));
    }
    cmd.args(["-map", "1", "-c", "copy"]);
    cmd.arg(format!("-c:s:{subtitles}")).arg(codec);
    cmd.arg(format!("-metadata:s:s:{subtitles}")).arg(format!("language={}", captions::track_language(&text.language)));
    if codec == "mov_text" {
        cmd.args(["-movflags", "+faststart"]);
    }
    let child = cmd.arg(&new).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    let done = tokio::select! {
        _ = cancel.cancelled() => return Err(stop()),
        done = child.wait_with_output() => done?,
    };
    if !done.status.success() {
        let log = String::from_utf8_lossy(&done.stderr);
        return Err(ApiError::new(log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed").to_string()));
    }
    let copied: Vec<usize> = (0..kept.len()).collect();
    let (before, after) = (packets(tools, file, &kept).await?, packets(tools, &new, &copied).await?);
    let same = |a: &(usize, Option<f64>, u64), b: &(usize, Option<f64>, u64)| {
        a.0 == b.0 && a.2 == b.2 && (a.1.unwrap_or(0.0) - b.1.unwrap_or(0.0)).abs() < 0.003
    };
    let tracks = media::probe_json(&tools.ffprobe, &new).await?["streams"].as_array().map_or(0, Vec::len);
    if before.len() != after.len() || tracks <= kept.len() || !before.iter().zip(&after).all(|(a, b)| same(a, b)) {
        return Err(ApiError::new("the track would have changed the video"));
    }
    if cancel.is_cancelled() {
        return Err(stop());
    }
    tokio::fs::rename(&new, out).await?;
    Ok(())
}

/// A folder of our own next to the file, on the same drive. It goes when dropped.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tempfile_dir(near: &Path) -> std::io::Result<Folder> {
    let path = near.with_file_name(format!(".cut-forge-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&path)?;
    Ok(Folder(path))
}

/// Recognises the speech in samples; the real one is `captions::transcribe`.
pub type Listen = fn(&Path, &[f32], &Options, &Cancel, &mut dyn FnMut(f32)) -> Result<Captions, Error>;

/// Makes captions for the finished files. `progress` gets the number of the file and
/// how far it is, from 0 to 1.
pub async fn make(
    tools: &Tools,
    request: &Request,
    model: &Path,
    outputs: &[String],
    cancel: &CancellationToken,
    listen: Listen,
    progress: impl Fn(usize, f64) + Send + Sync + Clone + 'static,
) -> Outcome {
    let mut outcome = Outcome::default();
    for (i, file) in outputs.iter().enumerate() {
        progress(i, 0.0);
        let show = progress.clone();
        let note = |text: String, failed: bool| Note { file: file.clone(), text, failed };
        let heard = hear(tools, request, model, file, cancel, listen, move |f| show(i, f)).await;
        let text = match heard {
            Ok(Some(text)) if !text.cues.is_empty() => text,
            Ok(Some(_)) => {
                outcome.notes.push(note("no speech was found".into(), false));
                continue;
            }
            Ok(None) => {
                outcome.notes.push(note("the file has no sound".into(), false));
                continue;
            }
            Err(e) if e.code.as_deref() == Some("cancelled") => {
                outcome.cancelled = true;
                break;
            }
            Err(e) => {
                outcome.notes.push(note(e.message, true));
                continue;
            }
        };
        let mut as_file = request.file;
        let mut done = false;
        let mut srt = None;
        if request.track {
            match add_track(tools, file, &text, cancel).await {
                Ok(()) => done = true,
                // The text is there and took long to make: keep it another way.
                Err(e) => {
                    as_file = true;
                    if e.code.as_deref() != Some("cancelled") {
                        outcome.notes.push(note(format!("the captions could not go into the video and are in an .srt file next to it: {}", e.message), track_codec(Path::new(file)).is_some()));
                    }
                }
            }
        }
        if as_file {
            match text.save_next_to(Path::new(file)) {
                Ok(path) => {
                    let path = path.to_string_lossy().into_owned();
                    outcome.files.push(path.clone());
                    srt = Some(path);
                    done = true;
                }
                Err(e) => outcome.notes.push(note(failed(e).message, true)),
            }
        }
        if done {
            outcome.done += 1;
            outcome.made.push((file.clone(), srt));
        }
        if cancel.is_cancelled() {
            outcome.cancelled = i + 1 < outputs.len();
            break;
        }
    }
    outcome
}

pub async fn hear(
    tools: &Tools,
    request: &Request,
    model: &Path,
    file: &str,
    cancel: &CancellationToken,
    listen: Listen,
    progress: impl Fn(f64) + Send + 'static,
) -> ApiResult<Option<Captions>> {
    let Some(sound) = samples(tools, file, None, cancel).await? else { return Ok(None) };
    let options = Options { language: request.language.clone(), translate: request.translate };
    let model = model.to_path_buf();
    work(cancel, progress, move |stop, show| listen(&model, &sound, &options, stop, show)).await.map(Some)
}

/// Recognise speech on a thread of its own, until `cancel`.
pub async fn work<T: Send + 'static>(
    cancel: &CancellationToken,
    progress: impl Fn(f64) + Send + 'static,
    job: impl FnOnce(&Cancel, &mut dyn FnMut(f32)) -> Result<T, Error> + Send + 'static,
) -> ApiResult<T> {
    let flag = Cancel::default();
    let own = flag.clone();
    let mut work = tokio::task::spawn_blocking(move || {
        let mut last = Instant::now();
        job(&own, &mut |f| {
            if last.elapsed() >= Duration::from_millis(150) {
                last = Instant::now();
                progress(f64::from(f));
            }
        })
    });
    let done = tokio::select! {
        done = &mut work => done,
        _ = cancel.cancelled() => {
            flag.store(true, Ordering::Relaxed);
            work.await
        }
    };
    done.map_err(|e| ApiError::new(e.to_string()))?.map_err(failed)
}

/// `captions::transcribe` in the form of `Listen`.
pub fn recognise(model: &Path, sound: &[f32], options: &Options, cancel: &Cancel, progress: &mut dyn FnMut(f32)) -> Result<Captions, Error> {
    captions::transcribe(model, sound, options, cancel, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::Cue;
    use crate::tools::Encoders;

    fn request(file: bool, track: bool) -> Request {
        Request { language: Some("de".into()), model: "small".into(), translate: false, file, track }
    }

    fn tools() -> Option<Tools> {
        let ok = std::process::Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success());
        ok.then(|| Tools { ffmpeg: "ffmpeg".into(), ffprobe: "ffprobe".into(), drops_packets: false, encoders: Encoders::default() })
    }

    fn make_file(path: &Path, args: &str) -> String {
        let status = std::process::Command::new("ffmpeg").args(["-v", "error"]).args(args.split(' ')).arg(path).status().unwrap();
        assert!(status.success());
        path.to_string_lossy().into_owned()
    }

    /// Hears one word where the sound begins.
    fn fake(_: &Path, sound: &[f32], options: &Options, _: &Cancel, progress: &mut dyn FnMut(f32)) -> Result<Captions, Error> {
        progress(1.0);
        let from = sound.iter().position(|s| s.abs() > 0.02).map(|i| i as f64 / captions::RATE as f64);
        let cues = from.map(|start| Cue { start, end: start + 1.0, text: "Grüße".into() }).into_iter().collect();
        Ok(Captions { language: options.language.clone().unwrap(), cues })
    }

    /// Whether the first cue is at 1.5 s, where the sound of the test files begins.
    fn starts_late(srt: &str) -> bool {
        srt.starts_with("1\n00:00:01,5") || srt.starts_with("1\n00:00:01,49")
    }

    fn broken(_: &Path, _: &[f32], _: &Options, _: &Cancel, _: &mut dyn FnMut(f32)) -> Result<Captions, Error> {
        Err(Error::Failed("out of memory".into()))
    }

    const VIDEO: &str = "-f lavfi -i testsrc2=s=128x72:r=25:d=4 -itsoffset 1.5 -f lavfi -i sine=d=2 -map 0 -map 1 -c:v mpeg4 -bf 2";

    #[tokio::test]
    #[ignore = "needs a speech model and recordings"]
    async fn speech_in_a_video_becomes_a_file_and_a_track() {
        let model = std::env::var("WHISPER_MODEL").unwrap();
        let sound = Path::new(&std::env::var("WHISPER_AUDIO").unwrap()).join("de.f32");
        let dir = tempfile::tempdir().unwrap();
        let args = format!("-f lavfi -i testsrc2=s=128x72:r=25:d=20 -f f32le -ar 16000 -ac 1 -i {} -c:v mpeg4 -c:a aac", sound.display());
        let file = make_file(&dir.path().join("clip.mp4"), &args);
        let request = Request { language: None, ..request(true, true) };
        let got = make(&tools().unwrap(), &request, Path::new(&model), std::slice::from_ref(&file), &CancellationToken::new(), recognise, |_, _| {}).await;
        assert_eq!((got.done, got.notes.len()), (1, 0));
        let srt = std::fs::read_to_string(&got.files[0]).unwrap();
        println!("{srt}");
        assert!(srt.to_lowercase().replace('\n', " ").contains("größe"));
        let info = media::probe_json(Path::new("ffprobe"), &file).await.unwrap();
        assert_eq!(info["streams"][2]["tags"]["language"].as_str(), Some("deu"));
    }

    #[tokio::test]
    async fn captions_fit_the_file_and_never_replace_another_one() {
        let Some(tools) = tools() else { return };
        let dir = tempfile::tempdir().unwrap();
        let run = |file: String, r: Request, listen: Listen| {
            let tools = tools.clone();
            async move { make(&tools, &r, Path::new("m"), &[file], &CancellationToken::new(), listen, |_, _| {}).await }
        };
        for ext in ["mp4", "mkv"] {
            let file = make_file(&dir.path().join(format!("clip-{ext}.{ext}")), VIDEO);
            let before = packets(&tools, &file, &[0, 1]).await.unwrap();
            let size = std::fs::metadata(&file).unwrap().len();
            let got = run(file.clone(), request(true, false), fake).await;
            assert_eq!((got.done, got.notes.len(), got.files.len()), (1, 0, 1));
            let srt = std::fs::read_to_string(&got.files[0]).unwrap();
            assert!(starts_late(&srt), "{srt}");
            assert_eq!(std::fs::metadata(&file).unwrap().len(), size, "the video is as it was");

            let got = run(file.clone(), request(false, true), fake).await;
            assert_eq!(got, Outcome { done: 1, made: vec![(file.clone(), None)], ..Outcome::default() });
            let info = media::probe_json(Path::new("ffprobe"), &file).await.unwrap();
            let s = &info["streams"][2];
            assert_eq!(s["codec_type"].as_str(), Some("subtitle"), "{s}");
            // Newer versions of ffprobe say "ger".
            assert!(matches!(s["tags"]["language"].as_str(), Some("deu" | "ger")), "{s}");
            assert_eq!(packets(&tools, &file, &[0, 1]).await.unwrap().len(), before.len());
            // Once more: a second track, and a second .srt next to the first.
            let got = run(file.clone(), request(true, true), fake).await;
            assert_eq!((got.done, got.files.len()), (1, 1));
            assert_eq!(std::fs::read_to_string(dir.path().join(format!("clip-{ext}.srt"))).unwrap(), srt);
        }
        // Formats without subtitle tracks get the file instead.
        let ts = make_file(&dir.path().join("other.ts"), VIDEO);
        let got = run(ts, request(false, true), fake).await;
        assert!(got.files[0].ends_with("other.srt") && !got.notes[0].failed, "{got:?}");
        assert!(starts_late(&std::fs::read_to_string(&got.files[0]).unwrap()));
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with('.')).collect();
        assert!(left.is_empty());
    }

    #[tokio::test]
    async fn a_failed_or_cancelled_caption_step_keeps_the_export() {
        let Some(tools) = tools() else { return };
        let dir = tempfile::tempdir().unwrap();
        let sound = make_file(&dir.path().join("a.mp4"), VIDEO);
        let mute = make_file(&dir.path().join("b.mp4"), "-f lavfi -i testsrc2=s=128x72:r=25:d=1 -c:v mpeg4");
        let silent = make_file(&dir.path().join("c.mp4"), "-f lavfi -i anullsrc=d=1 -c:a aac");
        let files = [sound.clone(), mute.clone(), silent.clone()];
        let got = make(&tools, &request(true, true), Path::new("m"), &files, &CancellationToken::new(), broken, |_, _| {}).await;
        assert_eq!(got.notes.iter().map(|n| n.failed).collect::<Vec<_>>(), [true, false, true]);
        let got = make(&tools, &request(true, true), Path::new("m"), &files, &CancellationToken::new(), fake, |_, _| {}).await;
        assert_eq!((got.done, got.notes.iter().filter(|n| !n.failed).count()), (1, 2));
        let token = CancellationToken::new();
        token.cancel();
        let got = make(&tools, &request(true, true), Path::new("m"), &files, &token, fake, |_, _| {}).await;
        assert!(got.cancelled && got.done == 0);
        assert!(files.iter().all(|f| Path::new(f).is_file()));
    }

    #[test]
    fn requests_are_checked() {
        let wrong = |r: Request| r.validate().unwrap_err().message;
        assert_eq!(wrong(Request { model: "../x".into(), ..request(true, false) }), "unknown speech model");
        assert_eq!(wrong(Request { language: Some("xx".into()), ..request(true, false) }), "unknown language");
        assert_eq!(wrong(Request { model: "large".into(), translate: true, ..request(true, false) }), "this speech model cannot translate");
        assert_eq!(wrong(request(false, false)), "choose where the captions go");
        let v: serde_json::Value = serde_json::to_value(info()).unwrap();
        assert!(v["models"][0]["size"].is_u64() && v["languages"].as_array().unwrap().len() > 50);
    }
}
