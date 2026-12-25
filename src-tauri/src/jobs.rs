//! Runs a planned job: one ffmpeg process per step, progress streamed to the
//! frontend from `-progress pipe:1`, stderr kept for the error drawer, and
//! clean termination on cancel or app exit.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::error::{ApiError, ApiResult};
use crate::exact::{self, Library, Refused};
use crate::plan::{self, ConcatList, Plan, Step};
use crate::subtitles::Outcome;
use crate::tools::Tools;
use crate::{media, paths, process, rotate};

pub const PROGRESS_EVENT: &str = "job://progress";
const LOG_LINES: usize = 400;

#[derive(Clone, Serialize)]
pub struct Progress {
    pub step: usize,
    pub steps: usize,
    pub label: String,
    /// Overall fraction 0..1 across all steps.
    pub fraction: f64,
    pub speed: Option<String>,
    /// The files are done and get their captions now.
    pub captions: bool,
}

#[derive(Serialize)]
pub struct JobResult {
    pub outputs: Vec<String>,
    pub ms: u64,
    /// ffmpeg warnings worth showing even though the job succeeded.
    pub warnings: String,
    /// Segments (counted from 0) that could not be cut exactly, with the reason.
    pub inexact: Vec<(usize, String)>,
    pub captions: Option<Outcome>,
}

/// `out_time_us=12345678` → seconds.
pub fn parse_progress_time(line: &str) -> Option<f64> {
    let (key, value) = line.split_once('=')?;
    match key.trim() {
        // `out_time_ms` is (despite its name) microseconds too.
        "out_time_us" | "out_time_ms" => value.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0),
        _ => None,
    }
}

fn tail(log: &Mutex<VecDeque<String>>) -> String {
    log.lock().map(|l| l.iter().cloned().collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

async fn cleanup(plan: &Plan, outputs_too: bool) {
    if let Some(dir) = &plan.temp_dir {
        let _ = tokio::fs::remove_dir_all(dir).await;
    }
    if outputs_too {
        for out in &plan.outputs {
            let _ = tokio::fs::remove_file(out).await;
        }
    }
}

/// Write a concat list. The files (some made by earlier steps) are measured
/// first, so that each join leaves no gap in the video.
async fn write_list(list: &ConcatList, ffprobe: &Path, ends: &HashMap<String, f64>) -> ApiResult<()> {
    let spans = if list.trims.is_empty() { Vec::new() } else { media::measure_joins(ffprobe, &list.files, &list.trims, ends).await? };
    Ok(tokio::fs::write(&list.path, plan::concat_list_text(&list.files, &spans)).await?)
}

async fn prepare(step: &Step, tools: &Tools, ends: &HashMap<String, f64>) -> ApiResult<()> {
    if let Some(list) = &step.concat_list {
        write_list(list, &tools.ffprobe, ends).await?;
    }
    if let Some(parent) = Path::new(&step.output).parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    Ok(())
}

/// Run a plan. A joined file with exact cuts is checked; if anything is wrong with
/// it, it is made again from cuts at keyframes.
pub async fn run(tools: &Tools, library: &Library, mut plan: Plan, cancel: CancellationToken, progress: impl Fn(Progress)) -> ApiResult<JobResult> {
    let started = Instant::now();
    match run_once(tools, library, &plan, &cancel, &progress).await? {
        Finished::Good(mut result) => {
            result.ms = started.elapsed().as_millis() as u64;
            Ok(result)
        }
        Finished::Mismatch(reason) => {
            let segments: Vec<usize> = plan.steps.iter().enumerate().filter(|(_, s)| s.exact.is_some()).map(|(i, _)| i).collect();
            plan.steps.iter_mut().for_each(|s| s.exact = None);
            match run_once(tools, library, &plan, &cancel, &progress).await? {
                Finished::Good(mut result) => {
                    result.ms = started.elapsed().as_millis() as u64;
                    result.inexact = segments.into_iter().map(|i| (i, reason.clone())).collect();
                    Ok(result)
                }
                Finished::Mismatch(reason) => Err(ApiError::new(reason)),
            }
        }
    }
}

enum Finished {
    Good(JobResult),
    Mismatch(String),
}

fn cancelled() -> ApiError {
    ApiError::with_code("export cancelled", "cancelled")
}

async fn cut_exactly(tools: &Tools, library: &Library, spec: &exact::Spec, out: &str, cancel: &CancellationToken, progress: impl Fn(f64)) -> Result<f64, Refused> {
    let analysis = exact::analyse(tools, library, spec, &paths::extension(Path::new(out)), cancel).await?;
    exact::export(tools, spec, &analysis, out, cancel, progress).await
}

async fn run_once(tools: &Tools, library: &Library, plan: &Plan, cancel: &CancellationToken, progress: &impl Fn(Progress)) -> ApiResult<Finished> {
    let total: f64 = plan.steps.iter().map(|s| s.weight.max(0.001)).sum();
    let mut done_before = 0.0;
    let mut warnings = String::new();
    let mut inexact = Vec::new();
    // Where the exactly cut parts end.
    let mut ends = HashMap::new();
    if let Some(dir) = &plan.temp_dir {
        tokio::fs::create_dir_all(dir).await?;
    }

    for (i, step) in plan.steps.iter().enumerate() {
        if let Err(e) = prepare(step, tools, &ends).await {
            cleanup(plan, true).await;
            return Err(e);
        }

        if let Some(spec) = &step.exact {
            let show = |f: f64| {
                let fraction = ((done_before + f * step.weight) / total).clamp(0.0, 1.0);
                progress(Progress { step: i + 1, steps: plan.steps.len(), label: step.label.clone(), fraction, speed: None, captions: false });
            };
            show(0.0);
            let why = match cut_exactly(tools, library, spec, &step.output, cancel, show).await {
                Ok(end) => {
                    ends.insert(step.output.clone(), end);
                    done_before += step.weight;
                    continue;
                }
                Err(Refused::Cancelled) => {
                    cleanup(plan, true).await;
                    return Err(cancelled());
                }
                Err(Refused::Because(why)) => why,
            };
            let _ = tokio::fs::remove_file(&step.output).await;
            inexact.push((i, why));
        }

        // Base args, then progress reporting, then the planned options.
        let mut args: Vec<String> = vec!["-loglevel".into(), "warning".into(), "-progress".into(), "pipe:1".into(), "-nostats".into()];
        args.extend(step.args.iter().cloned());
        let mut cmd = process::command(&tools.ffmpeg);
        cmd.args(&args).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                cleanup(plan, true).await;
                return Err(ApiError::new(format!("could not start ffmpeg: {e}")));
            }
        };

        let log = Arc::new(Mutex::new(VecDeque::with_capacity(LOG_LINES)));
        let stderr_task = child.stderr.take().map(|stderr| {
            let log = log.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(mut l) = log.lock() {
                        if l.len() == LOG_LINES {
                            l.pop_front();
                        }
                        l.push_back(line);
                    }
                }
            })
        });

        let stdout = child.stdout.take().ok_or_else(|| ApiError::new("ffmpeg produced no output"))?;
        let mut lines = BufReader::new(stdout).lines();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut speed: Option<String> = None;
        let steps = plan.steps.len();
        let emit = |pos: f64, speed: Option<String>| {
            let fraction = ((done_before + (pos / step.duration.max(0.001)).clamp(0.0, 1.0) * step.weight) / total).clamp(0.0, 1.0);
            progress(Progress { step: i + 1, steps, label: step.label.clone(), fraction, speed, captions: false });
        };
        emit(0.0, None);

        let stopped = loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = child.kill().await;
                    break true;
                }
                line = lines.next_line() => match line {
                    Ok(Some(l)) => {
                        if let Some(v) = l.strip_prefix("speed=") {
                            speed = Some(v.trim().to_string()).filter(|s| s != "N/A");
                        }
                        if let Some(t) = parse_progress_time(&l) {
                            if last_emit.elapsed() > Duration::from_millis(100) {
                                last_emit = Instant::now();
                                emit(t, speed.clone());
                            }
                        }
                    }
                    _ => break false,
                }
            }
        };

        let status = if stopped { None } else { child.wait().await.ok() };
        if let Some(t) = stderr_task {
            let _ = tokio::time::timeout(Duration::from_secs(2), t).await;
        }
        if stopped {
            cleanup(plan, true).await;
            return Err(cancelled());
        }
        let log_text = tail(&log);
        match status {
            Some(s) if s.success() => {
                if !log_text.trim().is_empty() {
                    warnings.push_str(&log_text);
                    warnings.push('\n');
                }
            }
            other => {
                cleanup(plan, true).await;
                let code = other.and_then(|s| s.code()).map(|c| format!("exit code {c}")).unwrap_or_else(|| "terminated".into());
                let command = plan.commands.get(i).cloned().unwrap_or_default();
                let reason = log_text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error").to_string();
                return Err(ApiError::with_code(format!("ffmpeg failed ({code}): {reason}"), "ffmpeg")
                    .details(format!("$ {command}\n\n{log_text}")));
            }
        }
        emit(step.duration, None);
        done_before += step.weight;

        if let Some(list) = step.concat_list.as_ref().filter(|_| !ends.is_empty()) {
            // Parts that were cut at a keyframe may lose frames at the join.
            let all = ends.len() == list.files.len();
            match if all { exact::check_joined(tools, &list.files, &step.output, cancel).await } else { Ok(()) } {
                Ok(()) => {}
                Err(Refused::Cancelled) => {
                    cleanup(plan, true).await;
                    return Err(cancelled());
                }
                Err(Refused::Because(why)) => {
                    cleanup(plan, true).await;
                    return Ok(Finished::Mismatch(why));
                }
            }
        }
    }

    for out in plan.outputs.iter().filter(|_| plan.rotate != 0) {
        if let Err(e) = rotate::turn(Path::new(out), plan.rotate) {
            cleanup(plan, true).await;
            return Err(e);
        }
    }
    cleanup(plan, false).await;
    Ok(Finished::Good(JobResult { outputs: plan.outputs.clone(), ms: 0, warnings: warnings.trim().to_string(), inexact, captions: None }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_progress_lines() {
        assert_eq!(parse_progress_time("out_time_us=2500000"), Some(2.5));
        assert_eq!(parse_progress_time("out_time_ms=1000000"), Some(1.0));
        assert_eq!(parse_progress_time("out_time=00:00:02.500000"), None);
        assert_eq!(parse_progress_time("out_time_us=N/A"), None);
        assert_eq!(parse_progress_time("progress=end"), None);
    }
}
