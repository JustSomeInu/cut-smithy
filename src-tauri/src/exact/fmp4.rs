//! Writes one video track as fragmented MP4, so that ffmpeg can read it from a
//! pipe with exact times and the header we give it.

pub struct Track {
    /// Four-letter code of the sample format (`avc1`, `hvc1` …).
    pub tag: [u8; 4],
    /// `avcC` or `hvcC` record.
    pub header: Vec<u8>,
    pub width: u16,
    pub height: u16,
    /// Time units per second.
    pub timescale: u32,
    /// Pixel shape, if not square.
    pub pixel: Option<(u32, u32)>,
    /// Primaries, transfer, matrix by number, and full range.
    pub color: Option<(u16, u16, u16, bool)>,
    pub matrix: Option<[i32; 9]>,
}

pub struct Sample {
    pub data: Vec<u8>,
    pub key: bool,
    /// Decoding time, its distance to the next one, and how much later the frame is shown.
    pub dts: u64,
    pub duration: u32,
    pub delay: u32,
}

fn boxed(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let len: usize = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut out = Vec::with_capacity(len);
    out.extend((len as u32).to_be_bytes());
    out.extend(name);
    parts.iter().for_each(|p| out.extend_from_slice(p));
    out
}

fn numbers(list: &[u32]) -> Vec<u8> {
    list.iter().flat_map(|n| n.to_be_bytes()).collect()
}

const PLAIN: [i32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

/// The start of the file.
pub fn start(t: &Track) -> Vec<u8> {
    let bytes = |m: [i32; 9]| m.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>();
    let ftyp = boxed(b"ftyp", &[b"iso6", &numbers(&[0]), b"iso6mp41"]);
    let mvhd = boxed(b"mvhd", &[&numbers(&[0, 0, 0, 1000, 0, 0x10000, 0x0100_0000, 0, 0]), &bytes(PLAIN), &[0; 24], &numbers(&[2])]);
    let size = [u32::from(t.width) << 16, u32::from(t.height) << 16];
    let tkhd = boxed(b"tkhd", &[&numbers(&[3, 0, 0, 1, 0, 0, 0, 0, 0, 0]), &bytes(t.matrix.unwrap_or(PLAIN)), &numbers(&size)]);
    let mdhd = boxed(b"mdhd", &[&numbers(&[0, 0, 0, t.timescale, 0, 0x55c4_0000])]);
    let hdlr = boxed(b"hdlr", &[&numbers(&[0, 0]), b"vide", &[0; 12], b"video\0"]);

    let mut entry = vec![0u8; 78];
    entry[7] = 1;
    entry[24..26].copy_from_slice(&t.width.to_be_bytes());
    entry[26..28].copy_from_slice(&t.height.to_be_bytes());
    entry[28..36].copy_from_slice(&numbers(&[0x0048_0000, 0x0048_0000]));
    entry[41] = 1;
    entry[74..78].copy_from_slice(&[0, 0x18, 0xff, 0xff]);
    let config = boxed(if t.tag.starts_with(b"a") { b"avcC" } else { b"hvcC" }, &[&t.header]);
    let pixel = t.pixel.map(|(h, v)| boxed(b"pasp", &[&numbers(&[h, v])])).unwrap_or_default();
    let color = t.color.map(|(p, c, m, full)| {
        let n: Vec<u8> = [p, c, m].iter().flat_map(|n| n.to_be_bytes()).collect();
        boxed(b"colr", &[b"nclx", &n, &[if full { 0x80 } else { 0 }]])
    });
    let sample = boxed(&t.tag, &[&entry, &config, &color.unwrap_or_default(), &pixel]);

    let empty = numbers(&[0, 0]);
    let tables = [
        boxed(b"stsd", &[&numbers(&[0, 1]), &sample]),
        boxed(b"stts", &[&empty]),
        boxed(b"stsc", &[&empty]),
        boxed(b"stsz", &[&numbers(&[0, 0, 0])]),
        boxed(b"stco", &[&empty]),
    ]
    .concat();
    let data = boxed(b"dinf", &[&boxed(b"dref", &[&numbers(&[0, 1]), &boxed(b"url ", &[&numbers(&[1])])])]);
    let minf = boxed(b"minf", &[&boxed(b"vmhd", &[&numbers(&[1, 0, 0])]), &data, &boxed(b"stbl", &[&tables])]);
    let trak = boxed(b"trak", &[&tkhd, &boxed(b"mdia", &[&mdhd, &hdlr, &minf])]);
    let mvex = boxed(b"mvex", &[&boxed(b"trex", &[&numbers(&[0, 1, 1, 0, 0, 0])])]);
    [ftyp, boxed(b"moov", &[&mvhd, &trak, &mvex])].concat()
}

/// Some frames that follow the ones before.
pub fn fragment(number: u32, samples: &[Sample]) -> Vec<u8> {
    const KEY: u32 = 0x0200_0000;
    const OTHER: u32 = 0x0101_0000;
    let table: Vec<u8> = samples.iter().flat_map(|s| numbers(&[s.duration, s.data.len() as u32, if s.key { KEY } else { OTHER }, s.delay])).collect();
    let first = samples.first().map_or(0, |s| s.dts);
    let build = |offset: u32| {
        let trun = boxed(b"trun", &[&numbers(&[0xf01, samples.len() as u32, offset]), &table]);
        let tfdt = boxed(b"tfdt", &[&numbers(&[0x0100_0000]), &first.to_be_bytes()]);
        let traf = boxed(b"traf", &[&boxed(b"tfhd", &[&numbers(&[0x02_0000, 1])]), &tfdt, &trun]);
        boxed(b"moof", &[&boxed(b"mfhd", &[&numbers(&[0, number])]), &traf])
    };
    let size = build(0).len() as u32;
    let mut out = build(size + 8);
    let data: usize = samples.iter().map(|s| s.data.len()).sum();
    out.extend((data as u32 + 8).to_be_bytes());
    out.extend(b"mdat");
    samples.iter().for_each(|s| out.extend_from_slice(&s.data));
    out
}
