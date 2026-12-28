//! Corrected captions: reading them from an .srt or .vtt file or from the video,
//! and saving them as an .srt file, as a track, or drawn into the picture.
//!
//! The video that was opened is never changed; a track and drawn captions go into
//! a copy. Drawing needs the picture encoded again, the sound is copied where the
//! file type allows it.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::captions::{Captions, Cue};
use crate::error::{ApiError, ApiResult};
use crate::media::{MediaInfo, StreamKind, StreamTrack};
use crate::plan::{self, path_str, s, Engine, Plan, Step};
use crate::tools::Tools;
use crate::{paths, process};

/// The font the captions are drawn with. The window shows the same one, so the
/// preview fits, and it does not matter what is installed. Other scripts than
/// Latin, Greek and Cyrillic come from the system.
const FONT: &[u8] = include_bytes!("../../assets/fonts/captions.ttf");
const FONT_NAME: &str = "Smithy Captions";
/// Height of a line of that font for a letter size of 1.
const FONT_LINE: f64 = (1984.0 + 494.0) / 2048.0;

/// An hour of speech has about a hundred kilobytes.
const MAX_FILE: u64 = 20 << 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edited {
    /// Two-letter code, or `und` if nobody knows.
    pub language: String,
    pub cues: Vec<Line>,
}

impl From<Captions> for Edited {
    fn from(c: Captions) -> Self {
        Edited { language: c.language, cues: c.cues.into_iter().map(|c| Line { start: c.start, end: c.end, text: c.text }).collect() }
    }
}

impl Edited {
    /// What can be saved: in order, without empty captions and empty lines, which
    /// would end a caption early in an .srt file.
    fn checked(&self) -> ApiResult<Captions> {
        let mut cues: Vec<Cue> = self
            .cues
            .iter()
            .filter(|c| c.start.is_finite() && c.end.is_finite() && c.end > c.start && c.end > 0.0)
            .map(|c| Cue { start: c.start.max(0.0), end: c.end, text: c.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n") })
            .filter(|c| !c.text.is_empty())
            .collect();
        if cues.is_empty() {
            return Err(ApiError::new("there are no captions to save"));
        }
        cues.sort_by(|a, b| a.start.total_cmp(&b.start));
        Ok(Captions { language: self.language.clone(), cues })
    }
}

// ----------------------------------------------------------------- reading

/// Where captions came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Origin {
    File { path: String },
    Track { index: u32 },
}

#[derive(Debug, Serialize)]
pub struct Found {
    #[serde(flatten)]
    pub captions: Edited,
    pub origin: Origin,
}

/// `01:02:03,400`, also with a point or without hours.
fn parse_time(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    parts.iter().try_fold(0.0, |sum, p| {
        let n: f64 = p.trim().replace(',', ".").parse().ok()?;
        (n.is_finite() && n >= 0.0).then_some(sum * 60.0 + n)
    })
}

fn parse_times(line: &str) -> Option<(f64, f64)> {
    let (from, to) = line.split_once("-->")?;
    // WebVTT and some programs write the position after the times.
    Some((parse_time(from)?, parse_time(to.split_whitespace().next()?)?))
}

/// Reads SubRip and WebVTT. What cannot be understood is left out.
fn parse(text: &str) -> Vec<Line> {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let mut cues = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let times = parse_times(lines[i]);
        i += 1;
        let Some((start, end)) = times else { continue };
        let from = i;
        // Some files have no empty line between two captions.
        while i < lines.len() && !lines[i].trim().is_empty() && parse_times(lines[i]).is_none() {
            i += 1;
        }
        let numbered = i < lines.len() && !lines[i].trim().is_empty() && i > from && lines[i - 1].trim().parse::<u32>().is_ok();
        let text = lines[from..i - usize::from(numbered)].join("\n").trim().to_string();
        if end > start && !text.is_empty() {
            cues.push(Line { start, end, text });
        }
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    cues
}

/// Text in UTF-8, UTF-16 or, as older Windows programs write it, Windows-1252.
fn decode(bytes: &[u8]) -> String {
    let utf16 = |bytes: &[u8], unit: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes.as_chunks::<2>().0.iter().map(|b| unit(*b)).collect::<Vec<_>>());
    match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => bytes.iter().map(|b| windows_1252(*b)).collect(),
        },
    }
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xa0).contains(&b) { HIGH[usize::from(b - 0x80)] } else { char::from(b) }
}

pub fn read_file(path: &Path) -> ApiResult<Vec<Line>> {
    let unreadable = |e: std::io::Error| ApiError::new(format!("could not open the captions: {e}"));
    if fs::metadata(path).map_err(unreadable)?.len() > MAX_FILE {
        return Err(ApiError::new("this file is too large for captions"));
    }
    let cues = parse(&decode(&fs::read(path).map_err(unreadable)?));
    if cues.is_empty() {
        return Err(ApiError::new("no captions were found in this file"));
    }
    Ok(cues)
}

/// The two-letter code of a language tag in a file.
fn short_language(tag: Option<&str>) -> String {
    let known = |t: &str| crate::captions::languages().iter().map(|(code, _)| *code).find(|code| *code == t || crate::captions::track_language(code) == t);
    let tag = match tag {
        Some("ger") => Some("deu"),
        Some("fre") => Some("fra"),
        other => other,
    };
    tag.and_then(known).unwrap_or("und").to_string()
}

/// Subtitle tracks that are text; the others are pictures.
fn is_text(t: &StreamTrack) -> bool {
    t.kind == StreamKind::Subtitle && matches!(t.codec.as_str(), "mov_text" | "subrip" | "srt" | "webvtt" | "ass" | "ssa" | "text")
}

/// The captions that belong to a video: the .srt file with its name, or the last
/// text track in it, which is where this app puts its own.
pub async fn find(tools: &Tools, info: &MediaInfo) -> Option<Found> {
    let track = info.streams.iter().rfind(|t| is_text(t));
    let srt = Path::new(&info.path).with_extension("srt");
    if let Ok(cues) = read_file(&srt) {
        let language = short_language(None);
        return Some(Found { captions: Edited { language, cues }, origin: Origin::File { path: path_str(&srt) } });
    }
    let track = track?;
    let mut cmd = process::command(&tools.ffmpeg);
    cmd.args(["-nostdin", "-v", "error", "-i", &info.path, "-map", &format!("0:{}", track.index), "-c:s", "srt", "-f", "srt", "-"]);
    let out = cmd.stderr(Stdio::null()).output().await.ok()?;
    let cues = parse(&String::from_utf8_lossy(&out.stdout));
    (!cues.is_empty()).then(|| Found { captions: Edited { language: short_language(track.language.as_deref()), cues }, origin: Origin::Track { index: track.index } })
}

// ------------------------------------------------------------------ saving

/// Writes an .srt file: over `target`, which is the one that is being edited, or a
/// new one next to the video. Returns its path.
pub fn save_file(video: &Path, target: Option<&Path>, captions: &Edited) -> ApiResult<PathBuf> {
    let text = captions.checked()?;
    let Some(target) = target.filter(|t| paths::extension(t) == "srt") else {
        return text.save_next_to(video).map_err(|e| ApiError::new(e.to_string()));
    };
    let new = target.with_file_name(format!(".cut-forge-{}.srt", uuid::Uuid::new_v4().simple()));
    fs::write(&new, text.to_srt()).and_then(|()| fs::rename(&new, target)).map_err(|e| {
        let _ = fs::remove_file(&new);
        ApiError::new(format!("could not save the captions: {e}"))
    })?;
    Ok(target.to_path_buf())
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// A subtitle track that can be switched off.
    Track,
    /// Drawn into the picture.
    Burn,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    Small,
    Medium,
    Large,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Style {
    pub size: Size,
    /// At the top of the picture and not at the bottom.
    pub top: bool,
    /// On a dark box and not with an outline.
    #[serde(rename = "box")]
    pub boxed: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    pub input: String,
    pub captions: Edited,
    pub how: How,
    pub style: Style,
    /// The subtitle track the captions came from; the new one takes its place.
    #[serde(default)]
    pub track: Option<u32>,
    pub output_dir: Option<String>,
}

/// The new file with the captions in it; never one that exists.
fn output(request: &Request, ext: &str) -> PathBuf {
    let input = Path::new(&request.input);
    let dir = plan::output_dir(request.output_dir.as_deref(), input);
    plan::unique_path(&dir, &format!("{}-captions", paths::file_stem(input)), ext, &mut HashSet::new())
}

/// Copy the video with the captions as a track. Returns the new file.
pub async fn save_track(tools: &Tools, request: &Request, cancel: &tokio_util::sync::CancellationToken) -> ApiResult<PathBuf> {
    let text = request.captions.checked()?;
    let input = Path::new(&request.input);
    let ext = match paths::extension(input).as_str() {
        e @ ("mp4" | "m4v" | "mov" | "mkv" | "webm") => e.to_string(),
        _ => "mkv".into(),
    };
    let out = output(request, &ext);
    fs::create_dir_all(out.parent().unwrap_or(Path::new(".")))?;
    let instead = request.track.map(|t| t as usize);
    crate::subtitles::copy_with_track(tools, &request.input, &text, instead, &out, cancel).await?;
    Ok(out)
}

/// Whether this ffmpeg can draw captions at all.
pub async fn can_burn(tools: &Tools) -> bool {
    let mut cmd = process::command(&tools.ffmpeg);
    let help = cmd.args(["-hide_banner", "-h", "filter=subtitles"]).output().await;
    help.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("fontsdir"))
}

/// Encode the picture again with the captions in it.
pub fn plan_burn(request: &Request, info: &MediaInfo, engine: &Engine) -> ApiResult<Plan> {
    let text = request.captions.checked()?;
    let video = info.streams.iter().find(|t| t.kind == StreamKind::Video && !t.attached_pic).ok_or_else(|| ApiError::new("there is no picture to draw captions into"))?;
    let size = (video.display_width.or(video.width).unwrap_or(1920) & !1, video.display_height.or(video.height).unwrap_or(1080) & !1);
    let source = paths::extension(Path::new(&request.input));
    let ext = if matches!(source.as_str(), "mp4" | "m4v" | "mov" | "mkv") { source } else { "mp4".into() };
    let out = output(request, &ext);

    let tmp = paths::new_temp_dir();
    let ass = tmp.join("captions.ass");
    // On its own, as every file in there is tried as a font.
    let fonts = tmp.join("fonts");
    fs::create_dir_all(&fonts)?;
    if let Err(e) = fs::write(&ass, to_ass(&text, size, request.style)).and_then(|()| fs::write(fonts.join("captions.ttf"), FONT)) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e.into());
    }

    // HDR would lose its colors in H.264 with 8 bits.
    let hdr = matches!(video.color_transfer.as_deref(), Some("smpte2084" | "arib-std-b67"));
    let filter = format!(
        "scale=trunc(iw*sar/2)*2:trunc(ih/2)*2,setsar=1,subtitles=filename={}:fontsdir={},format={}",
        filter_value(&path_str(&ass)),
        filter_value(&path_str(&fonts)),
        if hdr { "yuv420p10le" } else { "yuv420p" },
    );
    let mut args = plan::base_args();
    args.extend([s("-i"), request.input.clone(), s("-map"), format!("0:{}", video.index), s("-map"), s("0:a?"), s("-vf"), filter]);
    if hdr {
        args.extend([s("-c:v"), s("libx265"), s("-preset"), s("medium"), s("-crf"), s("20"), s("-x265-params"), s("log-level=error")]);
    } else {
        args.extend([s("-c:v"), s("libx264"), s("-preset"), s("medium"), s("-crf"), s("18")]);
    }
    if plan::is_mp4(&ext) {
        args.extend([s("-tag:v"), s(if hdr { "hvc1" } else { "avc1" })]);
    }
    for (i, track) in info.streams.iter().filter(|t| t.kind == StreamKind::Audio).enumerate() {
        let fits = match ext.as_str() {
            "mkv" => true,
            "mov" if track.codec.starts_with("pcm_") => true,
            _ => matches!(track.codec.as_str(), "aac" | "mp3" | "ac3" | "eac3" | "alac"),
        };
        args.extend([format!("-c:a:{i}"), s(if fits { "copy" } else { "aac" })]);
        if !fits {
            args.extend([format!("-b:a:{i}"), s(if track.channels.unwrap_or(2) > 2 { "384k" } else { "192k" })]);
        }
    }
    args.extend(plan::muxer_args(&ext));
    let output = path_str(&out);
    args.push(output.clone());
    let label = "Drawing the captions into the picture".to_string();
    let duration = info.duration;
    let step = Step { label, args, output, duration, weight: duration, concat_list: None, temporary: false, exact: None };
    Ok(plan::finish(vec![step], Some(tmp), engine))
}

/// A path as the value of a filter option: once for the option, once for the graph.
fn filter_value(path: &str) -> String {
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
    let escape = |text: &str, special: &str| {
        text.chars().fold(String::new(), |mut out, c| {
            if special.contains(c) {
                out.push('\\');
            }
            out.push(c);
            out
        })
    };
    escape(&escape(&path, r"\':"), r"\'[],;")
}

/// The captions as an ASS script for a picture of this size. CaptionPlayer.tsx
/// shows the same sizes and places.
fn to_ass(captions: &Captions, (w, h): (u32, u32), style: Style) -> String {
    let short = f64::from(w.min(h));
    let em = short
        * match style.size {
            Size::Small => 0.042,
            Size::Medium => 0.054,
            Size::Large => 0.07,
        };
    let (border, outline, shadow) = if style.boxed { (4, 0.0, em * 0.22) } else { (1, em * 0.075, 0.0) };
    let style = format!(
        "Style: Default,{FONT_NAME},{:.2},&H00FFFFFF,&H00FFFFFF,&H00000000,&H40000000,0,0,0,0,100,100,0,0,{border},{outline:.2},{shadow:.2},{},{side},{side},{},1",
        em * FONT_LINE,
        if style.top { 8 } else { 2 },
        (f64::from(h) * 0.05).round(),
        side = (f64::from(w) * 0.05).round(),
    );
    let time = |t: f64| {
        let cs = (t * 100.0).round() as u64;
        format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
    };
    let events: String = captions.cues.iter().map(|c| format!("Dialogue: 0,{},{},Default,,0,0,0,,{}\n", time(c.start), time(c.end), ass_text(&c.text))).collect();
    format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\nScaledBorderAndShadow: yes\nYCbCr Matrix: None\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n{style}\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n{events}"
    )
}

/// Italics, bold and underlining stay, other tags of .srt files are left out, and
/// nothing in the text can be taken for a command.
fn ass_text(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let tag = match c {
            '<' => rest.find('>').map(|end| (&rest[1..end], end + 1)).filter(|(t, _)| is_tag(t)),
            '{' if rest.starts_with("{\\") => rest.find('}').map(|end| ("", end + 1)),
            _ => None,
        };
        if let Some((name, length)) = tag {
            match name.to_ascii_lowercase().as_str() {
                t @ ("i" | "b" | "u") => out += &format!("{{\\{t}1}}"),
                t @ ("/i" | "/b" | "/u") => out += &format!("{{\\{}0}}", &t[1..]),
                _ => {}
            }
            rest = &rest[length..];
            continue;
        }
        match c {
            '\n' => out.push_str("\\N"),
            // An invisible character keeps the next letter from becoming a command.
            '\\' => out.push_str("\\\u{2060}"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            c => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn is_tag(inside: &str) -> bool {
    let name = inside.trim_start_matches('/').split([' ', '.', '=']).next().unwrap_or_default().to_ascii_lowercase();
    matches!(name.as_str(), "i" | "b" | "u" | "s" | "font" | "c" | "v")
}

// ------------------------------------------------------------------ drafts

/// Where unsaved captions are kept, per video like the segments.
pub fn drafts_dir() -> PathBuf {
    paths::sessions_dir().join("captions")
}

pub fn load_draft(video: &str) -> Option<Value> {
    crate::project::load_session(&drafts_dir(), video).filter(|s| !s.changed).map(|s| s.data)
}

#[cfg(test)]
#[path = "caption_editor_tests.rs"]
mod tests;
