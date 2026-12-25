//! Exact cuts: a segment starts and ends on the very frame that was picked. Only
//! the frames between a cut and the next place where copying is possible are
//! encoded again, with settings that match the source; the rest is copied bit for
//! bit. What cannot be done safely is refused with a reason, and every result is
//! compared with the source, so the caller can fall back to a cut at a keyframe.
//!
//! The video is put together here (`write_video`) and goes to ffmpeg through a
//! pipe, which adds the other streams from the source and writes the file.

mod cuts;
mod fmp4;
mod index;
mod mkv;
mod nal;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio_util::sync::CancellationToken;

use crate::error::{ApiError, ApiResult};
use crate::media::{probe_json, StreamKind};
use crate::plan::{self, fmt_time, s};
use crate::{paths, process};
use crate::tools::Tools;

use cuts::{Cuts, Frames};
pub use index::{Index, Library};
use nal::Header;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
}

/// One segment to cut exactly.
#[derive(Debug, Clone)]
pub struct Spec {
    pub input: String,
    /// Seconds from the start of the file.
    pub start: f64,
    pub end: f64,
    /// The kept streams with their kinds, in order.
    pub streams: Vec<(u32, StreamKind)>,
    /// Set for a part that will be joined with others.
    pub part: Option<Joined>,
}

#[derive(Debug, Clone, Copy)]
pub struct Joined {
    /// Another part follows, so audio may run on a little.
    pub followed: bool,
    pub timescale: Option<u32>,
}

/// Why a segment could not be cut exactly.
#[derive(Debug)]
pub enum Refused {
    /// In plain words, to follow "cut at a keyframe because …".
    Because(String),
    Cancelled,
}

type Try<T> = Result<T, Refused>;

fn no<T>(why: impl Into<String>) -> Try<T> {
    Err(Refused::Because(why.into()))
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Refused::Because(why)
    }
}

impl From<std::io::Error> for Refused {
    fn from(e: std::io::Error) -> Self {
        Refused::Because(e.to_string())
    }
}

impl From<ApiError> for Refused {
    fn from(e: ApiError) -> Self {
        if e.code.as_deref() == Some("cancelled") { Refused::Cancelled } else { Refused::Because(e.message) }
    }
}

fn ext_of(path: &str) -> String {
    paths::extension(Path::new(path))
}

const ODD_VIDEO: &str = "this video is put together in an unusual way";

// ------------------------------------------------------------------ source

/// What has to be known about a video to add matching frames.
#[derive(Debug, Clone)]
struct Source {
    codec: Codec,
    /// Index of the stream in the file.
    stream: u32,
    /// The file's own start in seconds.
    start_time: f64,
    length: f64,
    /// x264/x265 name of the profile.
    profile: &'static str,
    pix_fmt: String,
    level: i64,
    /// How many frames a decoder holds back to show them in order.
    reorder: i64,
    fps: String,
    width: u16,
    height: u16,
    tag: [u8; 4],
    pixel: Option<(u32, u32)>,
    /// Primaries, transfer and matrix by ffmpeg's names.
    colors: [Option<String>; 3],
    full_range: Option<bool>,
    matrix: Option<[i32; 9]>,
}

impl Source {
    fn rate(&self) -> f64 {
        crate::media::parse_rate(&self.fps).unwrap_or(25.0)
    }
}

/// Containers whose time stamps have been tested.
const CONTAINERS: [&str; 7] = ["mp4", "m4v", "mov", "mkv", "ts", "mts", "m2ts"];

fn text<'a>(v: &'a Value, name: &str) -> Option<&'a str> {
    v[name].as_str().filter(|t| !t.is_empty() && *t != "unknown" && *t != "reserved")
}

/// Check whether the source can be cut exactly at all.
fn read_source(json: &Value, spec: &Spec, output: &str) -> Try<Source> {
    let find = |i: u32| json["streams"].as_array().and_then(|l| l.iter().find(|s| s["index"].as_u64() == Some(i.into())));
    let kept: Vec<&(u32, StreamKind)> = spec.streams.iter().filter(|(_, k)| *k == StreamKind::Video).collect();
    let [(stream, _)] = kept[..] else {
        return no(if kept.is_empty() { "no video is kept" } else { "more than one video stream is kept" });
    };
    if spec.streams.iter().any(|(_, k)| *k == StreamKind::Attachment) {
        return no("attachments or cover art are kept");
    }
    let Some(v) = find(*stream) else { return no("the video stream was not found") };
    let first = json["streams"].as_array().and_then(|l| l.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1)));
    if first.is_none_or(|f| f["index"] != v["index"]) {
        return no("it is not the first video stream of the file");
    }
    let name = text(v, "codec_name").unwrap_or("this");
    let codec = match name {
        "h264" => Codec::H264,
        "hevc" => Codec::Hevc,
        _ => return no(format!("only H.264 and HEVC video can be cut exactly, not {}", name.to_uppercase())),
    };
    for ext in [ext_of(&spec.input), output.to_string()] {
        if !CONTAINERS.contains(&ext.as_str()) {
            return no(format!("exact cuts do not work with .{ext} files"));
        }
    }
    if text(v, "field_order").is_some_and(|f| f != "progressive") {
        return no("the video is interlaced");
    }
    let side = |name: &str| v["side_data_list"].as_array().and_then(|l| l.iter().find(|d| d["side_data_type"].as_str().is_some_and(|t| t.contains(name))));
    if matches!(text(v, "color_transfer"), Some("smpte2084" | "arib-std-b67")) || side("DOVI").is_some() || side("Mastering").is_some() {
        return no("the video is HDR");
    }
    let pix_fmt = text(v, "pix_fmt").unwrap_or_default().to_string();
    let profile = match (codec, text(v, "profile").unwrap_or_default()) {
        (Codec::H264, "Constrained Baseline" | "Baseline") => "baseline",
        (Codec::H264, "Main") => "main",
        (Codec::H264, "High") => "high",
        (Codec::H264, "High 10") => "high10",
        (Codec::H264, "High 4:2:2") => "high422",
        (Codec::H264, "High 4:4:4 Predictive") => "high444",
        (Codec::Hevc, "Main") => "main",
        (Codec::Hevc, "Main 10") if pix_fmt.contains("10") => "main10",
        _ => return no("the video uses a rare format profile"),
    };
    let size = |n: &str| v[n].as_u64().and_then(|n| u16::try_from(n).ok()).filter(|n| *n >= 16);
    let (Some(width), Some(height)) = (size("width"), size("height")) else { return no(ODD_VIDEO) };
    let tag = match (codec, text(v, "codec_tag_string")) {
        (Codec::H264, _) => *b"avc1",
        (Codec::Hevc, Some("hvc1")) => *b"hvc1",
        (Codec::Hevc, _) => *b"hev1",
    };
    let pixel = text(v, "sample_aspect_ratio").and_then(|r| r.split_once(':')).and_then(|(h, w)| Some((h.parse().ok()?, w.parse().ok()?)));
    let rate = |n: &str| text(v, n).filter(|r| crate::media::parse_rate(r).is_some_and(|f| f <= 400.0));
    let matrix = match side("Display Matrix") {
        None => None,
        Some(d) => Some(parse_matrix(d["displaymatrix"].as_str().unwrap_or_default()).ok_or(Refused::Because(ODD_VIDEO.into()))?),
    };
    Ok(Source {
        codec,
        stream: *stream,
        start_time: json["format"]["start_time"].as_str().and_then(|t| t.parse().ok()).unwrap_or(0.0),
        length: json["format"]["duration"].as_str().and_then(|t| t.parse().ok()).unwrap_or(f64::MAX),
        profile,
        pix_fmt,
        level: v["level"].as_i64().unwrap_or(0),
        reorder: v["has_b_frames"].as_i64().unwrap_or(0),
        fps: rate("avg_frame_rate").or(rate("r_frame_rate")).unwrap_or("25/1").to_string(),
        width,
        height,
        tag,
        pixel: pixel.filter(|(h, w)| *h > 0 && *w > 0 && h != w),
        colors: ["color_primaries", "color_transfer", "color_space"].map(|n| text(v, n).map(str::to_string)),
        full_range: text(v, "color_range").map(|r| r == "pc"),
        matrix,
    })
}

/// ffprobe prints the rotation as three lines of `00000000: 0 65536 0`.
fn parse_matrix(printed: &str) -> Option<[i32; 9]> {
    let numbers: Vec<i32> = printed
        .lines()
        .filter_map(|l| l.split_once(':'))
        .flat_map(|(_, row)| row.split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<_>>())
        .collect();
    numbers.try_into().ok()
}

/// Numbers of the `nclx` colour description; 2 means unknown.
fn color_numbers(src: &Source) -> Option<(u16, u16, u16, bool)> {
    let number = |name: &Option<String>, list: &[(&str, u16)]| name.as_deref().map(|n| list.iter().find(|(k, _)| *k == n).map_or(2, |(_, v)| *v));
    let p = number(&src.colors[0], &[("bt709", 1), ("bt470m", 4), ("bt470bg", 5), ("smpte170m", 6), ("smpte240m", 7), ("bt2020", 9), ("smpte432", 12)]);
    let t = number(&src.colors[1], &[("bt709", 1), ("gamma22", 4), ("gamma28", 5), ("smpte170m", 6), ("smpte240m", 7), ("iec61966-2-1", 13), ("bt2020-10", 14)]);
    let m = number(&src.colors[2], &[("gbr", 0), ("bt709", 1), ("bt470bg", 5), ("smpte170m", 6), ("smpte240m", 7), ("bt2020nc", 9)]);
    (p.is_some() || t.is_some() || m.is_some()).then(|| (p.unwrap_or(2), t.unwrap_or(2), m.unwrap_or(2), src.full_range == Some(true)))
}

// ------------------------------------------------------------------ frames

/// Kills the process when dropped; keeps its messages.
struct Pipe {
    child: Child,
    frames: mkv::Reader<ChildStdout>,
    log: tokio::task::JoinHandle<String>,
}

fn read_log(child: &mut Child) -> tokio::task::JoinHandle<String> {
    let stderr = child.stderr.take();
    tokio::spawn(async move {
        let mut text = Vec::new();
        if let Some(mut e) = stderr {
            // Keep the first part, but read on so that ffmpeg is never blocked.
            let _ = (&mut e).take(20_000).read_to_end(&mut text).await;
            let _ = tokio::io::copy(&mut e, &mut tokio::io::sink()).await;
        }
        String::from_utf8_lossy(&text).trim().to_string()
    })
}

fn open_pipe(tools: &Tools, args: &[String]) -> Try<Pipe> {
    let mut cmd = process::command(&tools.ffmpeg);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let log = read_log(&mut child);
    let Some(stdout) = child.stdout.take() else { return no("ffmpeg gave no output") };
    Ok(Pipe { child, frames: mkv::Reader::new(stdout), log })
}

fn quiet_args() -> Vec<String> {
    ["-hide_banner", "-nostdin", "-v", "error"].map(s).to_vec()
}

/// Ways to jump to packet `at`: to its own keyframe, then to earlier ones, in
/// case the container lands too late. Seconds from the start of the file.
fn seeks(index: &Index, src: &Source, at: i64) -> Vec<f64> {
    let mut keys: Vec<i64> = index.packets.iter().filter(|p| p.key).filter_map(|p| p.pts).filter(|t| *t <= at).collect();
    keys.sort_unstable();
    let mut out: Vec<f64> = [0, 1, 3].iter().filter_map(|back| keys.len().checked_sub(1 + back)).map(|i| (index.seconds(keys[i]) - src.start_time).max(0.0)).collect();
    out.push(0.0);
    out.dedup();
    out
}

/// Frames as they are in the source, from one packet on.
struct Copied {
    pipe: Pipe,
    /// Position of the packet that comes next.
    at: usize,
    ahead: Option<mkv::Frame>,
}

impl Copied {
    async fn open(tools: &Tools, src: &Source, index: &Index, input: &str, from: usize) -> Try<Self> {
        let Some(pts) = index.packets[from].pts else { return no(ODD_VIDEO) };
        for seek in seeks(index, src, pts) {
            let mut args = quiet_args();
            args.extend(["-copyts", "-ss", &fmt_time(seek), "-i", input, "-map", &format!("0:{}", src.stream)].map(s));
            // Matroska has no decoding times. ffmpeg's guesses can come out later
            // than the time a frame is shown at, which it would then change.
            args.extend(["-bsf:v", "setts=pts=PTS:dts=N-1000000000"].map(s));
            args.extend(["-c", "copy", "-avoid_negative_ts", "disabled", "-f", "matroska", "pipe:1"].map(s));
            let mut pipe = open_pipe(tools, &args)?;
            let Some(first) = pipe.frames.next().await? else { continue };
            // Which packet is it? Times have to agree to the millisecond.
            let near = |i: &usize| index.packets[*i].pts.is_some_and(|t| (index.ms(t) - first.ms).abs() <= 1);
            let Some(at) = (0..=from).rev().filter(|i| index.packets[*i].key).find(near) else { continue };
            let mut copied = Copied { pipe, at, ahead: Some(first) };
            while copied.at < from {
                if copied.next(index).await?.is_none() {
                    return no(ODD_VIDEO);
                }
            }
            return Ok(copied);
        }
        no("this position in the file cannot be reached")
    }

    /// The next frame, checked against the index.
    async fn next(&mut self, index: &Index) -> Try<Option<Vec<u8>>> {
        let frame = match self.ahead.take() {
            Some(f) => f,
            None => match self.pipe.frames.next().await? {
                Some(f) => f,
                None => return Ok(None),
            },
        };
        let expected = index.packets.get(self.at).and_then(|p| p.pts).map(|t| index.ms(t));
        if expected.is_none_or(|ms| (ms - frame.ms).abs() > 1) {
            return no(ODD_VIDEO);
        }
        self.at += 1;
        Ok(Some(frame.data))
    }

    async fn header(&mut self, codec: Codec) -> Try<Header> {
        Ok(Header::read(codec, &self.pipe.frames.private)?)
    }
}

/// Frames encoded to go with the source, with their parameter sets.
#[derive(Default)]
struct Encoded {
    /// In decoding order, each with its place in the order they are shown.
    frames: Vec<(usize, Vec<u8>)>,
    sets: Vec<Vec<u8>>,
}

/// Encodes the frames shown in `range`. They get times that count them. B-frames are
/// used as in the source: programs that read Matroska guess decoding times from what
/// the first frames say about it.
fn encode_args(src: &Source, input: &str, seek: f64, range: (i64, i64), number: u8, header: &Header) -> Vec<String> {
    let mut args = quiet_args();
    args.extend(["-noautorotate", "-copyts", "-ss", &fmt_time(seek), "-noaccurate_seek", "-i", input, "-map", &format!("0:{}", src.stream)].map(s));
    let (rate, per) = src.fps.split_once('/').unwrap_or((&src.fps, "1"));
    let mut filter = format!("trim=start_pts={}:end_pts={},settb={per}/{rate},setpts=N", range.0, range.1 + 1);
    let mut tags = Vec::new();
    for (value, option) in src.colors.iter().zip(["color_primaries", "color_trc", "colorspace"]) {
        if let Some(v) = value {
            tags.push(format!("{option}={v}"));
        }
    }
    if let Some(full) = src.full_range {
        tags.push(format!("range={}", if full { "pc" } else { "tv" }));
    }
    if !tags.is_empty() {
        filter.push_str(&format!(",setparams={}", tags.join(":")));
    }
    args.extend(["-vf", &filter, "-fps_mode", "passthrough", "-pix_fmt", &src.pix_fmt, "-profile:v", src.profile].map(s));
    let b_frames = match src.reorder {
        0 => "bframes=0",
        1 => "bframes=2:b-pyramid=0",
        _ => "bframes=3:b-pyramid=1",
    };
    match src.codec {
        Codec::H264 => {
            let level = header.h264_level();
            let level = if (10..=62).contains(&level) { format!(":level={level}") } else { String::new() };
            args.extend(["-c:v", "libx264", "-preset", "medium", "-crf", "14", "-g", "9999"].map(s));
            args.extend([s("-x264-params"), format!("{b_frames}:scenecut=0:open-gop=0:sps-id={number}{level}")]);
        }
        Codec::Hevc => {
            // ffprobe gives 93 for level 3.1, x265 wants 31.
            let level = if (30..=186).contains(&src.level) { format!(":level-idc={}", src.level / 3) } else { String::new() };
            args.extend(["-c:v", "libx265", "-preset", "medium", "-crf", "15", "-g", "9999"].map(s));
            args.extend([s("-x265-params"), format!("{b_frames}:scenecut=0:keyint=9999:min-keyint=9999:open-gop=0:info=0:log-level=error{level}")]);
        }
    }
    args.extend(["-an", "-sn", "-dn", "-map_metadata", "-1", "-f", "matroska", "pipe:1"].map(s));
    args
}

async fn encode(tools: &Tools, src: &Source, index: &Index, input: &str, shown: &[i64], number: u8, header: &Header) -> Try<Encoded> {
    let (Some(first), Some(last)) = (shown.first(), shown.last()) else { return Ok(Encoded::default()) };
    let mut problem = String::new();
    for seek in seeks(index, src, *first) {
        let mut pipe = open_pipe(tools, &encode_args(src, input, seek, (*first, *last), number, header))?;
        let mut frames = Vec::with_capacity(shown.len());
        while let Some(f) = pipe.frames.next().await? {
            frames.push(f);
            if frames.len() > shown.len() {
                break;
            }
        }
        if frames.len() != shown.len() {
            let _ = pipe.child.start_kill();
            problem = pipe.log.await.unwrap_or_default();
            continue;
        }
        let own = Header::read(src.codec, &pipe.frames.private)?;
        let hevc = src.codec == Codec::Hevc;
        let change = |nal: &[u8]| if hevc { nal::renumber_hevc(nal, number) } else { Ok(nal.to_vec()) };
        let mut out = Encoded::default();
        for nal in own.sets.iter().filter(|n| !hevc || (32..=34).contains(&nal::kind(src.codec, n))) {
            out.sets.push(change(nal)?);
        }
        for (i, f) in frames.iter().enumerate() {
            let nals = nal::split(&f.data, own.length_size)?;
            if i == 0 && !nal::can_start(src.codec, &nals) {
                return no("the encoder did not start with a keyframe");
            }
            let pictures = nals.into_iter().filter(|n| nal::is_picture(src.codec, n)).map(change).collect::<Result<Vec<_>, _>>()?;
            out.frames.push(((f.ms as f64 * src.rate() / 1000.0).round() as usize, nal::join(&pictures)));
        }
        let mut numbers: Vec<usize> = out.frames.iter().map(|f| f.0).collect();
        numbers.sort_unstable();
        if numbers.iter().enumerate().any(|(i, n)| i != *n) {
            return no("the encoder lost the order of the frames");
        }
        return Ok(out);
    }
    let line = problem.lines().last().unwrap_or_default();
    no(if line.is_empty() { "the frames at the cut could not be read".into() } else { format!("the frames at the cut could not be encoded ({line})") })
}

// ---------------------------------------------------------------- analysis

/// Everything decided before the export.
pub struct Analysis {
    src: Source,
    index: Arc<Index>,
    header: Header,
    number: u8,
    frames: Frames,
    cuts: Cuts,
}

impl Analysis {
    /// Seconds that are encoded again.
    pub fn encoded(&self) -> f64 {
        let f = &self.frames;
        let end = |i: usize| f.shown.get(i).copied().unwrap_or(f.shown[f.shown.len() - 1] + f.last);
        let n = f.shown.len();
        self.index.seconds(end(self.cuts.head) - f.shown[0] + end(n) - end(n - self.cuts.tail))
    }

    async fn encode(&self, tools: &Tools, spec: &Spec, shown: &[i64]) -> Try<Encoded> {
        encode(tools, &self.src, &self.index, &spec.input, shown, self.number, &self.header).await
    }

    fn copied(&self) -> impl Iterator<Item = usize> + '_ {
        let (from, to) = self.cuts.copy.unwrap_or((0, 0));
        let start = self.index.packets.get(from).and_then(|p| p.pts);
        (from..to).filter(move |i| self.index.packets[*i].pts >= start)
    }

    /// Seconds from the start of the file to time zero of the result.
    fn origin(&self, spec: &Spec) -> f64 {
        let first = self.index.seconds(self.frames.shown[0]) - self.src.start_time;
        // Without a frame at the start, the video begins later than the audio.
        if first <= spec.start + 0.001 { first } else { spec.start }
    }

    /// Where the other streams end.
    fn end(&self, spec: &Spec) -> f64 {
        self.frames.next.map_or(spec.end, |t| self.index.seconds(t) - self.src.start_time)
    }
}

/// Whether, and how, the segment can be cut exactly into a file of type `output`.
pub async fn analyse(tools: &Tools, library: &Library, spec: &Spec, output: &str, cancel: &CancellationToken) -> Try<Analysis> {
    if !tools.drops_packets {
        return no("the installed ffmpeg is too old");
    }
    let src = read_source(&probe_json(&tools.ffprobe, &spec.input).await?, spec, output)?;
    let formats = match src.codec {
        Codec::H264 => &tools.encoders.h264,
        Codec::Hevc => &tools.encoders.hevc,
    };
    if !formats.contains(&src.pix_fmt) {
        return no("the installed ffmpeg has no matching encoder for this video");
    }
    let index = library.get(&tools.ffprobe, &spec.input, cancel).await?;
    // Up to the end of the file means all of its frames, however long it says it is.
    let end = if spec.end + 0.002 >= src.length { f64::MAX } else { spec.end };
    let frames = cuts::frames(&index, spec.start + src.start_time, end + src.start_time).map_err(|why| Refused::Because(why.into()))?;

    // The first keyframe from the start on that copying can begin at. H.264 can
    // have keyframes that still need the frames before them.
    let (first, last) = (frames.shown[0], frames.shown[frames.shown.len() - 1]);
    let candidate = (0..index.packets.len()).find(|i| {
        let p = index.packets[*i];
        p.key && !p.hidden && p.pts.is_some_and(|t| t >= first)
    });
    let within = |t: i64| t <= last && index.seconds(t - first) <= cuts::LONGEST;
    let probe_at = candidate.filter(|i| index.packets[*i].pts.is_some_and(within));
    let any = match probe_at.or_else(|| (0..index.packets.len()).rfind(|i| index.packets[*i].key && index.packets[*i].pts.is_some_and(|t| t <= first))) {
        Some(i) => i,
        None => return no(ODD_VIDEO),
    };
    let mut stream = Copied::open(tools, &src, &index, &spec.input, any).await?;
    let header = stream.header(src.codec).await?;
    let mut from = None;
    if probe_at.is_some() {
        loop {
            if cancel.is_cancelled() {
                return Err(Refused::Cancelled);
            }
            let at = stream.at;
            let Some(p) = index.packets.get(at) else { break };
            if p.key && !p.pts.is_some_and(within) {
                break;
            }
            let Some(data) = stream.next(&index).await? else { break };
            if p.key && nal::can_start(src.codec, &nal::split(&data, header.length_size)?) {
                from = Some(at);
                break;
            }
        }
    }
    let cuts = cuts::cuts(&index, &frames, from);
    let number = nal::free_number(src.codec, &header)?;
    let a = Analysis { src, index, header, number, frames, cuts };
    if a.encoded() > cuts::LONGEST * if a.cuts.copy.is_some() { 2.0 } else { 1.0 } {
        return no("the video has too few keyframes where a copy can start");
    }
    Ok(a)
}

// ------------------------------------------------------------------ export

/// Times of the output's frames in decoding order: `(pts, dts, duration)`, all
/// counted from a common start before which nothing is decoded.
fn schedule(a: &Analysis, head: &Encoded, tail: &Encoded) -> Vec<(u64, u64, u32)> {
    let shown = &a.frames.shown;
    let n = shown.len();
    let pts = |i: usize| a.index.packets[i].pts.unwrap_or_default();
    let order: Vec<i64> = {
        let encoded = |e: &Encoded, from: usize| e.frames.iter().map(|f| shown[from + f.0]).collect::<Vec<_>>();
        encoded(head, 0).into_iter().chain(a.copied().map(pts)).chain(encoded(tail, n - a.cuts.tail)).collect()
    };
    let depth = cuts::reorder(shown, &order);
    // Decoding runs `depth` frames ahead of showing; before the first frame, at
    // the pace of the first two.
    let pace = shown.get(1).map_or(a.frames.last, |t| t - shown[0]).max(1);
    let decode = |i: usize| match i.checked_sub(depth) {
        Some(i) if i < n => shown[i],
        Some(_) => shown[n - 1] + a.frames.last,
        None => shown[0] - pace * (depth - i) as i64,
    };
    let zero = decode(0);
    let end = |i: usize| if i + 1 < n { decode(i + 1) } else { decode(i) + a.frames.last };
    order.iter().enumerate().map(|(i, t)| ((t - zero) as u64, (decode(i) - zero) as u64, (end(i) - decode(i)) as u32)).collect()
}

/// Write the whole video to ffmpeg. A transport `stream` has no header: there every
/// keyframe brings its parameter sets, since ffmpeg adds them at some only.
async fn write_video(tools: &Tools, spec: &Spec, a: &Analysis, head: Encoded, tail: Encoded, mut to: ChildStdin, stream: bool) -> Try<()> {
    let codec = a.src.codec;
    let times = schedule(a, &head, &tail);
    // Units of the source, as whole numbers per second.
    let (num, den) = a.index.base;
    let scale = u32::try_from(den).map_err(|_| Refused::Because(ODD_VIDEO.into()))?;
    let sets = &if head.sets.is_empty() { tail.sets } else { head.sets };
    let track = fmp4::Track {
        tag: a.src.tag,
        header: a.header.with(codec, sets),
        width: a.src.width,
        height: a.src.height,
        timescale: scale,
        pixel: a.src.pixel,
        color: color_numbers(&a.src),
        matrix: a.src.matrix,
    };
    to.write_all(&fmp4::start(&track)).await?;

    
    let mut copied = match a.cuts.copy {
        Some((from, _)) => Some(Copied::open(tools, &a.src, &a.index, &spec.input, from).await?),
        None => None,
    };
    let positions: Vec<usize> = a.copied().collect();
    let (heads, copies) = (head.frames.len(), positions.len());
    let (mut head, mut tail) = (head.frames.into_iter(), tail.frames.into_iter());
    let mut waiting: Vec<fmp4::Sample> = Vec::new();
    let (mut size, mut number) = (0, 0);
    for (i, (pts, dts, duration)) in times.iter().copied().enumerate() {
        let (data, key) = if i < heads {
            (head.next().map(|f| f.1), i == 0)
        } else if i < heads + copies {
            let Some(c) = copied.as_mut() else { return no(ODD_VIDEO) };
            let at = positions[i - heads];
            let mut data = None;
            // Frames that are shown before the first copied one are passed over.
            while c.at <= at {
                data = c.next(&a.index).await?;
                if data.is_none() {
                    break;
                }
            }
            let Some(frame) = data else { return no(ODD_VIDEO) };
            let first = i == heads;
            let frame = if a.header.length_size == 4 && !(first && codec == Codec::Hevc) {
                frame
            } else {
                let mut nals: Vec<Vec<u8>> = nal::split(&frame, a.header.length_size)?.iter().map(|n| n.to_vec()).collect();
                if first && codec == Codec::Hevc {
                    nals.iter_mut().for_each(|n| nal::mark_splice(n));
                }
                nal::join(&nals)
            };
            (Some(frame), a.index.packets[at].key)
        } else {
            (tail.next().map(|f| f.1), i == heads + copies)
        };
        let Some(mut data) = data else { return no(ODD_VIDEO) };
        if stream && key {
            let own = (heads..heads + copies).contains(&i);
            let has = nal::split(&data, 4)?.iter().any(|n| nal::is_sequence_set(codec, n));
            if !has {
                data.splice(..0, nal::join(if own { &a.header.sets } else { sets }));
            }
        }
        size += data.len();
        let n = num as u64;
        waiting.push(fmp4::Sample { data, key, dts: dts * n, duration: duration * num as u32, delay: ((pts - dts) * n) as u32 });
        if size > 4 << 20 || waiting.len() >= 100 || i + 1 == times.len() {
            number += 1;
            to.write_all(&fmp4::fragment(number, &waiting)).await?;
            waiting.clear();
            size = 0;
        }
    }
    to.shutdown().await?;
    Ok(())
}

/// The ffmpeg command that adds the other streams and writes `out`.
fn mux_args(spec: &Spec, a: &Analysis, out: &str) -> Vec<String> {
    let origin = a.origin(spec);
    let delay = a.index.seconds(a.frames.shown[0]) - a.src.start_time - origin;
    let mut args = ["-hide_banner", "-y"].map(s).to_vec();
    if delay > 0.0 {
        args.extend([s("-itsoffset"), fmt_time(delay)]);
    }
    args.extend(["-f", "mp4", "-i", "pipe:0"].map(s));
    let others = spec.streams.len() > 1;
    let run_on = spec.part.is_some_and(|p| p.followed);
    if others {
        let end = a.end(spec) + if run_on { 0.5 } else { 0.0 };
        // Even seeking to zero can lose the first audio packet.
        if origin > 0.0 {
            args.extend([s("-ss"), fmt_time(origin)]);
        }
        args.extend(["-to", &fmt_time(end), "-i", &spec.input].map(s));
    }
    for (index, kind) in &spec.streams {
        args.extend([s("-map"), if *kind == StreamKind::Video { s("0:v:0") } else { format!("1:{index}") }]);
    }
    if others {
        let meta = |a: &str, b: String| [s(a), b];
        args.extend(meta("-map_metadata", s("1")));
        args.extend(meta("-map_chapters", s("1")));
        args.extend(meta("-map_metadata:s:v:0", format!("1:s:{}", a.src.stream)));
    }
    args.extend(["-c", "copy"].map(s));
    if others {
        let length = fmt_time(a.end(spec) - origin);
        let late = |on: bool| if on { format!("+gte(pts,{length}/tb)") } else { String::new() };
        // A packet belongs to the segment if most of it does.
        args.extend([s("-bsf:a"), format!("noise=drop='lt(pts+duration/2,0){}'", late(!run_on))]);
        // Subtitles that are already up at the start begin with it.
        args.extend([
            s("-bsf:s"),
            format!("noise=drop='lte(pts+duration,0){}',setts=duration='DURATION+min(PTS,0)':pts='max(PTS,0)':dts='max(DTS,0)'", late(true)),
        ]);
        args.extend([s("-bsf:d"), format!("noise=drop='lt(pts,0){}'", late(true))]);
    }
    if let Some(part) = spec.part {
        args.extend(["-avoid_negative_ts", "make_zero"].map(s));
        if let Some(t) = part.timescale.filter(|_| plan::is_mp4(&ext_of(out))) {
            args.extend([s("-video_track_timescale"), t.to_string()]);
        }
    } else {
        args.extend(plan::muxer_args(&ext_of(out)));
    }
    args.push(s(out));
    args
}

/// The commands of an exact cut, for display.
pub fn commands(spec: &Spec, a: &Analysis, out: &str) -> Vec<Vec<String>> {
    let shown = &a.frames.shown;
    let mut list = Vec::new();
    for part in [&shown[..a.cuts.head], &shown[shown.len() - a.cuts.tail..]] {
        if let (Some(first), Some(last)) = (part.first(), part.last()) {
            let seek = seeks(&a.index, &a.src, *first).first().copied().unwrap_or(0.0);
            list.push(encode_args(&a.src, &spec.input, seek, (*first, *last), a.number, &a.header));
        }
    }
    list.push(mux_args(spec, a, out));
    list
}

/// Cut the segment into `out` and check the result. Returns the time stamp at which
/// its last frame ends. `progress` gets 0 to 1. On refusal `out` may be left incomplete.
pub async fn export(tools: &Tools, spec: &Spec, a: &Analysis, out: &str, cancel: &CancellationToken, progress: impl Fn(f64)) -> Try<f64> {
    tokio::select! {
        _ = cancel.cancelled() => Err(Refused::Cancelled),
        r = export_all(tools, spec, a, out, &progress) => r,
    }
}

async fn export_all(tools: &Tools, spec: &Spec, a: &Analysis, out: &str, progress: &impl Fn(f64)) -> Try<f64> {
    let shown = &a.frames.shown;
    let n = shown.len();
    let mut head = a.encode(tools, spec, &shown[..a.cuts.head]).await?;
    progress(if a.cuts.copy.is_none() { 0.6 } else { 0.1 });
    let tail = a.encode(tools, spec, &shown[n - a.cuts.tail..]).await?;
    let ready = if a.cuts.copy.is_none() { 0.6 } else { 0.2 };
    progress(ready);
    if spec.part.is_some() && head.sets.is_empty() && tail.sets.is_empty() {
        // All parts of a file need the same header, so also parts without cuts
        // between keyframes get the encoder's parameter sets.
        head.sets = a.encode(tools, spec, &shown[..1]).await?.sets;
    }

    let mut args = ["-loglevel", "error", "-progress", "pipe:1", "-nostats"].map(s).to_vec();
    args.extend(mux_args(spec, a, out));
    let mut cmd = process::command(&tools.ffmpeg);
    cmd.args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let log = read_log(&mut child);
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return no("ffmpeg could not be started") };
    let length = a.index.seconds(shown[n - 1] - shown[0]).max(0.001);
    let watch = async {
        use tokio::io::AsyncBufReadExt;
        let mut lines = tokio::io::BufReader::new(stdout).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            if let Some(t) = crate::jobs::parse_progress_time(&l) {
                progress(ready + (t / length).clamp(0.0, 1.0) * (0.9 - ready));
            }
        }
    };
    let stream = ["ts", "mts", "m2ts"].contains(&ext_of(out).as_str());
    let (written, ()) = tokio::join!(write_video(tools, spec, a, head, tail, stdin, stream), watch);
    let status = child.wait().await?;
    let log = log.await.unwrap_or_default();
    if !status.success() {
        return no(format!("the file could not be written ({})", log.lines().last().unwrap_or("ffmpeg stopped")));
    }
    written?;
    progress(0.9);
    check(tools, spec, a, out).await
}

// ------------------------------------------------------------------- check

/// Small grey pictures of the frames from `first` to `last`, and whether ffmpeg
/// complained while decoding.
struct Look {
    pictures: Vec<[u8; LOOK]>,
    complaints: bool,
}

const LOOK: usize = 48 * 27;

async fn look(tools: &Tools, file: &str, stream: u32, seek: f64, first: i64, last: i64) -> Try<Look> {
    let mut args = quiet_args();
    args.extend(["-noautorotate", "-copyts", "-ss", &fmt_time(seek), "-noaccurate_seek", "-i", file, "-map", &format!("0:{stream}")].map(s));
    args.extend([s("-vf"), format!("trim=start_pts={first}:end_pts={},settb=1/100,setpts=N,scale=48:27:flags=area,format=gray", last + 1)]);
    args.extend(["-fps_mode", "passthrough", "-enc_time_base", "1/100", "-f", "rawvideo", "pipe:1"].map(s));
    let mut cmd = process::command(&tools.ffmpeg);
    cmd.args(&args).stdout(Stdio::piped()).stderr(Stdio::piped());
    let out = cmd.output().await?;
    let pictures = out.stdout.as_chunks::<LOOK>().0.to_vec();
    Ok(Look { pictures, complaints: !out.stderr.trim_ascii().is_empty() })
}

/// Look at the frames shown at `times`, all of which must be there.
async fn look_at(tools: &Tools, file: &str, src: &Source, index: &Index, times: &[i64]) -> Try<Look> {
    let (Some(first), Some(last)) = (times.first(), times.last()) else { return no("the result is empty") };
    let mut seen = Look { pictures: vec![], complaints: false };
    for seek in seeks(index, src, *first) {
        seen = look(tools, file, src.stream, seek, *first, *last).await?;
        // Transport streams start anywhere after a jump, and the decoder complains
        // until it finds a keyframe.
        if seen.pictures.len() == times.len() && !seen.complaints {
            break;
        }
    }
    Ok(seen)
}

/// `check` says which comparison failed, for tests.
fn mismatch<T>(check: u32) -> Try<T> {
    if cfg!(test) {
        eprintln!("mismatch {check}");
    }
    no("the finished file did not match the original")
}

fn alike(a: &Look, b: &Look, encoded: impl Fn(usize) -> bool) -> bool {
    a.pictures.len() == b.pictures.len()
        && (!b.complaints || a.complaints)
        && a.pictures.iter().zip(&b.pictures).enumerate().all(|(i, (a, b))| {
            let difference: u32 = a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
            difference as f64 / LOOK as f64 <= if encoded(i) { 4.0 } else { 0.5 }
        })
}

/// Shown times of a finished file, which must be complete and in order.
fn result_times(index: &Index, stored: bool) -> Try<Vec<i64>> {
    let mut times: Vec<i64> = index.packets.iter().filter(|p| !p.hidden).filter_map(|p| p.pts).collect();
    // Matroska does not store decoding times; ffprobe's guesses can be wrong.
    let ordered = !stored || index.packets.windows(2).all(|w| w[0].dts.is_none() || w[1].dts.is_none() || w[0].dts < w[1].dts);
    if times.len() != index.packets.len() || !ordered || !index.packets.first().is_some_and(|p| p.key) {
        return mismatch(1);
    }
    times.sort_unstable();
    Ok(times)
}

/// The same distances between the frames, to a rounding error of the container.
fn same_times(a: &Index, at: &[i64], b: &Index, bt: &[i64]) -> bool {
    at.len() == bt.len()
        && at.iter().zip(bt).all(|(x, y)| (a.seconds(x - at[0]) - b.seconds(y - bt[0])).abs() < 0.0012)
}

/// Compare the result with the source: the number and times of all frames, the
/// pictures around the joins, and where the audio starts.
async fn check(tools: &Tools, spec: &Spec, a: &Analysis, out: &str) -> Try<f64> {
    let json = probe_json(&tools.ffprobe, out).await?;
    let result = Index::read(&tools.ffprobe, out, "V:0", &CancellationToken::new()).await?;
    let times = result_times(&result, ext_of(out) != "mkv")?;
    let shown = &a.frames.shown;
    if !same_times(&a.index, shown, &result, &times) {
        return mismatch(2);
    }
    let position = |kind| spec.streams.iter().position(|(_, k)| *k == kind).map(|i| i as u32);
    let start_time = json["format"]["start_time"].as_str().and_then(|t| t.parse().ok()).unwrap_or(0.0);
    let written = Source { stream: position(StreamKind::Video).unwrap_or(0), start_time, ..a.src.clone() };

    let n = shown.len();
    let encoded = |i: usize| i < a.cuts.head || i >= n - a.cuts.tail;
    // Copied frames after each join are looked at too: they show whether the
    // decoder has found its way back.
    const AFTER: usize = 60;
    let head_end = (a.cuts.head + AFTER).min(n);
    let tail_start = (n - a.cuts.tail).saturating_sub(AFTER);
    let windows = if tail_start <= head_end { vec![(0, n)] } else { vec![(0, head_end), (tail_start, n)] };
    for (from, to) in windows {
        let original = look_at(tools, &spec.input, &a.src, &a.index, &shown[from..to]).await?;
        let copy = look_at(tools, out, &written, &result, &times[from..to]).await?;
        if original.pictures.len() != to - from || !alike(&original, &copy, |i| encoded(i + from)) {
            return mismatch(3);
        }
    }

    // Audio and picture must start with the same distance as in the source.
    let audio = spec.streams.iter().find(|(_, k)| *k == StreamKind::Audio);
    if let (Some((stream, _)), Some(own)) = (audio, position(StreamKind::Audio)) {
        let video = a.index.seconds(shown[0]);
        let zero = a.origin(spec) + a.src.start_time;
        let first = result.seconds(times[0]);
        let found = first_audio(tools, out, own, f64::MIN, 0.0).await?;
        // Whether a packet counts can hang on rounding.
        let mut close = false;
        for slack in [0.0, -0.002, 0.002] {
            let expected = first_audio(tools, &spec.input, *stream, zero + slack, zero - a.src.start_time).await?;
            close |= match (found, expected) {
                (Some(f), Some(e)) => ((f - first) - (e - video)).abs() <= 0.012,
                (None, None) => true,
                // The source's audio can end before the segment starts or begin after it.
                (None, Some(e)) => e - a.src.start_time >= a.end(spec),
                (Some(_), None) => false,
            };
            if close {
                break;
            }
        }
        if !close {
            return no("audio and picture of the finished file did not match");
        }
    }
    Ok(result.seconds(times[n - 1]) + a.index.seconds(a.frames.last))
}

/// Time of the first audio packet of which most is at or after `zero`, looking for
/// it from `seek` seconds into the file.
async fn first_audio(tools: &Tools, file: &str, stream: u32, zero: f64, seek: f64) -> Try<Option<f64>> {
    let from = (seek - 1.0).max(0.0);
    let mut cmd = process::command(&tools.ffprobe);
    cmd.args(["-v", "error", "-select_streams", &stream.to_string(), "-read_intervals"]);
    // A plus sign counts from the start of the file.
    cmd.arg(if from > 0.0 { format!("+{}%+6", fmt_time(from)) } else { s("%+5") });
    cmd.args(["-show_entries", "packet=pts_time,duration_time", "-of", "csv=p=0", "--", file]);
    let out = cmd.output().await?;
    let times = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut f = l.split(',').map(|n| n.trim().parse::<f64>());
            let pts = f.next()?.ok()?;
            Some((pts, f.next().and_then(Result::ok).unwrap_or(0.0)))
        })
        .filter(|(pts, duration)| pts + duration / 2.0 >= zero)
        .map(|(pts, _)| pts)
        .fold(f64::INFINITY, f64::min);
    Ok(times.is_finite().then_some(times))
}

/// Check a file that was joined from exact `parts`: nothing missing, nothing twice,
/// and every join decodes to the pictures of the parts.
pub async fn check_joined(tools: &Tools, parts: &[String], out: &str, cancel: &CancellationToken) -> Try<()> {
    const AROUND: usize = 40;
    let source = |json: &Value| -> Try<Source> {
        let list = json["streams"].as_array();
        let v = list.and_then(|l| l.iter().find(|s| s["codec_type"] == "video"));
        let Some(stream) = v.and_then(|v| v["index"].as_u64()) else { return mismatch(5) };
        let start_time = json["format"]["start_time"].as_str().and_then(|t| t.parse().ok()).unwrap_or(0.0);
        Ok(Source {
            codec: Codec::H264,
            stream: stream as u32,
            start_time,
            length: 0.0,
            profile: "",
            pix_fmt: String::new(),
            level: 0,
            reorder: 0,
            fps: String::new(),
            width: 0,
            height: 0,
            tag: [0; 4],
            pixel: None,
            colors: [None, None, None],
            full_range: None,
            matrix: None,
        })
    };
    let result = Index::read(&tools.ffprobe, out, "V:0", cancel).await?;
    let times = result_times(&result, ext_of(out) != "mkv")?;
    let result_source = source(&probe_json(&tools.ffprobe, out).await?)?;
    let mut at = 0;
    for part in parts {
        if cancel.is_cancelled() {
            return Err(Refused::Cancelled);
        }
        let index = Index::read(&tools.ffprobe, part, "V:0", cancel).await?;
        let own = result_times(&index, ext_of(part) != "mkv")?;
        let Some(here) = times.get(at..at + own.len()) else { return mismatch(6) };
        // Millisecond containers round twice.
        let fits = own.iter().zip(here).all(|(x, y)| (index.seconds(x - own[0]) - result.seconds(y - here[0])).abs() < 0.0022);
        // The next part follows after one frame, no more and no less.
        let gap = |a: i64, b: i64| result.seconds(b - a);
        let usual = here.windows(2).map(|w| gap(w[0], w[1])).fold(0.0, f64::max);
        let shortest = here.windows(2).map(|w| gap(w[0], w[1])).fold(f64::MAX, f64::min);
        let joined = at == 0 || here.len() < 2 || (shortest * 0.6 - 0.001..=usual * 1.6 + 0.002).contains(&gap(times[at - 1], times[at]));
        if !fits || !joined {
            return mismatch(7);
        }
        let part_source = source(&probe_json(&tools.ffprobe, part).await?)?;
        let n = own.len();
        let windows = if n <= 2 * AROUND { vec![(0, n)] } else { vec![(0, AROUND), (n - AROUND, n)] };
        for (from, to) in windows {
            let a = look_at(tools, part, &part_source, &index, &own[from..to]).await?;
            let b = look_at(tools, out, &result_source, &result, &here[from..to]).await?;
            if a.pictures.len() != to - from || !alike(&a, &b, |_| false) {
                return mismatch(8);
            }
        }
        at += n;
    }
    if at != times.len() { mismatch(9) } else { Ok(()) }
}

// ----------------------------------------------------------------- preview

#[derive(Debug, Clone, Deserialize)]
pub struct CheckRequest {
    pub input: String,
    pub streams: Vec<u32>,
    pub kinds: Vec<StreamKind>,
    pub segments: Vec<(f64, f64)>,
    /// Extension of the output; empty for that of the input.
    pub container: String,
}

/// What an export will do with a segment.
#[derive(Debug, Clone, Serialize)]
pub struct Verdict {
    /// `None` if the cut will be exact, otherwise why not.
    pub reason: Option<String>,
    /// Seconds that will be encoded again.
    pub encoded: f64,
}

pub async fn verdicts(tools: &Tools, library: &Library, r: &CheckRequest, cancel: &CancellationToken) -> ApiResult<Vec<Verdict>> {
    let output = plan::normalize_ext(Some(&r.container), Path::new(&r.input));
    let mut out: Vec<Verdict> = Vec::new();
    for (start, end) in &r.segments {
        let streams = r.streams.iter().copied().zip(r.kinds.iter().copied()).collect();
        let spec = Spec { input: r.input.clone(), start: *start, end: *end, streams, part: None };
        out.push(match analyse(tools, library, &spec, &output, cancel).await {
            Ok(a) => Verdict { reason: None, encoded: a.encoded() },
            Err(Refused::Because(why)) => Verdict { reason: Some(why), encoded: 0.0 },
            Err(Refused::Cancelled) => return Err(ApiError::with_code("cancelled", "cancelled")),
        });
    }
    Ok(out)
}
