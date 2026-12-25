//! The shape of an audio track for the timeline. ffmpeg decodes the track and
//! nothing but the loudest sample of each short, equally long slot is kept.
//!
//! Every decoded frame is placed by its own time stamp, never by counting
//! samples, so audio that starts late or has gaps is drawn where it is heard.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, UNIX_EPOCH};

use base64::Engine;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::detect::value;
use crate::error::{ApiError, ApiResult};
use crate::process;

pub const CHUNK_EVENT: &str = "waveform://chunk";

/// At most this many slots per file, a byte each, however long it is. Enough for
/// one per pixel when fully zoomed in.
const MAX_SLOTS: f64 = 1_000_000.0;
/// Slots per second in short files.
const MAX_RATE: f64 = 2000.0;
/// Decoded audio may wait this long (in bytes) for the log line that places it.
const MAX_WAITING: usize = 16 << 20;
const LOG_LINES: usize = 20;

#[derive(Debug, Clone, Deserialize)]
pub struct WaveRequest {
    /// Counts up with every request, so late cancels and results can be told apart.
    pub id: u64,
    pub path: String,
    /// Absolute ffprobe index of the audio stream.
    pub stream: u32,
    /// Time stamp of the start of the file.
    pub start_time: f64,
    pub duration: f64,
    pub channels: Option<u32>,
    pub sample_rate: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct Waveform {
    /// Slots per second.
    pub rate: f64,
    /// Base64, a byte per slot from the start of the file: 0 where there is no
    /// audio, otherwise 1 (silence) to 255 (full scale), on a square root curve.
    pub data: String,
}

/// A piece of an unfinished waveform.
#[derive(Debug, Clone, Serialize)]
pub struct Chunk {
    pub id: u64,
    pub rate: f64,
    /// Number of slots of the whole file.
    pub slots: usize,
    pub offset: usize,
    pub data: String,
    /// Seconds from the start of the file that have been read.
    pub done: f64,
}

fn encode(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// Square root: quiet speech stays visible next to loud passages.
fn level(peak: u16) -> u8 {
    1 + (254.0 * (f64::from(peak) / 32768.0).sqrt()).round() as u8
}

struct Peaks {
    rate: f64,
    slots: Vec<u8>,
    /// Slots changed since they were last sent.
    changed: Option<(usize, usize)>,
    done: f64,
}

impl Peaks {
    fn new(duration: f64) -> Self {
        let rate = (MAX_SLOTS / duration).min(MAX_RATE);
        Self { rate, slots: vec![0; (duration * rate).ceil() as usize], changed: None, done: 0.0 }
    }

    /// Add interleaved 16-bit samples that begin `time` seconds into the file.
    fn add(&mut self, time: f64, samples: &[u8], channels: usize, sample_rate: f64) {
        let step = channels * 2;
        let count = samples.len() / step;
        let mut from = (-time * sample_rate).ceil().max(0.0) as usize;
        while from < count {
            let slot = ((time + from as f64 / sample_rate) * self.rate) as usize;
            if slot >= self.slots.len() {
                break;
            }
            let end = (((slot + 1) as f64 / self.rate - time) * sample_rate).ceil() as usize;
            let end = end.clamp(from + 1, count);
            let peak = samples[from * step..end * step].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).unsigned_abs()).max();
            self.slots[slot] = self.slots[slot].max(level(peak.unwrap_or(0)));
            self.changed = Some(self.changed.map_or((slot, slot + 1), |(a, b)| (a.min(slot), b.max(slot + 1))));
            from = end;
        }
        self.done = self.done.max(time + count as f64 / sample_rate);
    }

    fn take_chunk(&mut self, id: u64) -> Option<Chunk> {
        let (a, b) = self.changed.take()?;
        Some(Chunk { id, rate: self.rate, slots: self.slots.len(), offset: a, data: encode(&self.slots[a..b]), done: self.done })
    }
}

/// The format audio is decoded to. Fixed, because a track can change halfway.
struct Format {
    channels: usize,
    sample_rate: u32,
}

impl Format {
    fn of(req: &WaveRequest) -> Self {
        // Mixing stereo down to mono could cancel sound out.
        let channels = if req.channels == Some(1) { 1 } else { 2 };
        Self { channels, sample_rate: req.sample_rate.unwrap_or(48_000).clamp(8_000, 48_000) }
    }
}

fn args(req: &WaveRequest, format: &Format) -> Vec<String> {
    // The filter reports time stamps at the "info" log level. Real time stamps
    // (`-copyts`) are needed: otherwise ffmpeg counts from the start of the audio
    // in formats such as MPEG-TS. Microseconds are exact, unlike `pts_time`.
    let mut a: Vec<String> =
        ["-hide_banner", "-nostdin", "-nostats", "-loglevel", "info", "-copyts", "-threads", "1", "-i"].map(String::from).into();
    a.push(req.path.clone());
    let layout = if format.channels == 1 { "mono" } else { "stereo" };
    a.extend(["-map".into(), format!("0:{}", req.stream), "-af".into()]);
    a.push(format!("aformat=sample_fmts=s16:sample_rates={}:channel_layouts={layout},asettb=1/1000000,ashowinfo", format.sample_rate));
    a.extend(["-c:a", "pcm_s16le", "-f", "s16le", "pipe:1"].map(String::from));
    a
}

/// One decoded frame as announced in the log: time stamp in seconds, if it has
/// one, and samples per channel.
fn parse_frame(line: &str) -> Option<(Option<f64>, usize)> {
    let (_, rest) = line.split_once("ashowinfo")?;
    let samples = value(rest, " nb_samples:")?;
    Some((value(rest, " pts:").map(|us| us / 1_000_000.0), samples as usize))
}

/// Decode the track and measure it. `send` receives what is new about ten times a
/// second. While `paused` returns true nothing is read, which stops ffmpeg too.
async fn scan(ffmpeg: &Path, req: &WaveRequest, cancel: &CancellationToken, paused: impl Fn() -> bool, send: impl Fn(Chunk)) -> ApiResult<Peaks> {
    let cancelled = || ApiError::with_code("waveform cancelled", "cancelled");
    let format = Format::of(req);
    let mut cmd = process::command(ffmpeg);
    cmd.args(args(req, &format)).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| ApiError::new(format!("could not start ffmpeg: {e}")))?;
    let no_output = || ApiError::new("ffmpeg produced no output");
    let mut stdout = child.stdout.take().ok_or_else(no_output)?;
    let mut stderr = BufReader::new(child.stderr.take().ok_or_else(no_output)?).lines();

    let mut peaks = Peaks::new(req.duration);
    let rate = f64::from(format.sample_rate);
    let mut frames: VecDeque<(Option<f64>, usize)> = VecDeque::new();
    let mut waiting: Vec<u8> = Vec::new();
    let mut buffer = vec![0; 64 << 10];
    let mut next = req.start_time;
    let mut log: VecDeque<String> = VecDeque::new();
    let mut last_sent = Instant::now();
    let (mut out_open, mut err_open) = (true, true);
    while out_open || err_open {
        while paused() {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
        }
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                return Err(cancelled());
            }
            read = stdout.read(&mut buffer), if out_open => match read {
                Ok(n) if n > 0 => waiting.extend_from_slice(&buffer[..n]),
                _ => out_open = false,
            },
            line = stderr.next_line(), if err_open => match line {
                Ok(Some(l)) => match parse_frame(&l) {
                    Some(frame) => frames.push_back(frame),
                    None => {
                        if log.len() == LOG_LINES {
                            log.pop_front();
                        }
                        log.push_back(l);
                    }
                },
                _ => err_open = false,
            },
        }
        let mut used = 0;
        while let Some(&(time, samples)) = frames.front() {
            let size = samples * format.channels * 2;
            let Some(data) = waiting.get(used..used + size) else { break };
            let time = time.unwrap_or(next);
            peaks.add(time - req.start_time, data, format.channels, rate);
            next = time + samples as f64 / rate;
            used += size;
            frames.pop_front();
        }
        waiting.drain(..used);
        if waiting.len() > MAX_WAITING {
            let _ = child.kill().await;
            return Err(ApiError::new("unexpected ffmpeg output"));
        }
        if last_sent.elapsed() > Duration::from_millis(100) {
            last_sent = Instant::now();
            if let Some(c) = peaks.take_chunk(req.id) {
                send(c);
            }
        }
    }
    // A damaged file still shows what could be read.
    if !child.wait().await?.success() && peaks.done == 0.0 {
        let log = Vec::from(log).join("\n");
        return Err(ApiError::with_code("ffmpeg could not read the sound of this file", "ffmpeg").details(log));
    }
    Ok(peaks)
}

/// The waveform of a track, from the cache if the file has not changed.
pub async fn load(
    ffmpeg: &Path,
    cache: &Path,
    req: &WaveRequest,
    cancel: CancellationToken,
    paused: impl Fn() -> bool,
    send: impl Fn(Chunk),
) -> ApiResult<Waveform> {
    if !(req.duration.is_finite() && req.duration > 0.0 && req.start_time.is_finite()) {
        return Err(ApiError::new("the length of this file is not known"));
    }
    let key = cache_key(req);
    let rate = Peaks::new(req.duration).rate;
    if let Some(slots) = key.as_deref().and_then(|k| read_cache(cache, req, k)) {
        return Ok(Waveform { rate, data: encode(&slots) });
    }
    let peaks = scan(ffmpeg, req, &cancel, paused, send).await?;
    // Not for a file that is still being written.
    if let Some(k) = key.filter(|k| cache_key(req).as_ref() == Some(k)) {
        let _ = write_cache(cache, req, &k, &peaks.slots);
    }
    Ok(Waveform { rate, data: encode(&peaks.slots) })
}

// ------------------------------------------------------------------- cache

/// All cached waveforms together; the ones used longest ago go first.
const CACHE_BYTES: u64 = 64 << 20;
/// Raise when the stored bytes change their meaning.
const CACHE_VERSION: u32 = 1;

/// Everything the result depends on. Stored in front of it and compared as a
/// whole, so a changed file never matches.
fn cache_key(req: &WaveRequest) -> Option<String> {
    let m = fs::metadata(&req.path).ok()?;
    let modified = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("cut-forge waveform {CACHE_VERSION}\n{}\n{}\n{}\n{modified}\n{}\n{}\n\n", req.path, req.stream, m.len(), req.duration, req.start_time))
}

/// One file per track, so a new version of a video replaces the old one.
fn cache_file(dir: &Path, req: &WaveRequest) -> PathBuf {
    dir.join(format!("{:016x}-{}", crate::paths::hash(&req.path), req.stream))
}

fn read_cache(dir: &Path, req: &WaveRequest, key: &str) -> Option<Vec<u8>> {
    let file = cache_file(dir, req);
    let slots = fs::read(&file).ok()?.strip_prefix(key.as_bytes())?.to_vec();
    if slots.len() != Peaks::new(req.duration).slots.len() {
        return None;
    }
    if let Ok(f) = fs::File::options().append(true).open(&file) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    Some(slots)
}

fn write_cache(dir: &Path, req: &WaveRequest, key: &str, slots: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    fs::write(&tmp, [key.as_bytes(), slots].concat()).and_then(|()| fs::rename(&tmp, cache_file(dir, req))).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    prune(dir, CACHE_BYTES);
    Ok(())
}

fn prune(dir: &Path, limit: u64) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<_> = entries.filter_map(|e| e.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), e.path())))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut total = 0;
    for (_, size, path) in files {
        total += size;
        if total > limit {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn clear_cache(dir: &Path) {
    prune(dir, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media;
    use std::process::Command;
    use std::sync::Mutex;

    fn request(path: &str, duration: f64) -> WaveRequest {
        WaveRequest { id: 1, path: path.into(), stream: 1, start_time: 0.0, duration, channels: Some(1), sample_rate: Some(48_000) }
    }

    fn samples(values: &[i16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn size_is_bounded_and_fine_enough() {
        assert_eq!((Peaks::new(10.0).rate, Peaks::new(10.0).slots.len()), (2000.0, 20_000));
        let day = Peaks::new(86_400.0);
        assert!((1_000_000..=1_000_001).contains(&day.slots.len()) && day.rate > 11.0);
    }

    #[test]
    fn frames_are_placed_by_their_time() {
        let mut p = Peaks::new(10.0);
        // A second of quiet, a gap, then one loud sample 2.5 s into the file.
        p.add(1.0, &samples(&[0; 1000]), 1, 1000.0);
        let mut loud = [0; 1000];
        loud[500] = i16::MIN;
        p.add(2.0, &samples(&loud), 1, 1000.0);
        assert_eq!(p.slots.iter().position(|v| *v > 0), Some(2000), "nothing before the audio starts");
        assert_eq!(p.slots.iter().position(|v| *v == 255), Some(5000));
        assert_eq!(p.slots.iter().filter(|v| **v > 1).count(), 1);
        assert_eq!(p.done, 3.0);
        assert_eq!(p.take_chunk(7).map(|c| (c.id, c.offset, c.slots)), Some((7, 2000, 20_000)));
        assert!(p.take_chunk(7).is_none());

        // Encoder delay before the start, and more audio than the file is long.
        p.add(-0.5, &samples(&[i16::MAX; 501]), 1, 1000.0);
        assert_eq!((p.slots[0], p.slots[2]), (255, 0));
        p.add(9.9, &samples(&[9; 1000]), 1, 1000.0);
        assert_eq!(p.take_chunk(7).unwrap().offset, 0);
    }

    #[test]
    fn the_loudest_channel_counts() {
        let mut p = Peaks::new(1.0);
        p.add(0.0, &samples(&[0, -8192, 0, 0]), 2, 2000.0);
        assert_eq!(p.slots[..3], [128, 1, 0]);
    }

    #[test]
    fn reads_frames_from_the_log() {
        let l = "[Parsed_ashowinfo_2 @ 0x55] n:1 pts:21333 pts_time:0.021333 fmt:s16 channels:2 chlayout:stereo rate:48000 nb_samples:1024 checksum:E9 plane_checksums: [ E9 ]";
        assert_eq!(parse_frame(l), Some((Some(0.021333), 1024)));
        assert_eq!(parse_frame(&l.replace("pts:21333", "pts:NOPTS")), Some((None, 1024)));
        assert_eq!(parse_frame("[aac @ 0x55] pts:1 nb_samples:3"), None);
    }

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let d = crate::paths::new_temp_dir();
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cache_forgets_changed_files_and_stays_small() {
        let dir = Dir::new();
        let cache = dir.0.join("cache");
        let video = dir.path("a.mp4");
        fs::write(&video, "one").unwrap();
        let req = request(&video, 0.01);
        let key = cache_key(&req).unwrap();
        let slots = [7; 20];
        write_cache(&cache, &req, &key, &slots).unwrap();
        assert_eq!(read_cache(&cache, &req, &key).unwrap(), slots);
        assert!(read_cache(&cache, &WaveRequest { stream: 2, ..req.clone() }, &key).is_none());

        fs::write(&video, "two").unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        fs::File::options().append(true).open(&video).unwrap().set_modified(later).unwrap();
        let changed = cache_key(&req).unwrap();
        assert!(read_cache(&cache, &req, &changed).is_none(), "same size, other time");
        write_cache(&cache, &req, &changed, &slots).unwrap();
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1, "replaces the old one");

        for (i, name) in ["old", "older", "new"].into_iter().enumerate() {
            fs::write(cache.join(name), [0; 100]).unwrap();
            let time = later + Duration::from_secs([20, 10, 30][i]);
            fs::File::options().append(true).open(cache.join(name)).unwrap().set_modified(time).unwrap();
        }
        prune(&cache, 250);
        let mut left: Vec<_> = fs::read_dir(&cache).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["new", "old"]);
        clear_cache(&cache);
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    }

    // ------------------------------------------- with the ffmpeg on this machine

    const CLICKS: [f64; 5] = [0.5, 1.7, 2.9, 5.1, 6.3];

    fn run(args: &[&str]) {
        assert!(Command::new("ffmpeg").args(["-v", "error"]).args(args).status().unwrap().success());
    }

    fn installed() -> bool {
        let ok = |t: &str| Command::new(t).arg("-version").output().is_ok_and(|o| o.status.success());
        let ok = ok("ffmpeg") && ok("ffprobe");
        if !ok {
            eprintln!("skipped: ffmpeg is not on PATH");
        }
        ok
    }

    /// Eight seconds of picture and short clicks, with the sound `delay` seconds late.
    fn clicks(out: &str, delay: &str, extra: &[&str]) {
        let tests: Vec<String> = CLICKS.iter().map(|t| format!("between(t,{t},{})", t + 0.01)).collect();
        let sound = format!("aevalsrc='0.8*sin(2*PI*2000*t)*({})':s=48000:d=8", tests.join("+"));
        let mut args = vec!["-f", "lavfi", "-i", "testsrc2=s=160x120:r=25:d=8", "-itsoffset", delay, "-f", "lavfi", "-i", &sound];
        args.extend(["-map", "0", "-map", "1", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
        args.extend(extra);
        args.push(out);
        run(&args);
    }

    /// Where the picture of time zero is in the finished file, seen from its start.
    fn picture_start(path: &str, start_time: f64) -> f64 {
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0", path])
            .output()
            .unwrap();
        let times = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).fold(f64::MAX, f64::min);
        times - start_time
    }

    async fn waveform(dir: &Dir, path: &str) -> (Vec<u8>, f64, f64) {
        let info = media::probe(Path::new("ffprobe"), path).await.unwrap();
        let track = info.streams.iter().find(|s| s.kind == media::StreamKind::Audio).unwrap();
        let req = WaveRequest {
            id: 3,
            path: path.into(),
            stream: track.index,
            start_time: info.start_time,
            duration: info.duration,
            channels: track.channels,
            sample_rate: track.sample_rate,
        };
        let sent = Mutex::new(vec![0; Peaks::new(info.duration).slots.len()]);
        let decode = |s: &str| base64::engine::general_purpose::STANDARD.decode(s).unwrap();
        let collect = |c: Chunk| {
            let data = decode(&c.data);
            sent.lock().unwrap()[c.offset..c.offset + data.len()].copy_from_slice(&data);
        };
        let cache = dir.0.join("cache");
        let w = load(Path::new("ffmpeg"), &cache, &req, CancellationToken::new(), || false, collect).await.unwrap();
        let slots = decode(&w.data);
        let sent = sent.into_inner().unwrap();
        assert!(sent.iter().zip(&slots).all(|(a, b)| *a == 0 || a <= b), "pieces agree with the result");
        let again = load(Path::new("no-such-ffmpeg"), &cache, &req, CancellationToken::new(), || false, |_| {}).await.unwrap();
        assert_eq!(again.data, w.data, "the second time it comes from the cache");
        (slots, w.rate, info.start_time)
    }

    /// Start of every loud passage, in seconds.
    fn onsets(slots: &[u8], rate: f64) -> Vec<f64> {
        let mut out: Vec<f64> = Vec::new();
        for (i, _) in slots.iter().enumerate().filter(|(_, v)| **v > level(6000)) {
            let t = i as f64 / rate;
            if out.last().is_none_or(|l| t - l > 0.1) {
                out.push(t);
            }
        }
        out
    }

    fn assert_near(found: &[f64], expected: &[f64], name: &str) {
        let near = found.len() == expected.len() && found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.004);
        assert!(near, "{name}: {found:?} instead of {expected:?}");
    }

    #[tokio::test]
    async fn clicks_are_drawn_where_they_are_heard() {
        if !installed() {
            return;
        }
        let dir = Dir::new();
        for ext in ["mp4", "mkv", "ts", "mov"] {
            for delay in ["0", "1.234", "-0.3"] {
                let path = dir.path(&format!("a{delay}.{ext}"));
                clicks(&path, delay, &[]);
                let (slots, rate, start) = waveform(&dir, &path).await;
                let shift = picture_start(&path, start) + delay.parse::<f64>().unwrap();
                let expected: Vec<f64> = CLICKS.iter().map(|t| t + shift).collect();
                assert_near(&onsets(&slots, rate), &expected, &path);
                if delay == "1.234" {
                    let first = slots.iter().position(|v| *v > 0).unwrap() as f64 / rate;
                    assert!((first - shift).abs() < 0.03, "{path}: audio starts at {first}");
                }
            }
        }
    }

    #[tokio::test]
    async fn gaps_do_not_move_later_sound() {
        if !installed() {
            return;
        }
        let dir = Dir::new();
        for ext in ["mkv", "ts", "mp4"] {
            let whole = dir.path(&format!("whole.{ext}"));
            clicks(&whole, "0", &[]);
            let path = dir.path(&format!("gap.{ext}"));
            run(&["-i", &whole, "-map", "0", "-c", "copy", "-bsf:a", "noise=drop='between(pts*tb,2,4.5)'", &path]);
            let (slots, rate, start) = waveform(&dir, &path).await;
            let shift = picture_start(&path, start);
            let expected: Vec<f64> = CLICKS.iter().filter(|t| **t != 2.9).map(|t| t + shift).collect();
            assert_near(&onsets(&slots, rate), &expected, &path);
            assert_eq!(slots[((3.5 + shift) * rate) as usize], 0, "{ext}: nothing is drawn in the gap");
        }
    }

    #[tokio::test]
    async fn waits_while_paused_and_can_be_cancelled() {
        if !installed() {
            return;
        }
        let dir = Dir::new();
        let path = dir.path("a.mkv");
        clicks(&path, "0", &[]);
        let token = CancellationToken::new();
        let req = WaveRequest { path: path.clone(), ..request("", 8.0) };
        let cache = dir.0.join("cache");
        let job = load(Path::new("ffmpeg"), &cache, &req, token.clone(), || true, |_| {});
        let (res, ()) = tokio::join!(job, async {
            tokio::time::sleep(Duration::from_millis(600)).await;
            token.cancel();
        });
        assert_eq!(res.unwrap_err().code.as_deref(), Some("cancelled"));
        assert!(!cache.exists(), "nothing unfinished is kept");

        let missing = WaveRequest { stream: 9, ..req };
        let e = load(Path::new("ffmpeg"), &cache, &missing, CancellationToken::new(), || false, |_| {}).await.unwrap_err();
        assert!(e.details.is_some_and(|d| d.contains("matches no streams")));
    }
}
