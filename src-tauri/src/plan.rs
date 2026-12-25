//! Pure ffmpeg argument builders. A job is planned into steps first, so the
//! exact same commands drive both the live preview and the real export.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::media::{JoinSpan, StreamKind, StreamTrack};
use crate::exact;
use crate::paths;
use crate::process;
use crate::rotate;

#[derive(Debug, Clone, Deserialize)]
pub struct SegmentSpec {
    pub start: f64,
    pub end: f64,
    /// Optional name, added to the output file name.
    #[serde(default)]
    pub label: Option<String>,
    /// The keyframe the video really starts at, if known: at or before `start`.
    #[serde(default)]
    pub key: Option<f64>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CutMode {
    /// One output file per segment.
    Separate,
    /// Cut every segment, then concatenate them into one file.
    Merge,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CutRequest {
    pub input: String,
    pub segments: Vec<SegmentSpec>,
    /// Absolute ffprobe stream indexes to keep.
    pub streams: Vec<u32>,
    pub output_dir: Option<String>,
    /// Output extension without the dot; `None`/empty keeps the source's.
    pub container: Option<String>,
    pub mode: CutMode,
    /// The kind of each of `streams`; needed for clean joins.
    #[serde(default)]
    pub kinds: Vec<StreamKind>,
    /// The video stream, if it is one of `streams`.
    #[serde(default)]
    pub video: Option<VideoOrder>,
    /// Cut on the very frame, encoding a little around each cut.
    #[serde(default)]
    pub exact: bool,
    /// Degrees to turn the picture clockwise.
    #[serde(default)]
    pub rotate: u32,
}

/// How the frames of a video are stored.
#[derive(Debug, Clone, Deserialize)]
pub struct VideoOrder {
    pub codec: String,
    /// See `StreamTrack::b_frames`.
    pub b_frames: u32,
}

/// The ffmpeg that will run a plan.
#[derive(Debug, Clone)]
pub struct Engine {
    pub program: String,
    /// See `Tools::drops_packets`.
    pub drops_packets: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub label: String,
    /// ffmpeg arguments, without the program name and progress flags.
    pub args: Vec<String>,
    pub output: String,
    /// Expected output duration in seconds (0 if unknown), for progress.
    pub duration: f64,
    /// Share of the overall progress; the duration unless a step is much
    /// faster or slower than the others.
    pub weight: f64,
    /// A concat list this step reads: written just before it runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concat_list: Option<ConcatList>,
    /// Intermediate output, deleted after the job.
    pub temporary: bool,
    /// Cut this exactly if possible; `args` are for when it is not.
    #[serde(skip)]
    pub exact: Option<exact::Spec>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConcatList {
    pub path: String,
    pub files: Vec<String>,
    /// Per file, how much audio around its video may be dropped so that clips
    /// follow each other directly (see `media::join_spans`). Empty: none,
    /// and the files are not measured.
    pub trims: Vec<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub outputs: Vec<String>,
    pub temp_dir: Option<String>,
    /// Display form of each step's command, for the preview panel.
    pub commands: Vec<String>,
    /// Degrees to turn the finished files clockwise (see `rotate::turn`).
    #[serde(skip)]
    pub rotate: u32,
}

const BASE_ARGS: [&str; 3] = ["-hide_banner", "-nostdin", "-y"];

/// Seconds as ffmpeg accepts them: fixed precision, trailing zeros trimmed.
pub fn fmt_time(t: f64) -> String {
    let s = format!("{:.6}", t.max(0.0));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}

/// `name.ext`, or `name (2).ext`, … — never an existing file nor one already
/// claimed by this plan.
pub fn unique_path(dir: &Path, stem: &str, ext: &str, taken: &mut HashSet<PathBuf>) -> PathBuf {
    let make = |n: u32| {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
        dir.join(name)
    };
    let mut n = 1;
    loop {
        let p = make(n);
        if !p.exists() && !taken.contains(&p) {
            taken.insert(p.clone());
            return p;
        }
        n += 1;
    }
}

/// Turn a segment label into a file-name part that is valid on every platform.
/// `None` when nothing usable is left. `max_bytes` keeps the full name within
/// the 255-byte limit of common file systems.
fn label_part(label: Option<&str>, max_bytes: usize) -> Option<String> {
    let clean: String = label?
        .chars()
        .map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c })
        .collect();
    let mut out = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    while out.len() > max_bytes {
        out.pop();
    }
    let out = out.trim_matches(|c: char| c == '.' || c.is_whitespace());
    (!out.is_empty()).then(|| out.to_string())
}

pub fn normalize_ext(container: Option<&str>, input: &Path) -> String {
    match container.map(|c| c.trim().trim_start_matches('.').to_ascii_lowercase()) {
        Some(c) if !c.is_empty() => c,
        _ => {
            let e = paths::extension(input);
            if e.is_empty() {
                "mkv".into()
            } else {
                e
            }
        }
    }
}

pub fn output_dir(dir: Option<&str>, input: &Path) -> PathBuf {
    match dir.map(str::trim) {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => input.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")),
    }
}

/// Container-specific muxer flags (fast-start index for MP4-family outputs).
pub fn muxer_args(ext: &str) -> Vec<String> {
    if is_mp4(ext) {
        vec!["-movflags".into(), "+faststart".into()]
    } else {
        vec![]
    }
}

pub fn is_mp4(ext: &str) -> bool {
    matches!(ext, "mp4" | "m4v" | "mov")
}

pub fn s(v: &str) -> String {
    v.to_string()
}

pub fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// What to copy out of one input file.
pub struct Cut<'a> {
    pub input: &'a str,
    /// Start and end in seconds; `None` copies the whole file.
    pub range: Option<(f64, f64)>,
    /// See `SegmentSpec::key`.
    pub key: Option<f64>,
    pub streams: &'a [u32],
    pub duration: f64,
    /// The video stream, if it is copied.
    pub video: Option<VideoOrder>,
}

impl Cut<'_> {
    /// Where the copy should begin, relative to the start of the range, if ffmpeg
    /// may begin earlier: it seeks these indexed containers a little ahead of the
    /// requested time and so lands on the keyframe before the right one.
    fn begin(&self, engine: &Engine) -> Option<String> {
        let (start, _) = self.range?;
        let key = self.key.filter(|k| *k <= start + 0.001)?;
        let ext = paths::extension(Path::new(self.input));
        let early = matches!(ext.as_str(), "mkv" | "webm" | "avi" | "flv");
        // Seconds in time base units; a millisecond of slack for rounding. AVI
        // counts in whole frames, so there it can be half a frame.
        let slack = if ext == "avi" { "-0.5" } else { "" };
        (engine.drops_packets && early).then(|| format!("-{}/tb{slack}", fmt_time(start - key + 0.001)))
    }


    /// Other containers than AVI need to know when each frame is shown. `None` if
    /// nothing has to be done.
    fn ordering(&self, out: &Path) -> ApiResult<Option<Ordering>> {
        let Some(video) = self.video.as_ref().filter(|v| v.unordered(self.input) && !is_avi(out)) else {
            return Ok(None);
        };
        if video.deep_order() {
            return Err(ApiError::new(format!(
                "This AVI does not store the order in which its {} frames are shown, so they cannot be copied into another format. \
                 Keep AVI as the container (\"Same as source\"); in the Merge tab, Convert works too.",
                video.codec.to_uppercase()
            )));
        }
        // The last frames get no usable time: they follow the latest one
        // (register 0). A decoder's delay is not part of an AVI's timing, so
        // everything moves up by it and the first frame is shown at once.
        let delay = video.b_frames;
        let filter = format!(
            "setts=pts='if(lt(PTS,DTS),st(0,ld(0)+DURATION),st(0,if(N,max(ld(0),PTS),PTS))*0+PTS)-{delay}*DURATION':dts=DTS-{delay}*DURATION"
        );
        Ok(Some(Ordering { input: vec![s("-fflags"), s("+genpts")], filter }))
    }
}

fn is_avi(p: &Path) -> bool {
    paths::extension(p) == "avi"
}

impl VideoOrder {
    pub fn of(v: &StreamTrack) -> Self {
        Self { codec: v.codec.clone(), b_frames: v.b_frames }
    }

    /// Whether the frames are out of order without saying so: AVI stores them in
    /// decoding order, which with B-frames is not the one on screen.
    pub fn unordered(&self, input: &str) -> bool {
        self.b_frames > 0 && is_avi(Path::new(input))
    }

    /// Whether only AVI can hold a copy (see `Cut::ordering`).
    pub fn avi_only(&self, input: &str) -> bool {
        self.unordered(input) && self.deep_order()
    }

    /// B-frames can depend on each other, so that only the frames themselves
    /// tell the order. In older codecs the AVI reader can sort them out.
    fn deep_order(&self) -> bool {
        matches!(self.codec.as_str(), "h264" | "hevc")
    }
}

/// Options that give every frame the time it is shown at.
struct Ordering {
    input: Vec<String>,
    filter: String,
}

/// A cut that will be joined with others.
pub struct Part<'a> {
    /// The kind of each of the cut's streams.
    pub kinds: &'a [StreamKind],
    /// Whether another part follows this one.
    pub followed: bool,
    /// Time base of video in MP4-family parts: must be equal in all of them.
    pub timescale: Option<u32>,
}

/// How far parts are read beyond their end, to finish the group of frames there.
const READ_ON: f64 = 1.0;
/// Audio that may go at a join (see `ConcatList::trims`): for a part, what it
/// read on; for a whole file no more than the usual uneven end of its streams.
pub const PART_TRIM: f64 = READ_ON + 0.5;
pub const FILE_TRIM: f64 = 0.1;

pub fn base_args() -> Vec<String> {
    BASE_ARGS.iter().map(|a| s(a)).collect()
}

/// Ends the video of a part at `end` (in time base units), but only once every frame up to
/// its last one is there. Frames are stored in decoding order, so just stopping
/// at a time can miss some and freeze the picture at the join. Frames shown
/// before the first keyframe belong to the skipped part and are dropped as well.
/// Registers: 0 latest frame time, 1 finished, 2 first keyframe, 3 started.
fn end_video(end: &str, begin: Option<&str>) -> String {
    let early = begin.map_or(s("0"), |b| format!("lt(max(pts,dts),{b})"));
    format!(
        "noise=drop='if(ld(3),if(ld(1)+lt(pts,ld(2))+eq(pts,nopts)*gte(dts,{end}),1,\
         if(gt(pts,ld(0))*gte(ld(0)+1.25*duration,{end}),st(1,1),st(0,max(ld(0),pts))*0)),\
         if({early},1,st(3,1)*st(0,st(2,pts))*0))'"
    )
}

/// Options that drop audio and finished subtitles before `begin`, and what
/// starts from `end` on.
fn trim_others(begin: Option<&str>, audio_end: Option<&str>, subtitle_end: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    for (option, length, end) in [("-bsf:a", "duration/2", audio_end), ("-bsf:s", "duration", subtitle_end)] {
        let early = begin.map(|b| format!("lt(max(pts,dts)+{length},{b})"));
        let late = end.map(|e| format!("gte(max(pts,dts),{e})"));
        let tests: Vec<String> = early.into_iter().chain(late).collect();
        if !tests.is_empty() {
            out.extend([s(option), format!("noise=drop='{}'", tests.join("+"))]);
        }
    }
    out
}

/// The videos of the files that are joined, with the path of each.
pub type Videos<'a> = [(VideoOrder, &'a str)];

/// Container for parts of files that will be written as `.{ext}`: the same one if
/// it keeps exact times for every stream, or if nothing else can hold the
/// videos, otherwise MKV.
pub fn part_ext<'a>(ext: &'a str, videos: &Videos) -> &'a str {
    let avi_only = ext == "avi" && videos.iter().any(|(v, input)| v.avi_only(input));
    if avi_only || is_mp4(ext) || matches!(ext, "mkv" | "webm" | "mka" | "m4a") {
        ext
    } else {
        "mkv"
    }
}

/// MP4 players skip the first frame of old codecs with B-frames if it is stored
/// ahead of time zero.
pub fn protect_first_frame(join: &mut Step, videos: &Videos) {
    if is_mp4(&paths::extension(Path::new(&join.output))) && videos.iter().any(|(v, input)| v.unordered(input)) {
        add_options(join, [s("-avoid_negative_ts"), s("make_zero")]);
    }
}

/// Put extra output options in front of the output file name.
fn add_options(step: &mut Step, options: impl IntoIterator<Item = String>) {
    let at = step.args.len() - 1;
    step.args.splice(at..at, options);
}

/// Add the packet filters of a cut. With `clean_end`, what was read on is
/// dropped again (see `end_video`); audio may stay longer if a part `followed`
/// by another covers it.
fn add_filters(step: &mut Step, cut: &Cut, ordering: Option<Ordering>, clean_end: bool, followed: bool, engine: &Engine) {
    let begin = cut.begin(engine);
    let begin = begin.as_deref();
    let length = cut.range.filter(|_| clean_end).map(|(start, end)| format!("{}/tb", fmt_time(end - start)));
    let length = length.as_deref();
    let limits = match (length, begin) {
        (Some(end), _) => Some(end_video(end, begin)),
        (None, Some(b)) => Some(format!("noise=drop='lt(max(pts,dts),{b})'")),
        _ => None,
    };
    let video: Vec<String> = ordering.map(|o| o.filter).into_iter().chain(limits).collect();
    if !video.is_empty() {
        add_options(step, [s("-bsf:v"), video.join(",")]);
    }
    add_options(step, trim_others(begin, length.filter(|_| !followed), length));
}

/// Stream-copy `cut` into the output file `out`.
pub fn cut_step(cut: &Cut, out: &Path, ext: &str, label: String, engine: &Engine) -> ApiResult<Step> {
    let ordering = cut.ordering(out)?;
    // Without the frames after the end, the last ones cannot be put in order.
    let clean = ordering.is_some() && cut.range.is_some();
    let input = ordering.as_ref().map(|o| o.input.clone()).unwrap_or_default();
    let mut step = copy_step(cut, input, if clean { READ_ON } else { 0.0 }, out, label, None);
    add_filters(&mut step, cut, ordering, clean, false, engine);
    add_options(&mut step, muxer_args(ext));
    Ok(step)
}

/// Stream-copy `cut` into the intermediate file `out`, prepared for joining.
pub fn part_step(cut: &Cut, part: &Part, out: &Path, label: String, engine: &Engine) -> ApiResult<Step> {
    let ordering = cut.ordering(out)?;
    // An end between frames cannot be chosen without knowing when they are shown.
    let timed = ordering.is_some() || !cut.video.as_ref().is_some_and(|v| v.unordered(cut.input));
    let clean = engine.drops_packets && timed && cut.range.is_some() && part.kinds.contains(&StreamKind::Video);
    let read_on = if clean { READ_ON } else { 0.0 };
    let input = ordering.as_ref().map(|o| o.input.clone()).unwrap_or_default();
    let mut step = copy_step(cut, input, read_on, out, label, part.timescale.filter(|_| is_mp4(&paths::extension(out))));
    if clean || ordering.is_some() || !timed {
        // Audio that another part follows covers the late end of the video; the
        // surplus is dropped at the join. Everything else ends on time.
        add_filters(&mut step, cut, ordering, clean, part.followed, engine);
    }
    step.temporary = true;
    Ok(step)
}

fn copy_step(cut: &Cut, input: Vec<String>, read_on: f64, out: &Path, label: String, timescale: Option<u32>) -> Step {
    let mut args = base_args();
    if let Some((start, end)) = cut.range {
        args.extend([s("-ss"), fmt_time(start), s("-to"), fmt_time(end + read_on)]);
    }
    args.extend(input);
    args.extend([s("-i"), s(cut.input)]);
    for idx in cut.streams {
        args.extend([s("-map"), format!("0:{idx}")]);
    }
    args.extend([s("-map_metadata"), s("0"), s("-c"), s("copy"), s("-avoid_negative_ts"), s("make_zero")]);
    if let Some(t) = timescale {
        args.extend([s("-video_track_timescale"), t.to_string()]);
    }
    args.push(path_str(out));
    Step { label, args, output: path_str(out), duration: cut.duration, weight: cut.duration, concat_list: None, temporary: false, exact: None }
}

/// Keeps joined audio continuous. A clip's first packets can overlap the end of
/// the previous clip (encoder delay, or audio read on past the end of a part): packets
/// that are more than half covered are dropped, the rest moved up to follow on.
/// Without this every join would push later audio further out of sync.
const TILE_AUDIO: &str = "noise=drop='if(lt(pts,ld(0)-duration/2)*gt(n,0),1,st(0,max(pts,if(n,ld(0),pts))+duration)*0)',\
setts=ts='if(N,max(PTS,PREV_OUTPTS+DURATION),PTS)'";

/// How the joining step writes its output.
pub enum Join<'a> {
    /// Copy everything the maps select.
    Copy { engine: &'a Engine },
    /// Extra output options, given in full.
    With(Vec<String>),
}

pub fn concat_step(tmp: &Path, files: Vec<(String, f64)>, maps: &[&str], out: &Path, duration: f64, label: String, join: Join) -> Step {
    let list = path_str(&tmp.join("concat.txt"));
    let mut args = base_args();
    args.extend([s("-f"), s("concat"), s("-safe"), s("0"), s("-i"), list.clone()]);
    for m in maps {
        args.extend([s("-map"), s(m)]);
    }
    // Aligned clips overlap in audio by design, so only align if that is handled.
    let align = !matches!(join, Join::Copy { engine } if !engine.drops_packets);
    let (files, trims): (Vec<String>, Vec<f64>) = files.into_iter().unzip();
    match join {
        Join::Copy { engine } => {
            args.extend([s("-c"), s("copy")]);
            if engine.drops_packets {
                args.extend([s("-bsf:a"), s(TILE_AUDIO)]);
            }
        }
        Join::With(options) => args.extend(options),
    }
    args.extend(muxer_args(&paths::extension(out)));
    args.push(path_str(out));
    Step {
        label,
        args,
        output: path_str(out),
        duration,
        weight: duration,
        concat_list: Some(ConcatList { path: list, files, trims: if align { trims } else { vec![] } }),
        temporary: false,
        exact: None,
    }
}

pub fn finish(steps: Vec<Step>, temp_dir: Option<PathBuf>, engine: &Engine) -> Plan {
    let outputs = steps.iter().filter(|s| !s.temporary).map(|s| s.output.clone()).collect();
    let commands = steps.iter().map(|s| process::display_command(&engine.program, &s.args)).collect();
    Plan { steps, outputs, temp_dir: temp_dir.map(|p| path_str(&p)), commands, rotate: 0 }
}

pub fn plan_cut(req: &CutRequest, engine: &Engine) -> ApiResult<Plan> {
    let mut plan = plan_segments(req, engine)?;
    if req.video.is_some() {
        rotate::check(req.rotate, &normalize_ext(req.container.as_deref(), Path::new(&req.input)))?;
        plan.rotate = rotate::normal(req.rotate);
    }
    Ok(plan)
}

fn plan_segments(req: &CutRequest, engine: &Engine) -> ApiResult<Plan> {
    let input = Path::new(&req.input);
    let segments: Vec<&SegmentSpec> = req.segments.iter().filter(|s| s.end - s.start > 0.001).collect();
    if segments.is_empty() {
        return Err(ApiError::new("no segments to export"));
    }
    if req.streams.is_empty() {
        return Err(ApiError::new("select at least one stream to keep"));
    }
    let ext = normalize_ext(req.container.as_deref(), input);
    let dir = output_dir(req.output_dir.as_deref(), input);
    let stem = paths::file_stem(input);
    let mut taken = HashSet::new();

    let cut = |seg: &SegmentSpec| Cut {
        input: &req.input,
        range: Some((seg.start, seg.end)),
        key: seg.key,
        streams: &req.streams,
        duration: seg.end - seg.start,
        video: req.video.clone(),
    };

    let exact = |seg: &SegmentSpec, part| {
        (req.exact && req.kinds.len() == req.streams.len()).then(|| exact::Spec {
            input: req.input.clone(),
            start: seg.start,
            end: seg.end,
            streams: req.streams.iter().copied().zip(req.kinds.iter().copied()).collect(),
            part,
        })
    };

    if req.mode == CutMode::Separate || segments.len() == 1 {
        let many = segments.len() > 1;
        let width = segments.len().to_string().len().max(2);
        let steps = segments
            .iter()
            .enumerate()
            .map(|(i, seg)| {
                let mut name = if many { format!("{stem}-cut-{:0width$}", i + 1) } else { format!("{stem}-cut") };
                let room = 235usize.saturating_sub(name.len() + ext.len()).min(100);
                if let Some(label) = label_part(seg.label.as_deref(), room) {
                    name = format!("{name}-{label}");
                }
                let out = unique_path(&dir, &name, &ext, &mut taken);
                let mut step = cut_step(&cut(seg), &out, &ext, format!("Segment {} of {}", i + 1, segments.len()), engine)?;
                step.exact = exact(seg, None);
                Ok(step)
            })
            .collect::<ApiResult<_>>()?;
        return Ok(finish(steps, None, engine));
    }

    let tmp = paths::new_temp_dir();
    let videos: Vec<_> = req.video.iter().map(|v| (v.clone(), req.input.as_str())).collect();
    let mut steps: Vec<Step> = segments
        .iter()
        .enumerate()
        .map(|(i, seg)| {
            let out = tmp.join(format!("part-{:03}.{}", i + 1, part_ext(&ext, &videos)));
            let part = Part { kinds: &req.kinds, followed: i + 1 < segments.len(), timescale: None };
            let mut step = part_step(&cut(seg), &part, &out, format!("Cutting part {} of {}", i + 1, segments.len()), engine)?;
            step.exact = exact(seg, Some(exact::Joined { followed: part.followed, timescale: None }));
            Ok(step)
        })
        .collect::<ApiResult<_>>()?;
    let parts = steps.iter().map(|s| (s.output.clone(), PART_TRIM)).collect();
    let total: f64 = steps.iter().map(|s| s.duration).sum();
    let out = unique_path(&dir, &format!("{stem}-cut"), &ext, &mut taken);
    let mut join = concat_step(&tmp, parts, &["0"], &out, total, "Joining parts".into(), Join::Copy { engine });
    protect_first_frame(&mut join, &videos);
    steps.push(join);
    Ok(finish(steps, Some(tmp), engine))
}

/// The concat demuxer's list file. Paths are single-quoted (with `'` escaped
/// as `'\''`) and use forward slashes, which ffmpeg accepts on Windows too.
/// `spans` (one per file, or empty) limits what is used of a file.
pub fn concat_list_text(files: &[String], spans: &[Option<JoinSpan>]) -> String {
    let limits = |s: JoinSpan| format!("outpoint {}\nduration {}\n", fmt_time(s.outpoint), fmt_time(s.duration));
    files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let limits = spans.get(i).copied().flatten().map(limits).unwrap_or_default();
            format!("file '{}'\n{limits}", f.replace('\\', "/").replace('\'', "'\\''"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(mode: CutMode, segs: &[(f64, f64)]) -> CutRequest {
        CutRequest {
            input: "/nonexistent-dir/My Clip.mp4".into(),
            segments: segs.iter().map(|&(start, end)| SegmentSpec { start, end, label: None, key: None }).collect(),
            streams: vec![0, 1],
            output_dir: None,
            container: None,
            mode,
            kinds: vec![],
            video: None,
            exact: false,
            rotate: 0,
        }
    }

    #[test]
    fn a_rotated_picture_needs_a_container_that_can_hold_it() {
        let mut r = req(CutMode::Merge, &[(0.0, 1.0), (2.0, 3.0)]);
        r.rotate = 90;
        assert_eq!(plan_cut(&r, &engine()).unwrap().rotate, 0, "there is no picture");
        r.video = Some(VideoOrder { codec: "h264".into(), b_frames: 0 });
        assert_eq!(plan_cut(&r, &engine()).unwrap().rotate, 90);
        r.container = Some("mkv".into());
        assert!(plan_cut(&r, &engine()).unwrap_err().message.contains("MP4"));
        r.rotate = 360;
        assert_eq!(plan_cut(&r, &engine()).unwrap().rotate, 0);
    }

    fn engine() -> Engine {
        Engine { program: "ffmpeg".into(), drops_packets: true }
    }

    #[test]
    fn formats_times() {
        assert_eq!(fmt_time(0.0), "0");
        assert_eq!(fmt_time(12.5), "12.5");
        assert_eq!(fmt_time(1.0 / 3.0), "0.333333");
        assert_eq!(fmt_time(-1.0), "0");
    }

    #[test]
    fn single_segment_is_one_stream_copy() {
        let p = plan_cut(&req(CutMode::Merge, &[(1.5, 10.0)]), &engine()).unwrap();
        assert_eq!(p.steps.len(), 1);
        let a = &p.steps[0].args;
        let joined = a.join(" ");
        assert!(joined.contains("-ss 1.5 -to 10 -i /nonexistent-dir/My Clip.mp4"));
        assert!(joined.contains("-map 0:0 -map 0:1"));
        assert!(joined.contains("-c copy -avoid_negative_ts make_zero"));
        assert!(joined.contains("-movflags +faststart"));
        assert!(p.outputs[0].ends_with("My Clip-cut.mp4"));
        assert_eq!(p.steps[0].duration, 8.5);
        assert!(p.commands[0].starts_with("ffmpeg -hide_banner"));
    }

    #[test]
    fn separate_segments_are_numbered() {
        let p = plan_cut(&req(CutMode::Separate, &[(0.0, 1.0), (2.0, 3.0), (4.0, 4.0)]), &engine()).unwrap();
        assert_eq!(p.outputs.len(), 2, "empty segments are dropped");
        assert!(p.outputs[0].ends_with("My Clip-cut-01.mp4"));
        assert!(p.outputs[1].ends_with("My Clip-cut-02.mp4"));
        assert!(p.temp_dir.is_none());
    }

    #[test]
    fn labels_become_part_of_separate_file_names() {
        let mut r = req(CutMode::Separate, &[(0.0, 1.0), (2.0, 3.0), (4.0, 5.0)]);
        r.segments[0].label = Some(" Intro: take 1/2 ".into());
        r.segments[2].label = Some("../..".into());
        let p = plan_cut(&r, &engine()).unwrap();
        assert!(p.outputs[0].ends_with("My Clip-cut-01-Intro take 1 2.mp4"));
        assert!(p.outputs[1].ends_with("My Clip-cut-02.mp4"));
        assert_eq!(p.outputs[2], "/nonexistent-dir/My Clip-cut-03.mp4", "separators never reach the path");

        r.segments.truncate(1);
        assert!(plan_cut(&r, &engine()).unwrap().outputs[0].ends_with("My Clip-cut-Intro take 1 2.mp4"));
    }

    #[test]
    fn labels_are_ignored_in_merged_output() {
        let mut r = req(CutMode::Merge, &[(0.0, 1.0), (2.0, 3.0)]);
        r.segments[0].label = Some("Intro".into());
        assert!(plan_cut(&r, &engine()).unwrap().outputs[0].ends_with("My Clip-cut.mp4"));
    }

    #[test]
    fn labels_are_optional_and_length_limited() {
        let seg: SegmentSpec = serde_json::from_str(r#"{"start": 0, "end": 1}"#).unwrap();
        assert!(seg.label.is_none());
        assert_eq!(label_part(None, 100), None);
        assert_eq!(label_part(Some(" ... "), 100), None);
        assert_eq!(label_part(Some("x"), 0), None);
        let long = label_part(Some(&"é".repeat(300)), 99).unwrap();
        assert_eq!(long, "é".repeat(49));
    }

    #[test]
    fn merged_segments_cut_then_concat() {
        let mut r = req(CutMode::Merge, &[(0.0, 1.0), (5.0, 7.0)]);
        r.container = Some(".MKV".into());
        r.output_dir = Some("/out".into());
        let p = plan_cut(&r, &engine()).unwrap();
        assert_eq!(p.steps.len(), 3);
        assert!(p.steps[0].temporary && p.steps[1].temporary && !p.steps[2].temporary);
        assert_eq!(p.outputs, vec!["/out/My Clip-cut.mkv".to_string()]);
        let list = p.steps[2].concat_list.as_ref().unwrap();
        assert_eq!(list.files.len(), 2);
        assert_eq!(p.steps[2].duration, 3.0);
        assert!(!p.steps[2].args.contains(&"-movflags".to_string()));
    }

    #[test]
    fn joined_parts_end_on_whole_frame_groups() {
        let mut r = req(CutMode::Merge, &[(0.0, 1.0), (5.0, 7.0)]);
        r.streams = vec![0, 1, 2];
        r.kinds = vec![StreamKind::Video, StreamKind::Audio, StreamKind::Subtitle];
        let p = plan_cut(&r, &engine()).unwrap();
        let args = |i: usize| p.steps[i].args.join(" ");
        const IN: &str = "-i /nonexistent-dir/My Clip.mp4";
        assert!(args(0).contains(&format!("-ss 0 -to 2 {IN} -map 0:0 -map 0:1 -map 0:2 ")));
        assert!(args(0).contains("-bsf:s noise=drop='gte(max(pts,dts),1/tb)'") && !args(0).contains("-bsf:a"));
        assert!(args(1).contains("-bsf:a noise=drop='gte(max(pts,dts),2/tb)'"), "nothing follows the last part");
        assert!(args(1).contains("-bsf:v noise=drop=") && args(1).contains("2/tb"));
        assert!(args(2).contains("-bsf:a noise=drop="));
        assert_eq!(p.steps[2].concat_list.as_ref().unwrap().trims, vec![PART_TRIM; 2]);

        let plain = plan_cut(&r, &Engine { drops_packets: false, ..engine() }).unwrap();
        assert!(plain.steps.iter().all(|s| !s.args.join(" ").contains("-bsf")));
        assert!(plain.steps[2].concat_list.as_ref().unwrap().trims.is_empty());
        assert!(plain.steps[0].args.join(" ").contains(&format!("-ss 0 -to 1 {IN} -map 0:0 -map 0:1 -map 0:2 ")));
        r.streams = vec![1];
        r.kinds = vec![StreamKind::Audio];
        assert!(!plan_cut(&r, &engine()).unwrap().steps[0].args.join(" ").contains("-to 2"), "audio alone ends on time");
    }

    #[test]
    fn copies_begin_at_the_known_keyframe() {
        let mut r = req(CutMode::Separate, &[(5.0, 7.0)]);
        r.segments[0].key = Some(4.5);
        let args = |r: &CutRequest| plan_cut(r, &engine()).unwrap().steps[0].args.join(" ");
        assert!(!args(&r).contains("-bsf"), "MP4 seeks to it by itself");
        r.input = "/v/a.mkv".into();
        assert!(args(&r).contains("-bsf:v noise=drop='lt(max(pts,dts),-0.501/tb)' -bsf:a noise=drop='lt(max(pts,dts)+duration/2,-0.501/tb)'"));
        r.segments[0].key = Some(6.0);
        assert!(!args(&r).contains("-bsf"));
    }

    #[test]
    fn rejects_empty_requests() {
        assert!(plan_cut(&req(CutMode::Separate, &[]), &engine()).is_err());
        let mut r = req(CutMode::Separate, &[(0.0, 1.0)]);
        r.streams.clear();
        assert!(plan_cut(&r, &engine()).is_err());
    }

    #[test]
    fn concat_list_escapes_quotes() {
        let files = ["/x/it's.mp4".into(), r"C:\v\a.mp4".into()];
        assert_eq!(concat_list_text(&files, &[]), "file '/x/it'\\''s.mp4'\nfile 'C:/v/a.mp4'\n");
        let timed = concat_list_text(&files, &[Some(JoinSpan { outpoint: 2.0, duration: 1.9 }), None]);
        assert_eq!(timed, "file '/x/it'\\''s.mp4'\noutpoint 2\nduration 1.9\nfile 'C:/v/a.mp4'\n");
    }

    #[test]
    fn exact_cuts_know_their_streams() {
        let mut r = req(CutMode::Merge, &[(1.0, 2.0), (3.0, 4.0)]);
        assert!(plan_cut(&r, &engine()).unwrap().steps[0].exact.is_none());
        r.exact = true;
        assert!(plan_cut(&r, &engine()).unwrap().steps[0].exact.is_none(), "the kinds of the streams are missing");
        r.kinds = vec![StreamKind::Video, StreamKind::Audio];
        let steps = plan_cut(&r, &engine()).unwrap().steps;
        let part = |i: usize| steps[i].exact.as_ref().unwrap();
        assert_eq!((part(0).start, part(1).end, part(1).streams[1]), (1.0, 4.0, (1, StreamKind::Audio)));
        assert!(part(0).part.unwrap().followed && !part(1).part.unwrap().followed);
        assert!(steps[2].exact.is_none());
        assert!(!steps[0].args.is_empty(), "ready for when it cannot be exact");
    }
}
