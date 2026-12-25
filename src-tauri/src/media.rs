//! ffprobe wrappers: container/stream inspection, keyframe indexing, and
//! single-frame grabs for containers the webview cannot play.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{ApiError, ApiResult};
use crate::{paths, plan, process, rotate};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StreamKind {
    Video,
    Audio,
    Subtitle,
    Data,
    Attachment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamTrack {
    pub index: u32,
    pub kind: StreamKind,
    pub codec: String,
    pub codec_long: String,
    pub profile: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Clockwise rotation the player applies: 0, 90, 180 or 270.
    pub rotation: u32,
    /// Size on screen, after rotation and pixel aspect ratio.
    pub display_width: Option<u32>,
    pub display_height: Option<u32>,
    pub fps: Option<f64>,
    pub time_base: Option<String>,
    pub color_space: Option<String>,
    pub color_transfer: Option<String>,
    pub pix_fmt: Option<String>,
    pub channels: Option<u32>,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_rate: Option<u64>,
    pub is_default: bool,
    /// Embedded cover art (reported by ffprobe as a video stream).
    pub attached_pic: bool,
    /// How many frames a decoder has to hold back to show them in order; 0
    /// means that the video has no B-frames.
    #[serde(default)]
    pub b_frames: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct MediaInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub duration: f64,
    pub start_time: f64,
    pub format_name: String,
    pub format_long: String,
    pub bit_rate: Option<u64>,
    pub streams: Vec<StreamTrack>,
}

fn num<T: std::str::FromStr>(v: &Value) -> Option<T> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.to_string().parse().ok(),
        _ => None,
    }
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty() && *s != "und").map(str::to_string)
}

/// `30000/1001` → 29.97; `0/0` → None.
pub fn parse_rate(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (n > 0.0 && d > 0.0).then_some(n / d)
}

/// Clockwise rotation from the display matrix (or the old `rotate` tag).
fn rotation(s: &Value) -> u32 {
    let matrix = s["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| num::<f64>(&d["rotation"])));
    let clockwise = matrix.map(|r| -r).or_else(|| num(&s["tags"]["rotate"])).unwrap_or(0.0);
    ((clockwise / 90.0).round() as i64).rem_euclid(4) as u32 * 90
}

/// Width and height as shown on screen.
fn display_size(s: &Value, rotation: u32) -> Option<(u32, u32)> {
    let (w, h): (u32, u32) = (num(&s["width"])?, num(&s["height"])?);
    let sar = s["sample_aspect_ratio"].as_str().and_then(|r| parse_rate(&r.replace(':', "/"))).unwrap_or(1.0);
    let w = (f64::from(w) * sar).round() as u32;
    Some(if rotation % 180 == 90 { (h, w) } else { (w, h) })
}

pub fn parse_probe(path: &str, json: &Value) -> MediaInfo {
    let format = &json["format"];
    let streams = json["streams"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|s| {
            let kind = match s["codec_type"].as_str().unwrap_or_default() {
                "video" => StreamKind::Video,
                "audio" => StreamKind::Audio,
                "subtitle" => StreamKind::Subtitle,
                "attachment" => StreamKind::Attachment,
                _ => StreamKind::Data,
            };
            let fps = if kind == StreamKind::Video {
                s["avg_frame_rate"].as_str().and_then(parse_rate).or_else(|| s["r_frame_rate"].as_str().and_then(parse_rate))
            } else {
                None
            };
            let rotation = rotation(s);
            let display = display_size(s, rotation);
            StreamTrack {
                rotation,
                display_width: display.map(|d| d.0),
                display_height: display.map(|d| d.1),
                time_base: text(&s["time_base"]),
                color_space: text(&s["color_space"]).filter(|v| v != "unknown"),
                color_transfer: text(&s["color_transfer"]).filter(|v| v != "unknown"),
                index: num(&s["index"]).unwrap_or(0),
                codec: s["codec_name"].as_str().unwrap_or("unknown").to_string(),
                codec_long: s["codec_long_name"].as_str().unwrap_or_default().to_string(),
                profile: text(&s["profile"]),
                language: text(&s["tags"]["language"]),
                title: text(&s["tags"]["title"]),
                width: num(&s["width"]),
                height: num(&s["height"]),
                fps,
                pix_fmt: text(&s["pix_fmt"]),
                channels: num(&s["channels"]),
                channel_layout: text(&s["channel_layout"]),
                sample_rate: num(&s["sample_rate"]),
                bit_rate: num(&s["bit_rate"]),
                is_default: s["disposition"]["default"].as_i64() == Some(1),
                attached_pic: s["disposition"]["attached_pic"].as_i64() == Some(1),
                b_frames: num(&s["has_b_frames"]).unwrap_or(0),
                kind,
            }
        })
        .collect();
    MediaInfo {
        path: path.to_string(),
        name: Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        size: num(&format["size"]).unwrap_or(0),
        duration: num(&format["duration"]).unwrap_or(0.0),
        start_time: num(&format["start_time"]).unwrap_or(0.0),
        format_name: format["format_name"].as_str().unwrap_or_default().to_string(),
        format_long: format["format_long_name"].as_str().unwrap_or_default().to_string(),
        bit_rate: num(&format["bit_rate"]),
        streams,
    }
}

pub async fn probe_json(ffprobe: &Path, path: &str) -> ApiResult<Value> {
    let mut cmd = process::command(ffprobe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams", "--"]).arg(path);
    let out = cmd.output().await.map_err(|e| ApiError::new(format!("could not run ffprobe: {e}")))?;
    if !out.status.success() {
        let log = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(ApiError::with_code("ffprobe could not read this file", "ffprobe").details(log));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| ApiError::new(format!("unexpected ffprobe output: {e}")))
}

pub async fn probe(ffprobe: &Path, path: &str) -> ApiResult<MediaInfo> {
    let info = parse_probe(path, &probe_json(ffprobe, path).await?);
    if info.streams.is_empty() {
        return Err(ApiError::new("no audio or video streams found"));
    }
    Ok(info)
}

/// Where the video of a file starts and ends, relative to the file's own start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoSpan {
    /// Time stamp of the file's own start.
    pub origin: f64,
    pub start: f64,
    pub end: f64,
    /// Length of the whole file.
    pub file: f64,
}

/// `00:00:02.067000000` → 2.067.
fn parse_clock(s: &str) -> Option<f64> {
    s.split(':').try_fold(0.0, |total, part| part.parse::<f64>().ok().map(|v| total * 60.0 + v))
}

fn parse_video_span(json: &Value) -> Option<VideoSpan> {
    let origin: f64 = num(&json["format"]["start_time"]).unwrap_or(0.0);
    let v = json["streams"]
        .as_array()?
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1))?;
    let start = num::<f64>(&v["start_time"])?;
    // Matroska has no stream duration, but its writers tag where each stream ends.
    let end = num::<f64>(&v["duration"]).map(|d| start + d).or_else(|| parse_clock(v["tags"]["DURATION"].as_str()?))?;
    Some(VideoSpan { origin, start: start - origin, end: end - origin, file: num(&json["format"]["duration"])? })
}

/// Limits for one file in a concat list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JoinSpan {
    /// Time stamp from which on packets are left out.
    pub outpoint: f64,
    /// Time until the next file starts.
    pub duration: f64,
}

/// Limits so that the first frame of each file directly follows the last one of
/// the file before. The concat demuxer would otherwise wait for the longest
/// stream, which leaves a short freeze at every join. `None` keeps that default:
/// for files without video, or with more audio around it than `trims` allows to
/// drop.
pub fn join_spans(spans: &[Option<VideoSpan>], trims: &[f64]) -> Vec<Option<JoinSpan>> {
    let small = |t: f64, i: usize| (-0.05..trims.get(i).copied().unwrap_or(0.0)).contains(&t);
    (0..spans.len())
        .map(|i| {
            let (a, b) = (spans[i]?, (*spans.get(i + 1)?)?);
            let fits = small(a.file - a.end, i) && small(b.start, i + 1) && a.end > b.start;
            fits.then_some(JoinSpan { outpoint: a.origin + a.end, duration: a.end - b.start })
        })
        .collect()
}

/// `ends` has the time stamps at which the video of some files ends, where the file
/// itself does not say it exactly.
pub async fn measure_joins(ffprobe: &Path, files: &[String], trims: &[f64], ends: &HashMap<String, f64>) -> ApiResult<Vec<Option<JoinSpan>>> {
    let mut spans = Vec::with_capacity(files.len());
    for f in files {
        let span = parse_video_span(&probe_json(ffprobe, f).await?);
        spans.push(span.map(|s| VideoSpan { end: ends.get(f).map_or(s.end, |end| end - s.origin), ..s }));
    }
    Ok(join_spans(&spans, trims))
}

/// Whether the first picture in an Annex B stream is a keyframe that frames
/// around it still depend on (H.264 recovery point, HEVC CRA) rather than a
/// full decoder reset. `None` when the stream holds no picture.
fn is_open_keyframe(codec: &str, data: &[u8]) -> Option<bool> {
    let nals = data.windows(4).filter(|w| w[..3] == [0, 0, 1]).map(|w| w[3]);
    match codec {
        "h264" => nals.map(|b| b & 0x1f).find(|t| (1..=5).contains(t)).map(|t| t != 5),
        "hevc" => nals.map(|b| b >> 1 & 0x3f).find(|t| *t < 32).map(|t| !(16..=20).contains(&t)),
        _ => None,
    }
}

/// Whether the keyframe at `time` cannot start a clip cleanly in the middle of a
/// joined file. Only H.264 and HEVC have such keyframes in practice.
pub async fn open_gop(ffmpeg: &Path, path: &str, codec: &str, time: f64) -> ApiResult<bool> {
    if codec != "h264" && codec != "hevc" {
        return Ok(false);
    }
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-ss", &plan::fmt_time(time), "-i"]).arg(path);
    cmd.args(["-map", "0:V:0", "-c", "copy", "-frames:v", "1", "-bsf:v", &format!("{codec}_mp4toannexb"), "-f", codec, "pipe:1"]);
    let out = cmd.output().await.map_err(|e| ApiError::new(format!("could not run ffmpeg: {e}")))?;
    Ok(is_open_keyframe(codec, &out.stdout).unwrap_or(false))
}

/// A JPEG data URL of the frame at `time`, scaled to `height` pixels.
pub async fn grab_frame(ffmpeg: &Path, path: &str, time: f64, height: u32) -> ApiResult<String> {
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-ss"])
        .arg(format!("{:.3}", time.max(0.0)))
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-an", "-sn", "-vf"])
        .arg(format!("scale=-2:{}", height.clamp(90, 1080)))
        .args(["-f", "image2pipe", "-c:v", "mjpeg", "-q:v", "4", "pipe:1"]);
    let out = cmd.output().await.map_err(|e| ApiError::new(format!("could not run ffmpeg: {e}")))?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err(ApiError::new("could not render a frame at this position")
            .details(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&out.stdout)))
}

/// `Clip-frame-00.01.02.500.png` in the output folder (no colons: Windows
/// does not allow them), numbered if it already exists.
fn frame_path(input: &Path, time: f64, output_dir: Option<&str>) -> PathBuf {
    let ms = (time.max(0.0) * 1000.0).round() as u64;
    let stamp = format!("{:02}.{:02}.{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    let name = format!("{}-frame-{stamp}", paths::file_stem(input));
    plan::unique_path(&plan::output_dir(output_dir, input), &name, "png", &mut HashSet::new())
}

/// Save the first frame at or after `seek` as a full-resolution PNG. Past the
/// last frame (audio often runs longer than video) the last one is saved.
pub async fn save_frame(ffmpeg: &Path, path: &str, stream: u32, seek: f64, time: f64, output_dir: Option<&str>, rotate: u32) -> ApiResult<String> {
    let out = frame_path(Path::new(path), time, output_dir);
    if let Some(dir) = out.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let mut log = String::new();
    // Second try: decode the last seconds, overwriting the image until the end.
    let attempts = [["-ss".to_string(), plan::fmt_time(seek)], ["-sseof".to_string(), "-5".to_string()]];
    for (i, from) in attempts.iter().enumerate() {
        let mut cmd = process::command(ffmpeg);
        cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-y"]).args(from).arg("-i").arg(path);
        cmd.args(["-map", &format!("0:{stream}")]);
        let turn = rotate::filter(rotate).trim_end_matches(',');
        if !turn.is_empty() {
            cmd.args(["-vf", turn]);
        }
        if i == 0 {
            cmd.args(["-frames:v", "1"]);
        }
        cmd.args(["-update", "1", "-f", "image2", "-c:v", "png"]).arg(&out);
        let res = cmd.output().await.map_err(|e| ApiError::new(format!("could not run ffmpeg: {e}")))?;
        log = String::from_utf8_lossy(&res.stderr).trim().to_string();
        if res.status.success() && out.exists() {
            return Ok(out.to_string_lossy().into_owned());
        }
    }
    // Never leave a half-written image behind; `out` did not exist before.
    let _ = tokio::fs::remove_file(&out).await;
    Err(ApiError::new("could not save the frame at this position").details(log))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_rates() {
        assert!((parse_rate("30000/1001").unwrap() - 29.97).abs() < 0.01);
        assert_eq!(parse_rate("25/1"), Some(25.0));
        assert_eq!(parse_rate("0/0"), None);
    }

    #[test]
    fn names_saved_frames() {
        let p = frame_path(Path::new("/nonexistent-dir/My Clip.mp4"), 3723.4996, None);
        assert_eq!(p, Path::new("/nonexistent-dir/My Clip-frame-01.02.03.500.png"));
        let p = frame_path(Path::new("/nonexistent-dir/a.mkv"), 0.0, Some("/out"));
        assert_eq!(p, Path::new("/out/a-frame-00.00.00.000.png"));
    }

    #[test]
    fn reads_rotation_and_display_size() {
        let j = json!({"streams": [
            {"index": 0, "codec_type": "video", "width": 1920, "height": 1080, "time_base": "1/600", "side_data_list": [{"rotation": -90}]},
            {"index": 1, "codec_type": "video", "width": 720, "height": 576, "sample_aspect_ratio": "64:45", "color_space": "unknown", "tags": {"rotate": "180"}},
            {"index": 2, "codec_type": "video", "width": 640, "height": 360, "sample_aspect_ratio": "0:1", "color_space": "bt709"}
        ]});
        let s = parse_probe("/x/a.mov", &j).streams;
        assert_eq!((s[0].rotation, s[0].display_width, s[0].display_height), (90, Some(1080), Some(1920)));
        assert_eq!(s[0].time_base.as_deref(), Some("1/600"));
        assert_eq!((s[1].rotation, s[1].display_width, s[1].display_height), (180, Some(1024), Some(576)));
        assert_eq!(s[1].color_space, None);
        assert_eq!((s[2].rotation, s[2].display_width), (0, Some(640)));
        assert_eq!(s[2].color_space.as_deref(), Some("bt709"));
    }

    #[test]
    fn reads_where_the_video_ends() {
        let ts = json!({"streams": [{"codec_type": "audio"}, {"codec_type": "video", "start_time": "1.466667", "duration": "2.0"}],
            "format": {"start_time": "1.4", "duration": "2.1"}});
        let s = parse_video_span(&ts).unwrap();
        assert_eq!(s.origin, 1.4);
        assert!((s.start - 0.066667).abs() < 1e-9 && (s.end - 2.066667).abs() < 1e-9);
        let mkv = json!({"streams": [{"codec_type": "video", "start_time": "0.067", "tags": {"DURATION": "00:01:02.067000000"}}],
            "format": {"start_time": "0.0", "duration": "62.088"}});
        assert_eq!(parse_video_span(&mkv).unwrap(), VideoSpan { origin: 0.0, start: 0.067, end: 62.067, file: 62.088 });
        assert_eq!(parse_video_span(&json!({"streams": [{"codec_type": "audio"}], "format": {"duration": "3"}})), None);
    }

    #[test]
    fn tells_keyframe_types_apart() {
        assert_eq!(is_open_keyframe("h264", &[0, 0, 0, 1, 0x67, 9, 0, 0, 1, 0x65, 1]), Some(false));
        assert_eq!(is_open_keyframe("h264", &[0, 0, 0, 1, 0x06, 9, 0, 0, 1, 0x41, 1]), Some(true));
        assert_eq!(is_open_keyframe("hevc", &[0, 0, 0, 1, 0x40, 1, 0, 0, 1, 0x2a, 1]), Some(true));
        assert_eq!(is_open_keyframe("hevc", &[0, 0, 1, 0x26, 1]), Some(false));
        assert_eq!(is_open_keyframe("hevc", &[]), None);
    }

    #[test]
    fn joins_at_the_end_of_the_video() {
        let span = |start, end, file| Some(VideoSpan { origin: 1.0, start, end, file });
        let spans = [span(0.0, 2.0, 2.2), span(0.1, 3.0, 3.0), None, span(0.0, 1.0, 9.0), span(0.0, 1.0, 1.0)];
        let d = join_spans(&spans, &[1.5; 5]);
        assert_eq!(d, vec![Some(JoinSpan { outpoint: 3.0, duration: 1.9 }), None, None, None, None], "audio-only files and long audio tails keep their length");
        assert_eq!(join_spans(&spans, &[0.1; 5]), vec![None; 5]);
    }

    #[test]
    fn parses_probe_json() {
        let j = json!({
            "streams": [
                {"index": 0, "codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080,
                 "avg_frame_rate": "30000/1001", "disposition": {"default": 1, "attached_pic": 0}},
                {"index": 1, "codec_type": "audio", "codec_name": "aac", "channels": 2, "sample_rate": "48000",
                 "tags": {"language": "eng"}, "disposition": {"default": 1}},
                {"index": 2, "codec_type": "subtitle", "codec_name": "subrip", "tags": {"language": "und"}}
            ],
            "format": {"format_name": "matroska,webm", "duration": "12.5", "size": "1000", "start_time": "0.000000"}
        });
        let info = parse_probe("/x/clip.mkv", &j);
        assert_eq!(info.name, "clip.mkv");
        assert_eq!(info.duration, 12.5);
        assert_eq!(info.streams.len(), 3);
        assert_eq!(info.streams[0].kind, StreamKind::Video);
        assert_eq!(info.streams[0].width, Some(1920));
        assert_eq!(info.streams[1].sample_rate, Some(48000));
        assert_eq!(info.streams[1].language.as_deref(), Some("eng"));
        assert_eq!(info.streams[2].language, None);
        assert!(info.streams[0].is_default);
    }
}
