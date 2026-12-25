//! H.264 and HEVC at the level of NAL units: just enough to put frames of a
//! second encoder into a copied stream. Both keep their own parameter sets under
//! different numbers, so that a player finds all of them in the file's header.

use super::Codec;

type Fail<T> = Result<T, String>;

fn bad(what: &str) -> String {
    format!("unexpected video data ({what})")
}

/// NAL units of a frame stored with length prefixes of `size` bytes.
pub fn split(data: &[u8], size: usize) -> Fail<Vec<&[u8]>> {
    let (mut out, mut rest) = (Vec::new(), data);
    while !rest.is_empty() {
        if rest.len() < size {
            return Err(bad("length"));
        }
        let (prefix, tail) = rest.split_at(size);
        let len = prefix.iter().fold(0usize, |n, b| n << 8 | usize::from(*b));
        if len > tail.len() {
            return Err(bad("length"));
        }
        let (nal, next) = tail.split_at(len);
        if !nal.is_empty() {
            out.push(nal);
        }
        rest = next;
    }
    Ok(out)
}

/// Back to a frame, with four-byte length prefixes.
pub fn join<N: AsRef<[u8]>>(nals: &[N]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nals.iter().map(|n| n.as_ref().len() + 4).sum());
    for n in nals {
        out.extend_from_slice(&(n.as_ref().len() as u32).to_be_bytes());
        out.extend_from_slice(n.as_ref());
    }
    out
}

pub fn kind(codec: Codec, nal: &[u8]) -> u8 {
    match codec {
        Codec::H264 => nal[0] & 0x1f,
        Codec::Hevc => nal[0] >> 1 & 0x3f,
    }
}

pub fn is_picture(codec: Codec, nal: &[u8]) -> bool {
    match codec {
        Codec::H264 => (1..=5).contains(&kind(codec, nal)),
        Codec::Hevc => kind(codec, nal) < 32 && nal.len() > 2,
    }
}

/// Sequence parameter sets; the others come along with them.
pub fn is_sequence_set(codec: Codec, nal: &[u8]) -> bool {
    kind(codec, nal) == if codec == Codec::H264 { 7 } else { 33 }
}

/// Whether copying can begin at this frame behind other frames: nothing after it
/// may need what came before. (HEVC's "clean random access" pictures qualify once
/// they are marked as a splice, see `mark_splice`; H.264 has no such thing.)
pub fn can_start(codec: Codec, nals: &[&[u8]]) -> bool {
    let first = nals.iter().find(|n| is_picture(codec, n)).map(|n| kind(codec, n));
    match codec {
        Codec::H264 => first == Some(5),
        Codec::Hevc => first.is_some_and(|k| (16..=21).contains(&k)),
    }
}

/// HEVC: turn a clean random access picture into a "broken link" picture, which
/// tells the decoder that the frames before it are not the original ones.
pub fn mark_splice(nal: &mut [u8]) {
    const CRA: u8 = 21;
    const BLA_N_LP: u8 = 18;
    if kind(Codec::Hevc, nal) == CRA {
        nal[0] = nal[0] & 0x81 | BLA_N_LP << 1;
    }
}

// --------------------------------------------------------------------- bits

/// Contents of a NAL unit without the bytes that prevent start codes in it.
fn unescape(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

fn escape(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    let mut zeros = 0;
    for &b in data {
        if zeros >= 2 && b <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }

    fn bits(&mut self, n: usize) -> Fail<u32> {
        let mut v = 0;
        for _ in 0..n {
            let byte = self.data.get(self.at / 8).ok_or_else(|| bad("short"))?;
            v = v << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Ok(v)
    }

    /// Exp-Golomb code.
    fn ue(&mut self) -> Fail<u32> {
        let mut zeros = 0;
        while self.bits(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return Err(bad("number"));
            }
        }
        Ok((1 << zeros) - 1 + self.bits(zeros)?)
    }
}

/// Replace the one-bit number 0 at bit `at` by `id` (15 to 30). That code is
/// nine bits long, so everything after it moves by exactly one byte and stays the
/// same, including compressed data that follows.
fn renumber(data: &[u8], at: usize, id: u8) -> Fail<Vec<u8>> {
    debug_assert!((15..=30).contains(&id));
    let byte = at / 8;
    let bit = at % 8;
    let old = *data.get(byte).ok_or_else(|| bad("short"))?;
    if old >> (7 - bit) & 1 != 1 {
        return Err(bad("parameter set number"));
    }
    // The bits before stay, then 0000 and the five bits of id + 1, then the rest.
    let window = u32::from(old) << 8;
    let before = window & !(0xffff_u32 >> bit);
    let code = u32::from(id + 1) << (16 - bit - 9);
    let after = u32::from(old) & (0xff >> (bit + 1));
    let two = before | code | after;
    let mut out = Vec::with_capacity(data.len() + 1);
    out.extend_from_slice(&data[..byte]);
    out.extend_from_slice(&[(two >> 8) as u8, two as u8]);
    out.extend_from_slice(&data[byte + 1..]);
    Ok(out)
}

/// Bit position of the number of an HEVC sequence parameter set.
fn hevc_sps_id_at(sps: &[u8]) -> Fail<usize> {
    let mut b = Bits::new(sps, 16 + 4);
    let layers = b.bits(3)? as usize;
    b.at += 1 + 96;
    let mut flags = Vec::new();
    for _ in 0..layers {
        flags.push((b.bits(1)?, b.bits(1)?));
    }
    if layers > 0 {
        b.at += 2 * (8 - layers);
    }
    for (profile, level) in flags {
        b.at += profile as usize * 88 + level as usize * 8;
    }
    Ok(b.at)
}

/// Parameter set numbers used by the source.
#[derive(Default)]
struct Used {
    video: Vec<u32>,
    sequence: Vec<u32>,
    picture: Vec<u32>,
}

fn used(codec: Codec, sets: &[Vec<u8>]) -> Fail<Used> {
    let mut u = Used::default();
    for nal in sets {
        let raw = unescape(nal);
        match (codec, kind(codec, nal)) {
            (Codec::H264, 7) => u.sequence.push(Bits::new(&raw, 32).ue()?),
            (Codec::H264, 8) => u.picture.push(Bits::new(&raw, 8).ue()?),
            (Codec::Hevc, 32) => u.video.push(Bits::new(&raw, 16).bits(4)?),
            (Codec::Hevc, 33) => u.sequence.push(Bits::new(&raw, hevc_sps_id_at(&raw)?).ue()?),
            (Codec::Hevc, 34) => u.picture.push(Bits::new(&raw, 16).ue()?),
            _ => {}
        }
    }
    Ok(u)
}

/// A number for the parameter sets of the encoder that the source does not use.
pub fn free_number(codec: Codec, header: &Header) -> Fail<u8> {
    let u = used(codec, &header.sets)?;
    let taken = || "the video uses every parameter set number".to_string();
    match codec {
        Codec::H264 => (1..=31u8).find(|n| !u.sequence.contains(&(*n).into()) && !u.picture.contains(&(*n).into())).ok_or_else(taken),
        Codec::Hevc if u.video.contains(&15) || u.sequence.contains(&15) => Err(taken()),
        Codec::Hevc => (15..=30u8).find(|n| !u.picture.contains(&(*n).into())).ok_or_else(taken),
    }
}

/// Give a NAL unit from the HEVC encoder, whose sets are all number 0, the number
/// `id`. (x264 takes the number as an option.)
pub fn renumber_hevc(nal: &[u8], id: u8) -> Fail<Vec<u8>> {
    const ONLY: u8 = 15;
    let raw = unescape(nal);
    let new = match kind(Codec::Hevc, nal) {
        32 => {
            let mut raw = raw;
            *raw.get_mut(2).ok_or_else(|| bad("short"))? |= 0xf0;
            raw
        }
        33 => {
            let mut raw = raw;
            let at = hevc_sps_id_at(&raw)?;
            raw[2] |= 0xf0;
            renumber(&raw, at, ONLY)?
        }
        34 => {
            // Its own number, then that of the sequence parameter set.
            let raw = renumber(&raw, 16, id)?;
            renumber(&raw, 16 + 9, ONLY)?
        }
        k if k < 32 => {
            let first = raw.get(2).ok_or_else(|| bad("short"))? >> 7 == 1;
            if !first {
                return Err(bad("slices"));
            }
            let at = 16 + 1 + usize::from((16..=23).contains(&k));
            renumber(&raw, at, id)?
        }
        _ => raw,
    };
    Ok(escape(&new))
}

// ------------------------------------------------------------------- header

/// Contents of an `avcC` or `hvcC` record.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// Everything in front of the parameter sets.
    head: Vec<u8>,
    pub sets: Vec<Vec<u8>>,
    /// What follows them (H.264 High profile).
    tail: Vec<u8>,
    /// Bytes per length prefix.
    pub length_size: usize,
}

fn take<'a>(data: &mut &'a [u8], n: usize) -> Fail<&'a [u8]> {
    if data.len() < n {
        return Err(bad("header"));
    }
    let (a, b) = data.split_at(n);
    *data = b;
    Ok(a)
}

fn take_sets(rest: &mut &[u8], count: usize, sets: &mut Vec<Vec<u8>>) -> Fail<()> {
    for _ in 0..count {
        let len = take(rest, 2)?;
        let nal = take(rest, usize::from(len[0]) << 8 | usize::from(len[1]))?;
        if nal.len() > 2 {
            sets.push(nal.to_vec());
        }
    }
    Ok(())
}

impl Header {
    pub fn read(codec: Codec, data: &[u8]) -> Fail<Self> {
        let mut rest = data;
        let mut sets = Vec::new();
        if data.first() != Some(&1) {
            return Err(bad("header"));
        }
        match codec {
            Codec::H264 => {
                let head = take(&mut rest, 5)?.to_vec();
                for mask in [0x1f, 0xff] {
                    let n = take(&mut rest, 1)?[0] & mask;
                    take_sets(&mut rest, n.into(), &mut sets)?;
                }
                let length_size = usize::from(head[4] & 3) + 1;
                Ok(Self { head, sets, tail: rest.to_vec(), length_size })
            }
            Codec::Hevc => {
                let head = take(&mut rest, 22)?.to_vec();
                for _ in 0..take(&mut rest, 1)?[0] {
                    let h = take(&mut rest, 3)?;
                    take_sets(&mut rest, usize::from(h[1]) << 8 | usize::from(h[2]), &mut sets)?;
                }
                let length_size = usize::from(head[21] & 3) + 1;
                Ok(Self { head, sets, tail: Vec::new(), length_size })
            }
        }
    }

    /// The record for a file that also has `extra` parameter sets.
    pub fn with(&self, codec: Codec, extra: &[Vec<u8>]) -> Vec<u8> {
        let mut out = self.head.clone();
        let list = |k: u8| self.sets.iter().chain(extra).filter(move |n| kind(codec, n) == k);
        let put = |out: &mut Vec<u8>, k: u8| {
            for nal in list(k) {
                out.extend_from_slice(&(nal.len() as u16).to_be_bytes());
                out.extend_from_slice(nal);
            }
        };
        match codec {
            Codec::H264 => {
                out[4] |= 3;
                out.push(0xe0 | list(7).count() as u8);
                put(&mut out, 7);
                out.push(list(8).count() as u8);
                put(&mut out, 8);
                out.extend_from_slice(&self.tail);
            }
            Codec::Hevc => {
                out[21] |= 3;
                let kinds: Vec<u8> = [32, 33, 34, 39, 40].into_iter().filter(|k| list(*k).count() > 0).collect();
                out.push(kinds.len() as u8);
                for k in kinds {
                    // Every parameter set there is can be found here.
                    out.push(0x80 | k);
                    out.extend_from_slice(&(list(k).count() as u16).to_be_bytes());
                    put(&mut out, k);
                }
            }
        }
        out
    }

    /// H.264: the level as x264 writes it, `41` for 4.1.
    pub fn h264_level(&self) -> u8 {
        self.head[3]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_joins_frames() {
        let frame = [0, 2, 0x65, 1, 0, 1, 0x41];
        let nals = split(&frame, 2).unwrap();
        assert_eq!(nals, vec![&[0x65, 1][..], &[0x41]]);
        assert_eq!(join(&nals), [0, 0, 0, 2, 0x65, 1, 0, 0, 0, 1, 0x41]);
        assert!(split(&frame[..5], 2).is_err());
        assert!(split(&[0, 9, 1], 2).is_err());
    }

    #[test]
    fn numbers_change_without_moving_bits() {
        for bit in 0..8 {
            // The bit at 8 + `bit` is a 1 (number 0), the ones around it alternate.
            let mut data = vec![0xff, 0b0101_0101, 0xab, 0xcd];
            data[1] |= 0x80 >> bit;
            for id in [15u8, 22, 30] {
                let new = renumber(&data, 8 + bit, id).unwrap();
                assert_eq!(new.len(), 5);
                assert_eq!(new[3..], data[2..]);
                let mut a = Bits::new(&new, 0);
                let mut b = Bits::new(&data, 0);
                assert_eq!(a.bits(8 + bit).unwrap(), b.bits(8 + bit).unwrap());
                assert_eq!((a.ue().unwrap(), b.ue().unwrap()), (id.into(), 0));
                assert_eq!(a.bits(7 - bit).unwrap(), b.bits(7 - bit).unwrap());
            }
        }
        assert!(renumber(&[0, 0], 3, 15).is_err());
    }

    #[test]
    fn escapes_start_codes() {
        let raw = [0, 0, 1, 0, 0, 0, 5, 0, 0, 3];
        let e = escape(&raw);
        assert_eq!(e, [0, 0, 3, 1, 0, 0, 3, 0, 5, 0, 0, 3, 3]);
        assert_eq!(unescape(&e), raw);
    }

    #[test]
    fn header_takes_more_parameter_sets() {
        // SPS 0 and PPS 0, two-byte lengths, High profile tail.
        let avcc = [1, 100, 0, 31, 0xfd, 0xe1, 0, 5, 0x67, 100, 0, 31, 0x80, 1, 0, 3, 0x68, 0xc0, 0, 0xfd, 0xf8, 0xf8, 0];
        let h = Header::read(Codec::H264, &avcc).unwrap();
        assert_eq!((h.length_size, h.sets.len(), h.h264_level()), (2, 2, 31));
        assert_eq!(free_number(Codec::H264, &h).unwrap(), 1);
        let more = h.with(Codec::H264, &[vec![0x67, 100, 0, 31, 0x40], vec![0x68, 0x40, 0]]);
        let again = Header::read(Codec::H264, &more).unwrap();
        assert_eq!((again.length_size, again.sets.len()), (4, 4));
        assert_eq!(more[more.len() - 4..], avcc[avcc.len() - 4..]);
        assert_eq!(free_number(Codec::H264, &again).unwrap(), 2);
        assert!(Header::read(Codec::H264, &avcc[..9]).is_err());
        assert!(Header::read(Codec::H264, &[0, 0, 0, 1, 0x67]).is_err());
    }

    #[test]
    fn knows_where_copying_can_start() {
        assert!(can_start(Codec::H264, &[&[6, 0], &[0x65, 0]]));
        assert!(!can_start(Codec::H264, &[&[6, 0], &[0x41, 0]]), "a recovery point still refers back");
        let mut cra = [21 << 1, 1, 0x80];
        assert!(can_start(Codec::Hevc, &[&cra]));
        assert!(!can_start(Codec::Hevc, &[&[1 << 1, 1, 0x80]]));
        mark_splice(&mut cra);
        assert_eq!((kind(Codec::Hevc, &cra), cra[0] & 1), (18, 0));
    }
}
