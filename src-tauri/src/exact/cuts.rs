//! Which frames of a segment are encoded again and which are copied.

use super::index::Index;

/// Differences this small between a time and a frame are rounding.
const TOLERANCE: f64 = 0.001;
/// At most this much is encoded at either end; beyond that a file has too few
/// places to start copying at.
pub const LONGEST: f64 = 30.0;

/// The frames of a segment, before it is known where copying can start.
#[derive(Debug, Clone, PartialEq)]
pub struct Frames {
    /// Times of all frames in the segment, in the order they are shown.
    pub shown: Vec<i64>,
    /// The first frame after it, if there is one.
    pub next: Option<i64>,
    /// Length of the last frame.
    pub last: i64,
}

/// The segment's frames in the order of the output: encoded, copied, encoded.
#[derive(Debug, Clone, PartialEq)]
pub struct Cuts {
    /// Number of frames encoded at the start and at the end.
    pub head: usize,
    pub tail: usize,
    /// Packets that are copied, by position in the index; those shown before the
    /// first one are left out.
    pub copy: Option<(usize, usize)>,
}

/// A segment keeps the frame on screen at its start and ends before the one on
/// screen at its end, so that neighbours share no frame and miss none. `start` and
/// `end` are absolute seconds. `Err` tells what is wrong with the times.
pub fn frames(index: &Index, start: f64, end: f64) -> Result<Frames, &'static str> {
    let mut all = Vec::with_capacity(index.packets.len());
    for p in &index.packets {
        let pts = p.pts.ok_or("its frames have no times")?;
        if !p.hidden {
            all.push(pts);
        }
    }
    all.sort_unstable();
    if all.windows(2).any(|w| w[0] == w[1]) {
        return Err("two of its frames have the same time");
    }
    let n = all.len();
    if n < 2 {
        return Err("it has almost no frames");
    }
    // The last frame of the file is as long as the one before, as far as is known.
    let usual = all[n - 1] - all[n - 2];
    let up_to = |t: f64| all.partition_point(|p| index.seconds(*p) <= t + TOLERANCE);
    let first = up_to(start).saturating_sub(1);
    let after = if end + TOLERANCE >= index.seconds(all[n - 1] + usual) { n } else { up_to(end).saturating_sub(1) };
    if after <= first {
        return Err("the segment is shorter than one frame");
    }
    let next = all.get(after).copied();
    let last = next.map_or(usual, |t| t - all[after - 1]);
    Ok(Frames { shown: all[first..after].to_vec(), next, last })
}

/// Work out the cuts if copying starts at packet `from` (`None`: nowhere).
pub fn cuts(index: &Index, f: &Frames, from: Option<usize>) -> Cuts {
    let everything = Cuts { head: f.shown.len(), tail: 0, copy: None };
    let pts = |i: usize| index.packets[i].pts.unwrap_or(i64::MIN);
    let Some(from) = from else { return everything };
    let start = pts(from);
    if f.next.is_some_and(|n| start >= n) {
        return everything;
    }
    let head = f.shown.partition_point(|t| *t < start);
    // Packets up to a point can be copied if everything after it is also shown
    // after them: then none of them refers to a frame that is left out.
    let n = index.packets.len();
    let mut later = vec![i64::MAX; n + 1];
    for i in (from..n).rev() {
        later[i] = if pts(i) < start { later[i + 1] } else { later[i + 1].min(pts(i)) };
    }
    let end = f.next.unwrap_or(i64::MAX);
    let (mut latest, mut best) = (i64::MIN, (from, 0));
    let mut count = 0;
    for i in from..n {
        if pts(i) >= start {
            latest = latest.max(pts(i));
            count += 1;
        }
        if latest >= end {
            break;
        }
        if latest < later[i + 1] {
            best = (i + 1, count);
        }
    }
    let (to, copied) = best;
    if copied == 0 {
        return everything;
    }
    Cuts { head, tail: f.shown.len() - head - copied, copy: Some((from, to)) }
}

/// Decoding times for frames shown at `shown` (sorted) whose decoding order is
/// `order`. Returns how far ahead decoding runs, in frames.
pub fn reorder(shown: &[i64], order: &[i64]) -> usize {
    order.iter().enumerate().map(|(i, t)| i.saturating_sub(shown.partition_point(|s| s < t))).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::super::index::Packet;
    use super::*;

    /// 25 fps, one unit per frame; `K` in front marks keyframes.
    fn index(order: &str) -> Index {
        let packets = order
            .split(' ')
            .map(|p| Packet { pts: Some(p.trim_start_matches('K').parse().unwrap()), dts: None, key: p.starts_with('K'), hidden: false })
            .collect();
        Index { base: (1, 25), packets }
    }

    const CLOSED: &str = "K0 4 2 1 3 5 K6 10 8 7 9 11 K12 16 14 13 15 17";
    const OPEN: &str = "K0 3 1 2 K6 4 5 9 7 8 K12 10 11 14 13";

    fn at(frame: i64) -> f64 {
        frame as f64 / 25.0
    }

    #[test]
    fn keeps_the_frames_on_screen() {
        let i = index(CLOSED);
        let f = |a, b| frames(&i, a, b).unwrap();
        assert_eq!(f(at(2), at(5)).shown, [2, 3, 4]);
        assert_eq!(f(at(2) + 0.03, at(5) + 0.01).shown, [2, 3, 4], "between frames the one on screen counts");
        assert_eq!(f(at(2) - 0.0005, at(5) - 0.0005).shown, [2, 3, 4], "rounded times");
        assert_eq!(f(at(16), at(18)).shown, [16, 17]);
        assert_eq!(f(at(16), at(18)).next, None);
        assert_eq!(f(0.0, 99.0).shown.len(), 18);
        assert!(frames(&i, at(3), at(3) + 0.01).is_err());
        // Neighbours share the boundary.
        let (a, b) = (f(0.0, 0.3), f(0.3, 1.0));
        assert_eq!(a.next, Some(b.shown[0]));
    }

    #[test]
    fn copies_as_much_as_possible() {
        let i = index(CLOSED);
        let c = |a, b, from| cuts(&i, &frames(&i, at(a), at(b)).unwrap(), from);
        assert_eq!(c(0, 18, Some(0)), Cuts { head: 0, tail: 0, copy: Some((0, 18)) });
        assert_eq!(c(3, 12, Some(6)), Cuts { head: 3, tail: 0, copy: Some((6, 12)) });
        // 6 is closed; 10 is needed by 7 to 9.
        assert_eq!(c(3, 9, Some(6)), Cuts { head: 3, tail: 2, copy: Some((6, 7)) });
        assert_eq!(c(3, 11, Some(6)), Cuts { head: 3, tail: 0, copy: Some((6, 11)) });
        assert_eq!(c(1, 4, Some(6)), Cuts { head: 3, tail: 0, copy: None });
        assert_eq!(c(1, 4, None), Cuts { head: 3, tail: 0, copy: None });
    }

    #[test]
    fn frames_before_an_open_keyframe_are_encoded() {
        let i = index(OPEN);
        let c = cuts(&i, &frames(&i, at(1), at(14)).unwrap(), Some(4));
        // 4 and 5 come after keyframe 6 in the file but are shown before it.
        assert_eq!(c, Cuts { head: 5, tail: 1, copy: Some((4, 13)) });
    }

    #[test]
    fn measures_reordering() {
        assert_eq!(reorder(&[0, 1, 2, 3], &[0, 1, 2, 3]), 0);
        assert_eq!(reorder(&[0, 1, 2, 3, 4], &[0, 4, 2, 1, 3]), 2);
    }
}
