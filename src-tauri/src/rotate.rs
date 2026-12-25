//! Turns the picture of a finished MP4 or MOV without touching its frames: the
//! display matrix in the header of each video track tells players how to show it.
//! It has a fixed size, so it is changed in place and nothing is written again.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::error::{ApiError, ApiResult};
use crate::plan::is_mp4;

/// Larger than any real index; keeps a broken file from filling the memory.
const MAX_MOOV: u64 = 1 << 30;

/// Quarter turns are all there is.
pub fn normal(degrees: u32) -> u32 {
    (degrees % 360) / 90 * 90
}

/// Whether a copy in this container can be turned. MKV has a field for it as
/// well, but many players ignore it, so that is not offered.
pub fn check(degrees: u32, ext: &str) -> ApiResult<()> {
    if normal(degrees) == 0 || is_mp4(ext) {
        return Ok(());
    }
    Err(ApiError::new(NOT_HERE))
}

const NOT_HERE: &str = "Only MP4 and MOV files can be rotated without quality loss. Choose MP4 as the format.";

/// The filter that turns the frames themselves, for clips that are converted.
pub fn filter(degrees: u32) -> &'static str {
    match normal(degrees) {
        90 => "transpose=clock,",
        180 => "hflip,vflip,",
        270 => "transpose=cclock,",
        _ => "",
    }
}

/// Turn the video of `path`, a finished file of ours, clockwise by `degrees`, on
/// top of the rotation it already has.
pub fn turn(path: &Path, degrees: u32) -> ApiResult<()> {
    let degrees = normal(degrees);
    if degrees == 0 {
        return Ok(());
    }
    let failed = |e: String| ApiError::new(format!("the picture could not be rotated: {e}"));
    let mut file = OpenOptions::new().read(true).write(true).open(path).map_err(|e| failed(e.to_string()))?;
    let (at, moov) = read_moov(&mut file).map_err(|e| failed(e.to_string()))?;
    let found = headers(&moov);
    if found.is_empty() {
        return Err(failed("no video track found".into()));
    }
    for i in found {
        let turned = turned(&moov[i..i + 44], degrees);
        file.seek(SeekFrom::Start(at + i as u64)).and_then(|_| file.write_all(&turned)).map_err(|e| failed(e.to_string()))?;
    }
    file.sync_all().map_err(|e| failed(e.to_string()))
}

/// Position and content of the `moov` box.
fn read_moov(file: &mut File) -> io::Result<(u64, Vec<u8>)> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "no video track found");
    let len = file.metadata()?.len();
    let mut at = 0;
    while at + 8 <= len {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        file.read_exact(&mut head[..8])?;
        let (size, start) = match u32::from_be_bytes(head[..4].try_into().unwrap()) {
            0 => (len - at, 8),
            1 => {
                file.read_exact(&mut head[8..])?;
                (u64::from_be_bytes(head[8..].try_into().unwrap()), 16)
            }
            n => (u64::from(n), 8),
        };
        if size < start || size > len - at {
            return Err(bad());
        }
        if &head[4..8] == b"moov" {
            if size > MAX_MOOV {
                return Err(bad());
            }
            let mut moov = vec![0; (size - start) as usize];
            file.read_exact(&mut moov)?;
            return Ok((at + start, moov));
        }
        at += size;
    }
    Err(bad())
}

/// The boxes in `b[from..to]`: type, start and end of the content.
fn boxes(b: &[u8], from: usize, to: usize) -> Vec<([u8; 4], usize, usize)> {
    let mut found = Vec::new();
    let mut at = from;
    while at + 8 <= to {
        let size = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        if size < 8 || size > to - at {
            break;
        }
        found.push((b[at + 4..at + 8].try_into().unwrap(), at + 8, at + size));
        at += size;
    }
    found
}

/// Where the matrix of each video track is; width and height follow it.
fn headers(moov: &[u8]) -> Vec<usize> {
    let within = |from, to, name: &[u8; 4]| boxes(moov, from, to).into_iter().find(|(n, ..)| n == name).map(|(_, a, b)| (a, b));
    boxes(moov, 0, moov.len())
        .into_iter()
        .filter(|(name, ..)| name == b"trak")
        .filter_map(|(_, from, to)| {
            let (a, b) = within(from, to, b"mdia")?;
            let (a, b) = within(a, b, b"hdlr")?;
            // Version and flags, a reserved field, then the kind of track.
            (moov[a..b].get(8..12)? == b"vide").then_some(())?;
            let (a, b) = within(from, to, b"tkhd")?;
            // Version 1 has longer times.
            let at = a + if *moov.get(a)? == 1 { 52 } else { 40 };
            (at + 44 <= b).then_some(at)
        })
        .collect()
}

/// `header` is a matrix (a b u, c d v, x y w) with width and height behind it:
/// x' = a·x + c·y + x, y' = b·x + d·y + y.
fn turned(header: &[u8], degrees: u32) -> [u8; 36] {
    let n = |i: usize| i32::from_be_bytes(header[i * 4..i * 4 + 4].try_into().unwrap());
    // Clockwise: x' = -y, y' = x.
    let turn = |(x, y): (i32, i32)| match degrees {
        90 => (y.saturating_neg(), x),
        180 => (x.saturating_neg(), y.saturating_neg()),
        270 => (y, x.saturating_neg()),
        _ => (x, y),
    };
    let ((a, b), (c, d)) = (turn((n(0), n(1))), turn((n(3), n(4))));
    // Move the picture back into view: its upper left corner belongs at zero.
    let (w, h) = (i64::from(n(9) as u32), i64::from(n(10) as u32));
    let shift = |over_x: i32, over_y: i32| {
        let part = |factor: i32, length: i64| ((i64::from(factor) * length) >> 16).min(0);
        i32::try_from(-(part(over_x, w) + part(over_y, h))).unwrap_or(0)
    };
    let new = [a, b, n(2), c, d, n(5), shift(a, c), shift(b, d), n(8)];
    let mut out = [0; 36];
    for (to, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(new) {
        to.copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: i32 = 1 << 16;

    fn header(m: [i32; 6], w: i32, h: i32) -> Vec<u8> {
        [m[0], m[1], 0, m[2], m[3], 0, m[4], m[5], 1 << 30, w * ONE, h * ONE].iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    fn after(m: [i32; 6], degrees: u32) -> [i32; 6] {
        let t = turned(&header(m, 1920, 1080), degrees);
        [0, 1, 3, 4, 6, 7].map(|i| i32::from_be_bytes(t[i * 4..i * 4 + 4].try_into().unwrap()))
    }

    #[test]
    fn turns_add_up_and_stay_in_view() {
        let (w, h) = (1920 * ONE, 1080 * ONE);
        let level = [ONE, 0, 0, ONE, 0, 0];
        let right = [0, ONE, -ONE, 0, h, 0];
        let upside_down = [-ONE, 0, 0, -ONE, w, h];
        let left = [0, -ONE, ONE, 0, 0, w];
        assert_eq!([90, 180, 270].map(|d| after(level, d)), [right, upside_down, left]);
        assert_eq!([90, 180, 270].map(|d| after(right, d)), [upside_down, left, level]);
        assert_eq!(after(left, 90), level);
        // A mirrored picture stays mirrored.
        assert_eq!(after([-ONE, 0, 0, ONE, w, 0], 90), [0, -ONE, -ONE, 0, h, w]);
    }

    #[test]
    fn only_mp4_and_quarter_turns() {
        assert!(check(90, "mp4").is_ok() && check(270, "mov").is_ok() && check(0, "mkv").is_ok() && check(360, "mkv").is_ok());
        assert!(check(90, "mkv").is_err() && check(180, "webm").is_err());
        assert_eq!([0, 90, 180, 270, 360, 450, 100].map(normal), [0, 90, 180, 270, 0, 90, 90]);
    }

    #[test]
    fn damaged_files_are_refused() {
        let dir = std::env::temp_dir().join(format!("cut-rotate-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.mp4");
        for bytes in [&b""[..], b"\0\0\0\x08moov", b"\0\0\0\x03moov", b"\0\0\x10\0moov\0\0", b"\0\0\0\x14moov\0\0\0\x0ctrak\0\0\0\xff"] {
            std::fs::write(&file, bytes).unwrap();
            assert!(turn(&file, 90).is_err());
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
