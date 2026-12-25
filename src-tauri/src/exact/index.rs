//! When every frame of a video is shown, read from the packets without decoding.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use crate::error::{ApiError, ApiResult};
use crate::process;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Packet {
    /// In time base units; `None` for files that do not store it (AVI).
    pub pts: Option<i64>,
    pub dts: Option<i64>,
    pub key: bool,
    /// Skipped by players: decoded only because later frames need it.
    pub hidden: bool,
}

/// The packets of a video stream in decoding order.
#[derive(Debug, Clone, PartialEq)]
pub struct Index {
    /// Seconds per unit, as a fraction.
    pub base: (i64, i64),
    pub packets: Vec<Packet>,
}

impl Index {
    pub fn seconds(&self, t: i64) -> f64 {
        t as f64 * self.base.0 as f64 / self.base.1 as f64
    }

    /// Nearest time in milliseconds.
    pub fn ms(&self, t: i64) -> i64 {
        (self.seconds(t) * 1000.0).round() as i64
    }

    /// Times of the keyframes in seconds, sorted.
    pub fn keyframes(&self) -> Vec<f64> {
        let mut times: Vec<f64> = self.packets.iter().filter(|p| p.key).filter_map(|p| p.pts.or(p.dts)).map(|t| self.seconds(t)).collect();
        times.retain(|t| *t >= 0.0);
        times.sort_by(f64::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        times
    }

    pub async fn read(ffprobe: &Path, path: &str, select: &str, cancel: &CancellationToken) -> ApiResult<Index> {
        let mut cmd = process::command(ffprobe);
        cmd.args(["-v", "error", "-select_streams", select, "-show_entries", "packet=pts,dts,flags:stream=time_base", "-of", "csv", "--"])
            .arg(path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(|e| ApiError::new(format!("could not run ffprobe: {e}")))?;
        let stdout = child.stdout.take().ok_or_else(|| ApiError::new("ffprobe produced no output"))?;
        let mut lines = BufReader::with_capacity(1 << 16, stdout).lines();
        let mut index = Index { base: (0, 1), packets: Vec::new() };
        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = child.kill().await;
                    return Err(ApiError::with_code("keyframe scan cancelled", "cancelled"));
                }
                line = lines.next_line() => match line? {
                    Some(l) => index.take_line(&l),
                    None => break,
                }
            }
        }
        let _ = child.wait().await;
        Ok(index)
    }

    fn take_line(&mut self, line: &str) {
        let fields: Vec<&str> = line.trim().split(',').collect();
        match fields[..] {
            ["packet", pts, dts, flags, ..] => self.packets.push(Packet {
                pts: pts.parse().ok(),
                dts: dts.parse().ok(),
                key: flags.starts_with('K'),
                hidden: flags.contains('D'),
            }),
            ["stream", base, ..] => {
                if let Some((n, d)) = base.split_once('/') {
                    if let (Ok(n), Ok(d)) = (n.parse(), d.parse()) {
                        if n > 0 && d > 0 {
                            self.base = (n, d);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

#[derive(PartialEq, Clone)]
struct Key {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

fn key(path: &str) -> Option<Key> {
    let m = std::fs::metadata(path).ok()?;
    Some(Key { path: path.into(), size: m.len(), modified: m.modified().ok() })
}

type Entry = (Key, Arc<Index>);

/// Indexes of the files that were used last, of their first video stream.
#[derive(Clone, Default)]
pub struct Library(Arc<Mutex<Vec<Entry>>>);

const KEPT: usize = 4;

impl Library {
    fn find(&self, k: &Key) -> Option<Arc<Index>> {
        self.0.lock().ok()?.iter().find(|(have, _)| have == k).map(|(_, i)| i.clone())
    }

    /// Whether the file was read before and has not changed.
    pub fn knows(&self, path: &str) -> bool {
        key(path).is_some_and(|k| self.find(&k).is_some())
    }

    pub async fn get(&self, ffprobe: &Path, path: &str, cancel: &CancellationToken) -> ApiResult<Arc<Index>> {
        let k = key(path);
        if let Some(found) = k.as_ref().and_then(|k| self.find(k)) {
            return Ok(found);
        }
        let index = Arc::new(Index::read(ffprobe, path, "V:0", cancel).await?);
        if let (Some(k), Ok(mut list)) = (k, self.0.lock()) {
            list.retain(|(have, _)| have.path != k.path);
            list.insert(0, (k, index.clone()));
            list.truncate(KEPT);
        }
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_packet_lines() {
        let mut i = Index { base: (0, 1), packets: vec![] };
        for l in ["packet,-512,-1024,KD_", "packet,0,-512,K__", "packet,1024,0,___", "packet,N/A,512,K_", "stream,1/12800", "program,x"] {
            i.take_line(l);
        }
        assert_eq!(i.base, (1, 12800));
        assert_eq!(i.packets.len(), 4);
        assert!(i.packets[0].hidden && i.packets[0].key && !i.packets[2].key);
        assert_eq!((i.packets[3].pts, i.packets[3].dts), (None, Some(512)));
        assert_eq!(i.keyframes(), vec![0.0, 0.04]);
        assert_eq!(i.ms(1024), 80);
    }
}
