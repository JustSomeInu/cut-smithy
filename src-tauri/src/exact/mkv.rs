//! Reads the video frames that ffmpeg writes as Matroska to a pipe. Only one
//! track, no lacing: exactly what ffmpeg makes of `-map 0:v:0 -f matroska`.

use tokio::io::{AsyncRead, AsyncReadExt};

pub struct Frame {
    pub ms: i64,
    pub data: Vec<u8>,
}

pub struct Reader<R> {
    from: R,
    /// The codec's header (`avcC`, `hvcC`).
    pub private: Vec<u8>,
    cluster: i64,
    /// End of file, or an element that ended the stream.
    done: bool,
}

const SEGMENT: u32 = 0x1853_8067;
const CLUSTER: u32 = 0x1F43_B675;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK: u32 = 0xAE;
const PRIVATE: u32 = 0x63A2;
const TIME: u32 = 0xE7;
const GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const SIMPLE_BLOCK: u32 = 0xA3;
const LARGEST: u64 = 1 << 30;

fn broken() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, "unexpected Matroska data")
}

impl<R: AsyncRead + Unpin> Reader<R> {
    pub fn new(from: R) -> Self {
        Self { from, private: Vec::new(), cluster: 0, done: false }
    }

    /// Element number and size; `None` at the end. An unknown size is `u64::MAX`.
    async fn element(&mut self) -> std::io::Result<Option<(u32, u64)>> {
        let first = match self.from.read_u8().await {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        };
        let extra = first.leading_zeros();
        if extra > 3 {
            return Err(broken());
        }
        let mut id = u32::from(first);
        for _ in 0..extra {
            id = id << 8 | u32::from(self.from.read_u8().await?);
        }
        let first = self.from.read_u8().await?;
        let extra = first.leading_zeros();
        if extra > 7 {
            return Err(broken());
        }
        let mut size = u64::from(first) & (0x7f >> extra);
        for _ in 0..extra {
            size = size << 8 | u64::from(self.from.read_u8().await?);
        }
        let unknown = (1u64 << (7 * (extra + 1))) - 1;
        Ok(Some((id, if size == unknown { u64::MAX } else { size })))
    }

    async fn bytes(&mut self, size: u64) -> std::io::Result<Vec<u8>> {
        if size > LARGEST {
            return Err(broken());
        }
        let mut data = vec![0; size as usize];
        self.from.read_exact(&mut data).await?;
        Ok(data)
    }

    /// The next frame. The header is known once the first one was read.
    pub async fn next(&mut self) -> std::io::Result<Option<Frame>> {
        while !self.done {
            let Some((id, size)) = self.element().await? else {
                self.done = true;
                break;
            };
            match id {
                // Go inside.
                SEGMENT | CLUSTER | TRACKS | TRACK | GROUP => {}
                PRIVATE => self.private = self.bytes(size).await?,
                TIME => self.cluster = self.bytes(size).await?.iter().fold(0, |n, b| n << 8 | i64::from(*b)),
                BLOCK | SIMPLE_BLOCK => {
                    let mut data = self.bytes(size).await?;
                    if data.len() < 4 || data[0] != 0x81 || data[3] & 0x06 != 0 {
                        return Err(broken());
                    }
                    let ms = self.cluster + i64::from(i16::from_be_bytes([data[1], data[2]]));
                    data.drain(..4);
                    return Ok(Some(Frame { ms, data }));
                }
                _ => {
                    self.bytes(size).await?;
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_frames_and_header() {
        let mut file = vec![0x1A, 0x45, 0xDF, 0xA3, 0x81, 0];
        file.extend([0x18, 0x53, 0x80, 0x67, 0x01, 255, 255, 255, 255, 255, 255, 255]);
        file.extend([0x16, 0x54, 0xAE, 0x6B, 0x87, 0xAE, 0x85, 0x63, 0xA2, 0x82, 7, 8]);
        file.extend([0x1F, 0x43, 0xB6, 0x75, 0x90, 0xE7, 0x82, 1, 0, 0xA3, 0x85, 0x81, 0xff, 0xfe, 0x80, 9]);
        file.extend([0xA0, 0x87, 0xA1, 0x85, 0x81, 0, 3, 0, 4]);
        let mut r = Reader::new(&file[..]);
        let a = r.next().await.unwrap().unwrap();
        assert_eq!((a.ms, a.data, r.private.clone()), (254, vec![9], vec![7, 8]));
        let b = r.next().await.unwrap().unwrap();
        assert_eq!((b.ms, b.data), (259, vec![4]));
        assert!(r.next().await.unwrap().is_none());
        assert!(Reader::new(&[0u8, 1, 2][..]).next().await.is_err());
    }
}
