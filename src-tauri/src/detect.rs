//! Finds places to split a file: scene changes, black sections and silence.
//! ffmpeg decodes the stream into an analysis filter and nothing is written.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::error::{ApiError, ApiResult};
use crate::jobs::parse_progress_time;
use crate::plan::fmt_time;
use crate::process;

const LOG_LINES: usize = 40;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Detector {
    /// `threshold` is the picture difference that counts as a new scene, 0..1.
    Scene { threshold: f64 },
    /// Black picture lasting at least `min_duration` seconds.
    Black { min_duration: f64 },
    /// Audio quieter than `level_db` for at least `min_duration` seconds.
    Silence { level_db: f64, min_duration: f64 },
}

#[derive(Debug, Clone, Deserialize)]
pub struct DetectRequest {
    pub input: String,
    /// Absolute ffprobe index of the stream to analyse.
    pub stream: u32,
    /// Time stamp of the start of the file.
    pub start_time: f64,
    pub duration: f64,
    pub detector: Detector,
}

/// A detected section in seconds from the start of the file. Scene changes are
/// points: `start == end`.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Range {
    pub start: f64,
    pub end: f64,
}

impl Detector {
    fn label(&self) -> &'static str {
        match self {
            Detector::Scene { .. } => "Looking for scene changes",
            Detector::Black { .. } => "Looking for black sections",
            Detector::Silence { .. } => "Looking for silence",
        }
    }

    /// Filter arguments. Pictures are scaled down first, which is much faster
    /// and makes the scene score less sensitive to noise.
    fn filter(&self) -> [String; 2] {
        let (flag, graph) = match *self {
            // Microsecond time base: the integer `pts` printed by `metadata`
            // is exact, while `pts_time` may be rounded to six digits.
            Detector::Scene { threshold } => (
                "-vf",
                format!("scale=320:-2,settb=AVTB,select='gt(scene,{})',metadata=print", fmt_time(threshold.clamp(0.01, 1.0))),
            ),
            Detector::Black { min_duration } => ("-vf", format!("scale=320:-2,blackdetect=d={}:pix_th=0.10", fmt_time(min_duration.max(0.04)))),
            Detector::Silence { level_db, min_duration } => (
                "-af",
                format!("silencedetect=noise={}dB:d={}", level_db.clamp(-90.0, 0.0), fmt_time(min_duration.max(0.05))),
            ),
        };
        [flag.into(), graph]
    }
}

pub fn args(req: &DetectRequest) -> Vec<String> {
    // The filters report at the "info" log level. Real time stamps (`-copyts`) are
    // needed: otherwise ffmpeg counts from the start of the stream in formats
    // such as MPEG-TS, not from the start of the file.
    let mut a: Vec<String> =
        ["-hide_banner", "-nostdin", "-nostats", "-loglevel", "info", "-progress", "pipe:1", "-copyts", "-i"].map(String::from).into();
    a.push(req.input.clone());
    a.extend(["-map".into(), format!("0:{}", req.stream)]);
    a.extend(req.detector.filter());
    a.extend(["-f", "null", "-"].map(String::from));
    a
}

/// The number following `key` in a log line, e.g. `silence_end: 3.2 | …`.
pub fn value(line: &str, key: &str) -> Option<f64> {
    let rest = line.split_once(key)?.1.trim_start();
    rest.split(|c: char| c.is_whitespace() || c == '|').next()?.parse().ok()
}

/// Collects ranges from the filters' log lines.
#[derive(Default)]
struct Collector {
    ranges: Vec<Range>,
    open: Option<f64>,
}

impl Collector {
    fn line(&mut self, detector: &Detector, line: &str) {
        match detector {
            Detector::Scene { .. } if line.contains("Parsed_metadata") => {
                if let Some(us) = value(line, " pts:") {
                    let t = us / 1_000_000.0;
                    self.ranges.push(Range { start: t, end: t });
                }
            }
            Detector::Black { .. } if line.contains("blackdetect") => {
                if let (Some(start), Some(end)) = (value(line, "black_start:"), value(line, "black_end:")) {
                    self.ranges.push(Range { start, end });
                }
            }
            Detector::Silence { .. } if line.contains("silencedetect") => {
                if let Some(start) = value(line, "silence_start:") {
                    self.open = Some(start);
                } else if let Some(end) = value(line, "silence_end:") {
                    if let Some(start) = self.open.take() {
                        self.ranges.push(Range { start, end });
                    }
                }
            }
            _ => {}
        }
    }

    /// Close a silence that runs to the end, count from the start of the file and
    /// clamp everything to it.
    fn finish(mut self, start_time: f64, duration: f64) -> Vec<Range> {
        if let Some(start) = self.open.take() {
            self.ranges.push(Range { start, end: start_time + duration });
        }
        let clamp = |t: f64| (t - start_time).max(0.0).min(duration);
        let mut out: Vec<Range> = self.ranges.iter().map(|r| Range { start: clamp(r.start), end: clamp(r.end) }).collect();
        out.sort_by(|a, b| a.start.total_cmp(&b.start));
        out
    }
}

/// Run the analysis. `progress` receives the label, the fraction done (0..1)
/// and ffmpeg's speed.
pub async fn run(
    ffmpeg: &Path,
    req: &DetectRequest,
    cancel: CancellationToken,
    progress: impl Fn(&str, f64, Option<String>),
) -> ApiResult<Vec<Range>> {
    let mut cmd = process::command(ffmpeg);
    cmd.args(args(req)).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| ApiError::new(format!("could not start ffmpeg: {e}")))?;
    let no_output = || ApiError::new("ffmpeg produced no output");
    let mut stdout = BufReader::new(child.stdout.take().ok_or_else(no_output)?).lines();
    let mut stderr = BufReader::new(child.stderr.take().ok_or_else(no_output)?).lines();

    let label = req.detector.label();
    progress(label, 0.0, None);
    let mut found = Collector::default();
    let mut log: Vec<String> = Vec::new();
    let mut speed = None;
    let mut last_emit = Instant::now();
    let (mut out_open, mut err_open) = (true, true);
    while out_open || err_open {
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                return Err(ApiError::with_code("scan cancelled", "cancelled"));
            }
            line = stdout.next_line(), if out_open => match line {
                Ok(Some(l)) => {
                    if let Some(v) = l.strip_prefix("speed=") {
                        speed = Some(v.trim().to_string()).filter(|s| s != "N/A");
                    }
                    if last_emit.elapsed() > Duration::from_millis(100) {
                        if let Some(t) = parse_progress_time(&l) {
                            last_emit = Instant::now();
                            progress(label, ((t - req.start_time) / req.duration.max(0.001)).clamp(0.0, 1.0), speed.clone());
                        }
                    }
                }
                _ => out_open = false,
            },
            line = stderr.next_line(), if err_open => match line {
                Ok(Some(l)) => {
                    found.line(&req.detector, &l);
                    if log.len() == LOG_LINES {
                        log.remove(0);
                    }
                    log.push(l);
                }
                _ => err_open = false,
            },
        }
    }
    if !child.wait().await?.success() {
        return Err(ApiError::with_code("ffmpeg could not analyse this file", "ffmpeg").details(log.join("\n")));
    }
    Ok(found.finish(req.start_time, req.duration))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: Detector = Detector::Scene { threshold: 0.3 };
    const BLACK: Detector = Detector::Black { min_duration: 0.5 };
    const SILENCE: Detector = Detector::Silence { level_db: -35.0, min_duration: 0.5 };

    fn collect(d: Detector, lines: &[&str]) -> Vec<Range> {
        let mut c = Collector::default();
        for l in lines {
            c.line(&d, l);
        }
        c.finish(0.0, 12.0)
    }

    #[test]
    fn builds_arguments() {
        let req = DetectRequest { input: "/v/My Clip.mkv".into(), stream: 2, start_time: 0.0, duration: 12.0, detector: SILENCE };
        let a = args(&req);
        assert!(a.contains(&"/v/My Clip.mkv".to_string()));
        assert!(a.join(" ").ends_with("-map 0:2 -af silencedetect=noise=-35dB:d=0.5 -f null -"));
        assert_eq!(SCENE.filter()[1], "scale=320:-2,settb=AVTB,select='gt(scene,0.3)',metadata=print");
        assert!(BLACK.filter()[1].contains("blackdetect=d=0.5"));
    }

    /// Sound and picture that start later than the file, in formats that do and do
    /// not start at zero.
    #[tokio::test]
    async fn finds_places_by_the_time_of_the_file() {
        let on_path = |t: &str| std::process::Command::new(t).arg("-version").output().is_ok_and(|o| o.status.success());
        if !on_path("ffmpeg") || !on_path("ffprobe") {
            return eprintln!("skipped: ffmpeg is not on PATH");
        }
        let (ffmpeg, ffprobe) = (Path::new("ffmpeg"), Path::new("ffprobe"));
        let dir = std::env::temp_dir().join(format!("cut-forge-detect-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        // Quiet from 3 to 5 s and black from 4 to 6 s of their own streams.
        let sound = "sine=440:d=10,volume=0:enable='between(t,3,5)'";
        let picture = "color=white:s=64x64:r=25:d=10,drawbox=c=black:t=fill:enable='between(t,4,5.99)'";
        for ext in ["ts", "mkv", "mp4"] {
            for (sound_at, picture_at) in [(2.0, 0.0), (0.0, 2.0)] {
                let file = dir.join(format!("{sound_at}.{ext}")).to_string_lossy().into_owned();
                let made = std::process::Command::new(ffmpeg)
                    .args(["-v", "error", "-y", "-itsoffset", &picture_at.to_string(), "-f", "lavfi", "-i", picture])
                    .args(["-itsoffset", &sound_at.to_string(), "-f", "lavfi", "-i", sound, "-map", "0:v", "-map", "1:a", "-c:v", "mpeg4", "-c:a", "aac", &file])
                    .status()
                    .unwrap();
                assert!(made.success());
                let info = crate::media::probe(ffprobe, &file).await.unwrap();
                for (detector, stream, from) in [(SILENCE, 1, 3.0 + sound_at), (BLACK, 0, 4.0 + picture_at), (SCENE, 0, 4.0 + picture_at)] {
                    let req = DetectRequest { input: file.clone(), stream, start_time: info.start_time, duration: info.duration, detector };
                    let found = run(ffmpeg, &req, CancellationToken::new(), |_, p, _| assert!((0.0..=1.0).contains(&p))).await.unwrap();
                    assert!(!found.is_empty() && (found[0].start - from).abs() < 0.08, "{file} {detector:?}: {found:?}, not {from}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deserializes_detectors() {
        let d: Detector = serde_json::from_str(r#"{"kind":"silence","level_db":-35,"min_duration":0.5}"#).unwrap();
        assert_eq!(d, SILENCE);
        let d: Detector = serde_json::from_str(r#"{"kind":"scene","threshold":0.3}"#).unwrap();
        assert_eq!(d, SCENE);
    }

    #[test]
    fn reads_scene_changes_exactly() {
        let r = collect(
            SCENE,
            &[
                "[Parsed_metadata_3 @ 0x55] frame:0    pts:4000000 pts_time:4",
                "[Parsed_metadata_3 @ 0x55] lavfi.scene_score=0.523",
                "[Parsed_metadata_3 @ 0x55] frame:1    pts:8123456 pts_time:8.12346",
            ],
        );
        assert_eq!(r, vec![Range { start: 4.0, end: 4.0 }, Range { start: 8.123456, end: 8.123456 }]);
    }

    #[test]
    fn reads_black_sections() {
        let r = collect(BLACK, &["[blackdetect @ 0x55] black_start:8 black_end:9.6 black_duration:1.6", "black_start:1 black_end:2"]);
        assert_eq!(r, vec![Range { start: 8.0, end: 9.6 }]);
    }

    #[test]
    fn reads_silence_and_closes_a_trailing_one() {
        let r = collect(
            SILENCE,
            &[
                "[silencedetect @ 0x55] silence_start: -0.01",
                "[silencedetect @ 0x55] silence_end: 3.5 | silence_duration: 3.51",
                "[silencedetect @ 0x55] silence_start: 11",
            ],
        );
        assert_eq!(r, vec![Range { start: 0.0, end: 3.5 }, Range { start: 11.0, end: 12.0 }]);
    }
}
