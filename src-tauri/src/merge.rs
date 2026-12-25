//! Planning a merge: whole files or parts of them, from different sources, into
//! one output. Either losslessly, or converted to one common format when the
//! clips do not match.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::media::{StreamKind, StreamTrack};
use crate::exact;
use crate::paths;
use crate::rotate;
use crate::plan::{self, base_args, concat_step, fmt_time, is_mp4, part_step, path_str, s, Cut, Engine, Join, Part, Plan, Step, VideoOrder};

#[derive(Debug, Clone, Deserialize)]
pub struct MergeClip {
    pub path: String,
    /// The part to use in seconds; without it, the whole file.
    #[serde(default)]
    pub range: Option<(f64, f64)>,
    /// The keyframe a lossless copy of the range starts at, if known.
    #[serde(default)]
    pub key: Option<f64>,
    /// Length of the whole file.
    pub duration: f64,
    pub streams: Vec<StreamTrack>,
    /// Degrees to turn the picture clockwise.
    #[serde(default)]
    pub rotate: u32,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    High,
    Balanced,
    Small,
}

impl Quality {
    fn crf(self) -> &'static str {
        match self {
            Quality::High => "17",
            Quality::Balanced => "21",
            Quality::Small => "26",
        }
    }
}

/// The common format clips are converted to.
#[derive(Debug, Clone, Deserialize)]
pub struct ConvertOptions {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub quality: Quality,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MergeRequest {
    pub clips: Vec<MergeClip>,
    pub output_dir: Option<String>,
    pub container: Option<String>,
    pub video: bool,
    pub audio: bool,
    pub subtitles: bool,
    /// Re-encode instead of copying.
    #[serde(default)]
    pub convert: Option<ConvertOptions>,
    /// Cut the parts of clips on the very frame.
    #[serde(default)]
    pub exact: bool,
}

impl MergeClip {
    fn of(&self, kind: StreamKind) -> Vec<&StreamTrack> {
        self.streams.iter().filter(|t| t.kind == kind && !t.attached_pic).collect()
    }

    fn first(&self, kind: StreamKind) -> Option<&StreamTrack> {
        self.of(kind).first().copied()
    }

    fn length(&self) -> f64 {
        self.range.map_or(self.duration, |(start, end)| end - start).max(0.0)
    }
}

pub fn plan_merge(req: &MergeRequest, engine: &Engine) -> ApiResult<Plan> {
    if req.clips.len() < 2 {
        return Err(ApiError::new("add at least two clips to merge"));
    }
    if !(req.video || req.audio || req.subtitles) {
        return Err(ApiError::new("keep at least one kind of stream"));
    }
    if req.clips.iter().any(|c| c.range.is_some() && c.length() < 0.001) {
        return Err(ApiError::new("a clip in the list is empty"));
    }
    match &req.convert {
        Some(target) => plan_convert(req, target, engine),
        None => plan_copy(req, engine),
    }
}

fn output(req: &MergeRequest, ext: &str) -> std::path::PathBuf {
    let first = Path::new(&req.clips[0].path);
    let dir = plan::output_dir(req.output_dir.as_deref(), first);
    plan::unique_path(&dir, &format!("{}-merged", paths::file_stem(first)), ext, &mut HashSet::new())
}

// ---------------------------------------------------------------- lossless

/// The concat demuxer pairs streams by position and reads every file with the
/// time bases of the first, so files can only be read directly if both agree.
fn same_layout(a: &MergeClip, b: &MergeClip) -> bool {
    let key = |c: &MergeClip| c.streams.iter().map(|t| (t.kind, t.attached_pic, t.time_base.clone())).collect::<Vec<_>>();
    key(a) == key(b)
}

/// Time base for the video of MP4 parts: that of the first clip, unless it is
/// too coarse to hold the frame times of the others.
fn timescale(first: &MergeClip) -> u32 {
    first
        .first(StreamKind::Video)
        .and_then(|v| v.time_base.as_deref()?.strip_prefix("1/")?.parse().ok())
        .filter(|t| *t >= 10_000)
        .unwrap_or(90_000)
}

fn plan_copy(req: &MergeRequest, engine: &Engine) -> ApiResult<Plan> {
    let mut plan = plan_join(req, engine)?;
    if req.video {
        // One file has one rotation: that of the first clip, which the others share.
        let shown = |c: &MergeClip| c.first(StreamKind::Video).map(|v| rotate::normal(v.rotation + c.rotate));
        let mut all = req.clips.iter().filter_map(shown);
        if all.next().is_some_and(|first| all.any(|r| r != first)) {
            return Err(ApiError::new("the clips are rotated differently; convert them instead"));
        }
        let turn = req.clips[0].rotate;
        rotate::check(turn, &plan::normalize_ext(req.container.as_deref(), Path::new(&req.clips[0].path)))?;
        plan.rotate = rotate::normal(turn);
    }
    Ok(plan)
}

fn plan_join(req: &MergeRequest, engine: &Engine) -> ApiResult<Plan> {
    let clips = &req.clips;
    let ext = plan::normalize_ext(req.container.as_deref(), Path::new(&clips[0].path));
    let out = output(req, &ext);
    let tmp = paths::new_temp_dir();
    let total: f64 = clips.iter().map(MergeClip::length).sum();
    let label = format!("Merging {} clips", clips.len());

    // Other containers cannot take every AVI as it is (see `Cut::ordering`).
    let videos: Vec<(VideoOrder, &str)> =
        clips.iter().filter(|_| req.video).filter_map(|c| Some((VideoOrder::of(c.first(StreamKind::Video)?), c.path.as_str()))).collect();
    let direct = ext == "avi" || !videos.iter().any(|(v, input)| v.unordered(input));
    if direct && clips.iter().all(|c| c.range.is_none() && same_layout(&clips[0], c)) {
        let mut maps = Vec::new();
        for (on, map) in [(req.video, "0:v?"), (req.audio, "0:a?"), (req.subtitles, "0:s?")] {
            if on {
                maps.push(map);
            }
        }
        let files = clips.iter().map(|c| (c.path.clone(), plan::FILE_TRIM)).collect();
        let step = concat_step(&tmp, files, &maps, &out, total, label, Join::Copy { engine });
        return Ok(plan::finish(vec![step], Some(tmp), engine));
    }

    // Cut or rewrap every clip into parts with the same streams in the same
    // order. Tracks that not all clips have are left out.
    let kinds = [(req.video, StreamKind::Video), (req.audio, StreamKind::Audio), (req.subtitles, StreamKind::Subtitle)];
    let common: Vec<(StreamKind, usize)> = kinds
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, kind)| (kind, clips.iter().map(|c| c.of(kind).len()).min().unwrap_or(0)))
        .collect();
    if common.iter().all(|(_, n)| *n == 0) {
        return Err(ApiError::new("the clips have no streams in common; convert them instead"));
    }
    let scale = timescale(&clips[0]);
    let mut steps: Vec<Step> = Vec::new();
    for (i, clip) in clips.iter().enumerate() {
        let picked: Vec<&StreamTrack> = common.iter().flat_map(|(kind, n)| clip.of(*kind).into_iter().take(*n)).collect();
        let streams: Vec<u32> = picked.iter().map(|t| t.index).collect();
        let kinds: Vec<StreamKind> = picked.iter().map(|t| t.kind).collect();
        let video = picked.iter().find(|t| t.kind == StreamKind::Video).map(|v| VideoOrder::of(v));
        let cut = Cut { input: &clip.path, range: clip.range, key: clip.key, streams: &streams, duration: clip.length(), video };
        let part = Part { kinds: &kinds, followed: i + 1 < clips.len(), timescale: Some(scale) };
        let out = tmp.join(format!("part-{:03}.{}", i + 1, plan::part_ext(&ext, &videos)));
        let mut step = part_step(&cut, &part, &out, format!("Preparing clip {} of {}", i + 1, clips.len()), engine)?;
        if let Some((start, end)) = clip.range.filter(|_| req.exact) {
            let streams = streams.iter().copied().zip(kinds.iter().copied()).collect();
            let part = Some(exact::Joined { followed: part.followed, timescale: part.timescale });
            step.exact = Some(exact::Spec { input: clip.path.clone(), start, end, streams, part });
        }
        steps.push(step);
    }
    let trim = |c: &MergeClip| if c.range.is_some() { plan::PART_TRIM } else { plan::FILE_TRIM };
    let parts = steps.iter().zip(clips).map(|(p, c)| (p.output.clone(), trim(c))).collect();
    let mut join = concat_step(&tmp, parts, &["0"], &out, total, label, Join::Copy { engine });
    plan::protect_first_frame(&mut join, &videos);
    steps.push(join);
    Ok(plan::finish(steps, Some(tmp), engine))
}

// ------------------------------------------------------------------ convert

/// A frame rate as the exact fraction ffmpeg needs; 29.97 is 30000/1001.
fn rational(fps: f64) -> (u32, u32) {
    let fps = if fps.is_finite() { fps.clamp(1.0, 240.0) } else { 25.0 };
    let whole = fps.round();
    if (fps - whole).abs() < 0.002 {
        (whole as u32, 1)
    } else if (fps - whole * 1000.0 / 1001.0).abs() < 0.005 {
        (whole as u32 * 1000, 1001)
    } else {
        ((fps * 1000.0).round() as u32, 1000)
    }
}

/// The YUV matrix of a stream by the name filters use. Untagged video follows
/// the usual convention: HD is BT.709, SD is BT.601.
fn matrix(v: &StreamTrack) -> &'static str {
    match v.color_space.as_deref() {
        Some("bt709") => "bt709",
        Some("smpte170m" | "bt470bg") => "smpte170m",
        Some("bt2020nc" | "bt2020c") => "bt2020",
        _ if v.height.unwrap_or(0).min(v.width.unwrap_or(0)) >= 720 => "bt709",
        _ => "smpte170m",
    }
}

struct AudioFormat {
    rate: u32,
    layout: &'static str,
    bitrate: &'static str,
}

/// Keep what all clips agree on; otherwise 48 kHz and stereo.
fn audio_format(clips: &[MergeClip]) -> AudioFormat {
    let tracks: Vec<&StreamTrack> = clips.iter().filter_map(|c| c.first(StreamKind::Audio)).collect();
    let all = |n: u32| tracks.iter().all(|t| t.channels == Some(n));
    let (layout, bitrate) = match () {
        _ if all(1) => ("mono", "128k"),
        _ if all(6) => ("5.1", "384k"),
        _ => ("stereo", "192k"),
    };
    let rate = tracks.first().and_then(|t| t.sample_rate).unwrap_or(48_000);
    let same = tracks.iter().all(|t| t.sample_rate == Some(rate)) && [32_000, 44_100, 48_000].contains(&rate);
    AudioFormat { rate: if same { rate } else { 48_000 }, layout, bitrate }
}

fn convert_ext(req: &MergeRequest, video: bool) -> ApiResult<String> {
    let allowed: &[&str] = if video { &["mp4", "m4v", "mov", "mkv", "ts"] } else { &["m4a", "mka", "mp4", "mov", "mkv", "ts"] };
    let ext = plan::normalize_ext(req.container.as_deref(), Path::new(&req.clips[0].path));
    if allowed.contains(&ext.as_str()) {
        Ok(ext)
    } else if req.container.as_deref().is_some_and(|c| !c.trim().is_empty()) {
        Err(ApiError::new(format!("converted clips are H.264 and AAC, which do not fit into .{ext}; choose MP4 or MKV")))
    } else {
        Ok(if video { "mp4" } else { "m4a" }.into())
    }
}

/// Every clip becomes a part with identical H.264 settings and PCM audio, both
/// exactly the same whole number of frames long, so joins are exact in picture
/// and sound. The last step copies the video and encodes the audio in one go,
/// which keeps encoder delay out of the joins.
fn plan_convert(req: &MergeRequest, target: &ConvertOptions, engine: &Engine) -> ApiResult<Plan> {
    let clips = &req.clips;
    let has = |on: bool, kind| on && clips.iter().any(|c| c.first(kind).is_some());
    let (video, audio) = (has(req.video, StreamKind::Video), has(req.audio, StreamKind::Audio));
    if !video && !audio {
        return Err(ApiError::new("converting needs video or audio to keep"));
    }
    if video && (!(16..=8192).contains(&target.width) || !(16..=8192).contains(&target.height)) {
        return Err(ApiError::new("the output size is not valid"));
    }
    let ext = convert_ext(req, video)?;
    let out = output(req, &ext);
    let tmp = paths::new_temp_dir();
    let (w, h) = (target.width & !1, target.height & !1);
    let (num, den) = rational(target.fps);
    let rate = f64::from(num) / f64::from(den);
    let sound = audio_format(clips);
    let color = clips.iter().find_map(|c| c.first(StreamKind::Video)).map_or("bt709", |v| match matrix(v) {
        "smpte170m" => "smpte170m",
        _ => "bt709",
    });

    let mut steps = Vec::new();
    for (i, clip) in clips.iter().enumerate() {
        let frames = (clip.length() * rate).round().max(1.0);
        let samples = (frames / rate * f64::from(sound.rate)).round();
        let mut graph = Vec::new();
        let mut maps = Vec::new();
        if video {
            // Fill up to the first frame and after the last one with a still.
            let source = match clip.first(StreamKind::Video) {
                Some(v) => format!(
                    "[0:{}]{}fps={num}/{den}:start_time=0,scale='trunc(iw*sar/2)*2:ih',\
                     scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2:in_color_matrix={}:out_color_matrix={color}:out_range=tv,\
                     pad={w}:{h}:-1:-1,setsar=1,tpad=stop=-1:stop_mode=clone",
                    v.index,
                    rotate::filter(clip.rotate),
                    matrix(v),
                ),
                None => format!("color=black:s={w}x{h}:r={num}/{den},setsar=1"),
            };
            graph.push(format!("{source},format=yuv420p,setparams=range=tv:colorspace={color},trim=end_frame={frames}[v]"));
            maps.extend([s("-map"), s("[v]"), s("-c:v"), s("libx264"), s("-preset"), s("medium"), s("-crf"), s(target.quality.crf())]);
        }
        if audio {
            let (rate, layout) = (sound.rate, sound.layout);
            let source = match clip.first(StreamKind::Audio) {
                Some(a) => format!(
                    "[0:{}]aresample={rate}:async=1:first_pts=0,aformat=sample_fmts=s16:channel_layouts={layout},apad",
                    a.index
                ),
                None => format!("anullsrc=r={rate}:cl={layout},aformat=sample_fmts=s16"),
            };
            graph.push(format!("{source},atrim=end_sample={samples}[a]"));
            maps.extend([s("-map"), s("[a]"), s("-c:a"), s("pcm_s16le")]);
        }
        let mut args = base_args();
        if let Some((start, end)) = clip.range {
            args.extend([s("-ss"), fmt_time(start), s("-to"), fmt_time(end)]);
        }
        args.extend([s("-i"), clip.path.clone(), s("-filter_complex"), graph.join(";")]);
        args.extend(maps);
        args.extend([s("-map_metadata"), s("-1"), s("-map_chapters"), s("-1")]);
        let part = path_str(&tmp.join(format!("part-{:03}.mov", i + 1)));
        args.push(part.clone());
        let duration = frames / rate;
        let label = format!("Converting clip {} of {}", i + 1, clips.len());
        steps.push(Step { label, args, output: part, duration, weight: duration, concat_list: None, temporary: true, exact: None });
    }

    let mut maps = Vec::new();
    let mut options = Vec::new();
    if video {
        maps.push("0:v");
        options.extend([s("-c:v"), s("copy")]);
    }
    if audio {
        maps.push("0:a");
        options.extend([s("-c:a"), s("aac"), s("-b:a"), s(sound.bitrate)]);
    }
    if is_mp4(&ext) && video {
        options.extend([s("-tag:v"), s("avc1")]);
    }
    let parts = steps.iter().map(|p| (p.output.clone(), plan::FILE_TRIM)).collect();
    let total: f64 = steps.iter().map(|p| p.duration).sum();
    let mut join = concat_step(&tmp, parts, &maps, &out, total, format!("Joining {} clips", clips.len()), Join::With(options));
    // Next to encoding, this takes almost no time.
    join.weight = total * if video { 0.03 } else { 1.0 };
    steps.push(join);
    Ok(plan::finish(steps, Some(tmp), engine))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs;
    use crate::media;
    use crate::tools::{self, Tools};
    use serde_json::json;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;
    use tokio_util::sync::CancellationToken;

    fn engine() -> Engine {
        Engine { program: "ffmpeg".into(), drops_packets: true }
    }

    fn clip(path: &str, streams: serde_json::Value) -> MergeClip {
        let info = media::parse_probe(path, &json!({"streams": streams, "format": {"duration": "10"}}));
        MergeClip { path: path.into(), range: None, key: None, duration: info.duration, streams: info.streams, rotate: 0 }
    }

    fn video(index: u32, time_base: &str) -> serde_json::Value {
        json!({"index": index, "codec_type": "video", "codec_name": "h264", "width": 640, "height": 360, "time_base": time_base})
    }

    fn audio(index: u32) -> serde_json::Value {
        json!({"index": index, "codec_type": "audio", "codec_name": "aac", "channels": 2, "sample_rate": "48000", "time_base": "1/48000"})
    }

    fn request(clips: Vec<MergeClip>) -> MergeRequest {
        MergeRequest { clips, output_dir: None, container: None, video: true, audio: true, subtitles: false, convert: None, exact: false }
    }

    const HD: ConvertOptions = ConvertOptions { width: 1280, height: 720, fps: 29.97002997, quality: Quality::Balanced };

    #[test]
    fn matching_files_are_joined_directly() {
        let c = |p| clip(p, json!([video(0, "1/15360"), audio(1)]));
        let p = plan_merge(&request(vec![c("/a/one.mov"), c("/a/two.mov")]), &engine()).unwrap();
        assert_eq!(p.steps.len(), 1);
        let joined = p.steps[0].args.join(" ");
        assert!(joined.contains("-f concat -safe 0 -i"));
        assert!(joined.contains("-map 0:v? -map 0:a? -c copy"));
        assert!(p.outputs[0].ends_with("one-merged.mov"));
        assert_eq!(p.steps[0].duration, 20.0);
        assert!(plan_merge(&request(vec![c("/a.mp4")]), &engine()).is_err());
    }

    #[test]
    fn parts_and_differing_layouts_are_prepared_first() {
        let a = clip("/a/one.mp4", json!([video(0, "1/15360"), audio(1), audio(2)]));
        let mut b = clip("/b/two.mp4", json!([audio(0), video(1, "1/90000")]));
        let p = plan_merge(&request(vec![a.clone(), b.clone()]), &engine()).unwrap();
        assert_eq!(p.steps.len(), 3);
        let args = |p: &Plan, i: usize| p.steps[i].args.join(" ");
        assert!(args(&p, 0).contains("-i /a/one.mp4 -map 0:0 -map 0:1 -map_metadata"), "the track only one clip has is left out");
        assert!(args(&p, 1).contains("-i /b/two.mp4 -map 0:1 -map 0:0 "), "video comes first in every part");
        assert!(args(&p, 1).contains("-video_track_timescale 15360"));

        b.range = Some((2.0, 3.5));
        let p = plan_merge(&request(vec![b.clone(), a.clone()]), &engine()).unwrap();
        assert!(args(&p, 0).contains("-ss 2 -to 4.5 -i /b/two.mp4 -map 0:1 -map 0:0 "));
        assert_eq!(p.steps[2].duration, 11.5);
        assert!(p.outputs[0].ends_with("two-merged.mp4"));
        b.range = Some((2.0, 2.0));
        assert!(plan_merge(&request(vec![b, a]), &engine()).is_err());
    }

    #[test]
    fn converts_to_one_format() {
        let a = clip("/a/one.webm", json!([video(0, "1/1000"), audio(1)]));
        let mut b = clip("/b/two.mp4", json!([video(0, "1/90000")]));
        b.range = Some((1.0, 2.0));
        let mut r = request(vec![a, b]);
        r.convert = Some(HD);
        let p = plan_merge(&r, &engine()).unwrap();
        assert!(p.outputs[0].ends_with("one-merged.mp4"), "webm cannot hold H.264");
        let last = p.steps[1].args.join(" ");
        assert!(last.contains("-ss 1 -to 2 -i /b/two.mp4"));
        assert!(last.contains("fps=30000/1001") && last.contains("trim=end_frame=30"));
        assert!(last.contains("anullsrc=r=48000:cl=stereo") && last.contains("atrim=end_sample=48048"), "clips without sound get silence");
        assert!(p.steps[2].args.join(" ").contains("-c:v copy -c:a aac"));
        assert!(p.steps[2].weight < 1.0);
        r.container = Some("webm".into());
        assert!(plan_merge(&r, &engine()).is_err());
        r.container = None;
        r.video = false;
        assert!(plan_merge(&r, &engine()).unwrap().outputs[0].ends_with("one-merged.m4a"));
    }

    #[test]
    fn finds_exact_frame_rates() {
        assert_eq!(rational(29.97002997), (30_000, 1001));
        assert_eq!(rational(23.976), (24_000, 1001));
        assert_eq!(rational(25.0), (25, 1));
        assert_eq!(rational(12.5), (12_500, 1000));
        assert_eq!(rational(f64::NAN), (25, 1));
    }

    #[test]
    fn requests_from_the_ui_deserialize() {
        let r: MergeRequest = serde_json::from_value(json!({
            "clips": [{"path": "/a.mp4", "range": null, "duration": 2, "streams": []}, {"path": "/b.mp4", "range": [1, 2.5], "duration": 9, "streams": []}],
            "output_dir": null, "container": null, "video": true, "audio": true, "subtitles": true,
            "convert": {"width": 640, "height": 360, "fps": 25, "quality": "small"}
        }))
        .unwrap();
        assert_eq!(r.clips[1].range, Some((1.0, 2.5)));
        assert_eq!(r.convert.unwrap().quality, Quality::Small);
    }

    // ------------------------------------------- with the ffmpeg on this machine

    async fn system_tools() -> Option<Tools> {
        let ok = |t: &str| Command::new(t).arg("-version").output().is_ok_and(|o| o.status.success());
        if !ok("ffmpeg") || !ok("ffprobe") {
            eprintln!("skipped: ffmpeg is not on PATH");
            return None;
        }
        let ffmpeg = PathBuf::from("ffmpeg");
        let drops_packets = tools::drops_packets(&ffmpeg).await;
        Some(Tools { ffmpeg, ffprobe: "ffprobe".into(), drops_packets, encoders: Default::default() })
    }

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let d = paths::new_temp_dir();
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        /// Four seconds of test picture and tone.
        fn source(&self, name: &str, size: &str, fps: u32, extra: &[&str]) -> String {
            let out = path_str(&self.0.join(name));
            let picture = format!("testsrc2=s={size}:r={fps}:d=4");
            let mut args = vec!["-v", "error", "-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", "sine=d=4:r=48000", "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac"];
            args.extend(extra);
            args.push(&out);
            assert!(Command::new("ffmpeg").args(&args).status().unwrap().success());
            out
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    async fn load(t: &Tools, path: &str, range: Option<(f64, f64)>) -> MergeClip {
        let info = media::probe(&t.ffprobe, path).await.unwrap();
        MergeClip { path: path.into(), range, key: None, duration: info.duration, streams: info.streams, rotate: 0 }
    }

    fn packet_times(path: &str, stream: &str) -> Vec<f64> {
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", stream, "-show_entries", "packet=pts_time", "-of", "csv=p=0", path])
            .output()
            .unwrap();
        let mut t: Vec<f64> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).collect();
        t.sort_by(f64::total_cmp);
        t
    }

    fn largest_step(t: &[f64]) -> f64 {
        t.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max)
    }

    #[tokio::test]
    async fn lossless_join_of_two_sources_has_no_gaps() {
        let Some(t) = system_tools().await else { return };
        let dir = Dir::new();
        let a = dir.source("a.mp4", "320x180", 30, &[]);
        let b = dir.source("b.mp4", "320x180", 30, &["-crf", "35", "-video_track_timescale", "90000"]);
        let clips = vec![load(&t, &a, Some((1.0, 2.0))).await, load(&t, &b, None).await, load(&t, &a, Some((0.0, 1.0))).await];
        let plan = plan_merge(&request(clips), &t.engine()).unwrap();
        let temp = plan.temp_dir.clone().unwrap();
        let seen = Mutex::new(Vec::new());
        let r = jobs::run(&t, &Default::default(), plan, CancellationToken::new(), |p| seen.lock().unwrap().push(p.fraction)).await.unwrap();
        assert_eq!(r.warnings, "");
        assert!(!Path::new(&temp).exists());
        let seen = seen.into_inner().unwrap();
        assert!(seen.windows(2).all(|w| w[1] >= w[0]) && *seen.last().unwrap() > 0.999);

        let video = packet_times(&r.outputs[0], "v:0");
        assert!((180..=186).contains(&video.len()), "{}", video.len());
        assert!(largest_step(&video) < 0.036, "{}", largest_step(&video));
        assert!(largest_step(&packet_times(&r.outputs[0], "a:0")) < 0.036);
    }

    /// Loudness (RMS) of the sound between two times.
    fn loudness(path: &str, from: f64, to: f64) -> f64 {
        let out = Command::new("ffmpeg").args(["-v", "error", "-i", path, "-ac", "1", "-ar", "8000", "-f", "s16le", "-"]).output().unwrap().stdout;
        let at = |t: f64| (t * 8000.0) as usize * 2;
        let samples: Vec<f64> = out[at(from)..at(to)].as_chunks::<2>().0.iter().map(|b| f64::from(i16::from_le_bytes(*b))).collect();
        (samples.iter().map(|v| v * v).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[tokio::test]
    async fn lossless_join_starts_mkv_clips_at_their_keyframe_and_switches_sound() {
        let Some(t) = system_tools().await else { return };
        let dir = Dir::new();
        let tone = dir.source("tone.mkv", "320x180", 30, &["-sc_threshold", "0"]);
        let quiet = dir.source("quiet.mkv", "320x180", 30, &["-sc_threshold", "0", "-af", "volume=0"]);
        let mut clips = Vec::new();
        for (path, key) in [(&tone, 2.0), (&quiet, 1.0), (&tone, 1.0)] {
            // Times count from the start of the file, which is not always zero.
            let key = key - media::probe(&t.ffprobe, path).await.unwrap().start_time;
            clips.push(MergeClip { key: Some(key), ..load(&t, path, Some((key, key + 1.0))).await });
        }
        let r = jobs::run(&t, &Default::default(), plan_merge(&request(clips), &t.engine()).unwrap(), CancellationToken::new(), |_| {}).await.unwrap();
        let out = &r.outputs[0];
        assert_eq!(packet_times(out, "v:0").len(), 90);
        assert!(loudness(out, 0.1, 0.9) > 500.0 && loudness(out, 2.15, 2.9) > 500.0);
        assert!(loudness(out, 1.15, 1.9) < 5.0, "{}", loudness(out, 1.15, 1.9));
    }

    #[tokio::test]
    async fn conversion_is_frame_exact_and_cancel_removes_everything() {
        let Some(t) = system_tools().await else { return };
        let dir = Dir::new();
        let a = dir.source("a.mp4", "320x180", 30, &[]);
        let b = dir.source("b.mkv", "180x240", 25, &["-an"]);
        let mut r = request(vec![load(&t, &a, Some((0.5, 1.7))).await, load(&t, &b, None).await]);
        r.convert = Some(ConvertOptions { width: 320, height: 180, fps: 30.0, quality: Quality::Small });

        let token = CancellationToken::new();
        let plan = plan_merge(&r, &t.engine()).unwrap();
        let (out, temp) = (plan.outputs[0].clone(), plan.temp_dir.clone().unwrap());
        let e = jobs::run(&t, &Default::default(), plan, token.clone(), |p| if p.step == 2 { token.cancel() }).await.err().unwrap();
        assert_eq!(e.code.as_deref(), Some("cancelled"));
        assert!(!Path::new(&out).exists() && !Path::new(&temp).exists());

        let res = jobs::run(&t, &Default::default(), plan_merge(&r, &t.engine()).unwrap(), CancellationToken::new(), |_| {}).await.unwrap();
        let video = packet_times(&res.outputs[0], "v:0");
        assert_eq!(video.len(), 36 + 120);
        assert!(largest_step(&video) < 0.034);
        let info = media::probe(&t.ffprobe, &res.outputs[0]).await.unwrap();
        assert_eq!((info.streams[0].width, info.streams[0].height, info.streams.len()), (Some(320), Some(180), 2));
        assert!((info.duration - 5.2).abs() < 0.03, "{}", info.duration);
    }

    /// Time and checksum of every frame, in the order they are shown.
    fn frames(path: &str) -> Vec<(f64, String)> {
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-copyts", "-i", path, "-map", "0:v", "-fps_mode", "passthrough", "-enc_time_base", "1/1000000", "-f", "framemd5", "-"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let fields = |l: &str| l.split(',').map(|f| f.trim().to_string()).collect::<Vec<_>>();
        text.lines().filter(|l| !l.starts_with('#')).map(fields).map(|f| (f[2].parse::<f64>().unwrap() / 1e6, f[5].clone())).collect()
    }

    /// The first picture as a player shows it, turned further by a filter.
    fn first_picture(path: &str, degrees: u32) -> String {
        let filter = format!("{}format=yuv420p", rotate::filter(degrees));
        let out = Command::new("ffmpeg").args(["-v", "error", "-i", path, "-map", "0:v", "-vf", &filter, "-frames:v", "1", "-f", "framemd5", "-"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().last().unwrap().rsplit(',').next().unwrap().trim().to_string()
    }

    /// The same frames, marked as filmed upright.
    fn upright(dir: &Dir, source: &str) -> String {
        let out = path_str(&dir.0.join("upright.mp4"));
        assert!(Command::new("ffmpeg").args(["-v", "error", "-display_rotation:v:0", "-90", "-i", source, "-c", "copy", &out]).status().unwrap().success());
        out
    }

    #[tokio::test]
    async fn cuts_are_rotated_on_top_of_what_the_source_says() {
        let Some(t) = system_tools().await else { return };
        let t = Tools { encoders: tools::encoders(&t.ffmpeg).await, ..t };
        let dir = Dir::new();
        let level = dir.source("level.mp4", "320x180", 30, &["-bf", "2"]);
        let upright = upright(&dir, &level);
        for (input, before) in [(&level, 0), (&upright, 90)] {
            assert_eq!(media::probe(&t.ffprobe, input).await.unwrap().streams[0].rotation, before);
            for (degrees, mode, exact, ext) in [(90, "separate", true, "mp4"), (180, "merge", true, "mov"), (270, "merge", false, "mp4"), (270, "separate", false, "m4v")] {
                let r: plan::CutRequest = serde_json::from_value(json!({
                    "input": input, "segments": [{"start": 0.0, "end": 1.3}, {"start": 1.5, "end": 2.8}], "streams": [0, 1], "kinds": ["video", "audio"],
                    "output_dir": null, "container": ext, "mode": mode, "video": {"codec": "h264", "b_frames": 2}, "exact": exact, "rotate": degrees
                }))
                .unwrap();
                let done = jobs::run(&t, &Default::default(), plan::plan_cut(&r, &t.engine()).unwrap(), CancellationToken::new(), |_| {}).await.unwrap();
                assert_eq!(done.outputs.len(), if mode == "merge" { 1 } else { 2 });
                assert_eq!(done.inexact, []);
                for out in &done.outputs {
                    let v = &media::probe(&t.ffprobe, out).await.unwrap().streams[0];
                    assert_eq!((v.rotation, v.width), ((before + degrees) % 360, Some(320)), "the frames stay as they are");
                }
                assert_eq!(first_picture(&done.outputs[0], 0), first_picture(input, degrees), "{before} {degrees} {mode} {exact}");
            }
        }
        // The original was only read.
        assert_eq!(media::probe(&t.ffprobe, &level).await.unwrap().streams[0].rotation, 0);
    }

    #[tokio::test]
    async fn clips_of_differing_rotation_are_shown_the_right_way_up() {
        let Some(t) = system_tools().await else { return };
        let dir = Dir::new();
        let level = dir.source("level.mp4", "320x180", 30, &[]);
        let upright = upright(&dir, &level);
        let (a, b) = (load(&t, &level, Some((0.0, 1.5))).await, load(&t, &upright, None).await);
        let error = plan_merge(&request(vec![a.clone(), b.clone()]), &t.engine()).unwrap_err();
        assert!(error.message.contains("rotated differently"));

        // Turned to match, they can be copied, whichever comes first.
        let turned = MergeClip { rotate: 90, ..a.clone() };
        for clips in [vec![turned.clone(), b.clone()], vec![b.clone(), turned.clone()]] {
            for exact in [true, false] {
                let plan = plan_merge(&MergeRequest { exact, ..request(clips.clone()) }, &t.engine()).unwrap();
                let out = &jobs::run(&t, &Default::default(), plan, CancellationToken::new(), |_| {}).await.unwrap().outputs[0];
                assert_eq!(media::probe(&t.ffprobe, out).await.unwrap().streams[0].rotation, 90);
                assert_eq!(first_picture(out, 0), first_picture(&upright, 0));
            }
        }
        // Converting turns the frames themselves.
        let mut r = request(vec![turned, MergeClip { rotate: 180, ..b }]);
        r.convert = Some(ConvertOptions { width: 180, height: 320, fps: 30.0, quality: Quality::High });
        let out = &jobs::run(&t, &Default::default(), plan_merge(&r, &t.engine()).unwrap(), CancellationToken::new(), |_| {}).await.unwrap().outputs[0];
        let v = media::probe(&t.ffprobe, out).await.unwrap().streams[0].clone();
        assert_eq!((v.rotation, v.width, v.height), (0, Some(180), Some(320)));
        for (from, source, degrees) in [("0.5", &level, 90), ("2", &upright, 180)] {
            let at = if from == "2" { "0.5" } else { from };
            let graph = format!("[1:v]{}scale=180:320[s];[0:v][s]psnr", rotate::filter(degrees));
            let log = Command::new("ffmpeg")
                .args(["-hide_banner", "-ss", from, "-t", "0.2", "-i", out, "-ss", at, "-t", "0.2", "-i", source, "-lavfi", &graph, "-f", "null", "-"])
                .output()
                .unwrap()
                .stderr;
            let log = String::from_utf8_lossy(&log).into_owned();
            let psnr: f64 = log.split("average:").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
            assert!(psnr > 25.0, "{degrees}: {psnr}");
        }
    }

    #[tokio::test]
    async fn avi_with_b_frames_keeps_its_frames_in_order() {
        let Some(t) = system_tools().await else { return };
        let dir = Dir::new();
        let pcm = ["-c:a", "pcm_s16le"];
        let h264 = dir.source("h264.avi", "160x120", 25, &[&pcm[..], &["-bf", "3", "-b_strategy", "0", "-sc_threshold", "0"]].concat());
        let mpeg4 = dir.source("mpeg4.avi", "160x120", 25, &[&pcm[..], &["-c:v", "mpeg4", "-bf", "2", "-flags", "+cgop", "-sc_threshold", "1000000000"]].concat());
        for (input, containers) in [(&h264, &["avi"][..]), (&mpeg4, &["avi", "mkv", "mp4", "ts"][..])] {
            let shown: Vec<String> = frames(input).into_iter().map(|f| f.1).collect();
            let info = media::probe(&t.ffprobe, input).await.unwrap();
            let v = &info.streams[0];
            assert!(v.b_frames > 0);
            // Half a frame past a keyframe, where rounding could miss it.
            let key = exact::Index::read(&t.ffprobe, input, "V:0", &CancellationToken::new()).await.unwrap().keyframes()[1];
            let from = key + 0.5;
            for ext in containers {
                for count in [1, 2] {
                    let segment = json!({"start": from, "end": from + 1.0, "key": key});
                    let r: plan::CutRequest = serde_json::from_value(json!({
                        "input": input, "segments": vec![segment; count], "streams": [0, 1], "kinds": ["video", "audio"],
                        "output_dir": null, "container": ext, "mode": "merge", "video": {"codec": v.codec, "b_frames": v.b_frames}
                    }))
                    .unwrap();
                    let done = jobs::run(&t, &Default::default(), plan::plan_cut(&r, &t.engine()).unwrap(), CancellationToken::new(), |_| {}).await.unwrap();
                    let got = frames(&done.outputs[0]);
                    let name = format!("{input}, {count} x {ext}");
                    let first = (key * 25.0).round() as usize;
                    let length = got.len() / count;
                    assert!((36..=39).contains(&length), "{name}: {length}");
                    for part in got.chunks(length) {
                        // In AVI, the last picture may be one whose B-frames were cut off.
                        let same = part.iter().zip(&shown[first..]).filter(|(a, b)| a.1 == **b).count();
                        assert!(same >= if *ext == "avi" { length - 3 } else { length }, "{name}: {same} of {length}");
                    }
                    let steady = got.windows(2).all(|w| (w[1].0 - w[0].0 - 0.04).abs() < 0.002);
                    assert!(*ext == "avi" || steady, "{name}: {got:?}");
                }
            }
        }
    }

    #[test]
    fn avi_that_other_containers_cannot_hold_is_refused() {
        let mut r: plan::CutRequest = serde_json::from_value(json!({
            "input": "/v/a.avi", "segments": [{"start": 5, "end": 7, "key": 5}], "streams": [0], "kinds": ["video"], "output_dir": null, "container": "mkv",
            "mode": "separate", "video": {"codec": "h264", "b_frames": 2}
        }))
        .unwrap();
        let args = |r: &plan::CutRequest| plan::plan_cut(r, &engine()).unwrap().steps[0].args.join(" ");
        assert!(plan::plan_cut(&r, &engine()).unwrap_err().message.contains("Keep AVI"));
        r.container = None;
        assert!(args(&r).contains("-ss 5 -to 7 -i /v/a.avi") && !args(&r).contains("setts"), "AVI to AVI needs no times");
        r.container = Some("mkv".into());
        r.video.as_mut().unwrap().b_frames = 0;
        assert!(!args(&r).contains("setts"));
        r.video = Some(VideoOrder { codec: "mpeg4".into(), b_frames: 1 });
        assert!(args(&r).contains("-fflags +genpts -i /v/a.avi"));
        r.input = "/v/a.mkv".into();
        assert!(!args(&r).contains("genpts"));
    }

    #[test]
    fn whole_avi_files_are_put_in_order_before_joining() {
        let mut v = video(0, "1/25");
        v["has_b_frames"] = json!(1);
        v["codec_name"] = json!("mpeg4");
        let c = |p| clip(p, json!([v.clone(), audio(1)]));
        let mut r = request(vec![c("/a/one.avi"), c("/a/two.avi")]);
        assert_eq!(plan_merge(&r, &engine()).unwrap().steps.len(), 1);
        r.container = Some("mkv".into());
        let p = plan_merge(&r, &engine()).unwrap();
        assert_eq!(p.steps.len(), 3);
        assert!(p.steps[0].args.join(" ").contains("-bsf:v setts="));
    }
}
