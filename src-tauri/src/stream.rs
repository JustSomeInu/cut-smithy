//! Hands the open file to the player on Linux.
//!
//! WebKitGTK plays media with GStreamer, which cannot read Tauri's `asset:`
//! addresses. So a small HTTP server on 127.0.0.1 serves the one file that is
//! open, under a random address that only the window knows. Other systems use
//! `asset:` and never start it.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const MAX_REQUEST: u64 = 16 * 1024;

struct Open {
    token: String,
    path: PathBuf,
}

type Shared = Arc<Mutex<Option<Open>>>;

#[derive(Default)]
pub struct Streamer {
    open: Shared,
    port: Mutex<Option<u16>>,
}

impl Streamer {
    /// The address of this file. The one given out before ends here.
    pub fn url(&self, path: &Path) -> io::Result<String> {
        let port = self.port()?;
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let token = match &*open {
            Some(o) if o.path == path => o.token.clone(),
            _ => uuid::Uuid::new_v4().simple().to_string(),
        };
        *open = Some(Open { token: token.clone(), path: path.to_path_buf() });
        Ok(format!("http://127.0.0.1:{port}/{token}"))
    }

    fn port(&self) -> io::Result<u16> {
        let mut port = self.port.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(port) = *port {
            return Ok(port);
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let number = listener.local_addr()?.port();
        let open = self.open.clone();
        std::thread::Builder::new().name("stream".into()).spawn(move || {
            for connection in listener.incoming() {
                let Ok(connection) = connection else {
                    std::thread::sleep(Duration::from_millis(100)); // e.g. too many open files
                    continue;
                };
                let open = open.clone();
                // An error is a player that went away.
                let _ = std::thread::Builder::new().spawn(move || answer(connection, &open));
            }
        })?;
        *port = Some(number);
        Ok(number)
    }
}

fn answer(mut out: TcpStream, open: &Shared) -> io::Result<()> {
    out.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut lines = BufReader::new(out.try_clone()?.take(MAX_REQUEST)).lines();
    let first = lines.next().unwrap_or_else(|| Ok(String::new()))?;
    let mut range = None;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            }
        }
    }
    let mut words = first.split(' ');
    let (method, target) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let path = {
        let open = open.lock().unwrap_or_else(PoisonError::into_inner);
        open.as_ref().filter(|o| target.strip_prefix('/') == Some(&o.token)).map(|o| o.path.clone())
    };
    let file = path.and_then(|p| Some((File::open(&p).ok()?, mime(&p))));
    let Some((mut file, mime)) = file.filter(|_| matches!(method, "GET" | "HEAD")) else {
        return out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    let size = file.metadata()?.len();
    let (status, start, end) = match range.as_deref().map(|r| part(r, size)) {
        None | Some(Part::All) => ("200 OK", 0, size),
        Some(Part::Bytes(start, end)) => ("206 Partial Content", start, end),
        Some(Part::Outside) => {
            let head = format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return out.write_all(head.as_bytes());
        }
    };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nConnection: close\r\n",
        end - start
    );
    if status.starts_with("206") {
        head += &format!("Content-Range: bytes {start}-{}/{size}\r\n", end - 1);
    }
    out.write_all((head + "\r\n").as_bytes())?;
    if method == "GET" {
        file.seek(SeekFrom::Start(start))?;
        io::copy(&mut file.take(end - start), &mut out)?;
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Part {
    /// No range that is understood: the whole file.
    All,
    /// From here up to, not including, there.
    Bytes(u64, u64),
    Outside,
}

fn part(range: &str, size: u64) -> Part {
    let Some((from, to)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-')) else { return Part::All };
    let (start, end) = match (from.trim().parse::<u64>(), to.trim().parse::<u64>()) {
        (Ok(from), Ok(to)) if from <= to => (from, size.min(to.saturating_add(1))),
        (Ok(from), Err(_)) if to.trim().is_empty() => (from, size),
        (Err(_), Ok(last)) if from.trim().is_empty() => (size.saturating_sub(last), size),
        _ => return Part::All,
    };
    if start < end { Part::Bytes(start, end) } else { Part::Outside }
}

fn mime(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "ts" | "mts" | "m2ts" => "video/mp2t",
        "mpg" | "mpeg" => "video/mpeg",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "mka" => "audio/x-matroska",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(url: &str, method: &str, range: &str) -> (String, Vec<u8>) {
        let (host, token) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut c = TcpStream::connect(host).unwrap();
        let range = if range.is_empty() { String::new() } else { format!("range: {range}\r\n") };
        c.write_all(format!("{method} /{token} HTTP/1.1\r\nHost: {host}\r\n{range}\r\n").as_bytes()).unwrap();
        let mut all = Vec::new();
        c.read_to_end(&mut all).unwrap();
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (String::from_utf8(all[..at].to_vec()).unwrap(), all[at + 4..].to_vec())
    }

    #[test]
    fn only_the_open_file_is_served_and_in_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("ä b.mp4"), tmp.path().join("b.mkv"));
        std::fs::write(&a, b"0123456789").unwrap();
        std::fs::write(&b, b"other").unwrap();
        let s = Streamer::default();
        let url = s.url(&a).unwrap();
        assert_eq!(url, s.url(&a).unwrap(), "asked again, the address stays");

        let (head, body) = ask(&url, "GET", "");
        assert!(head.starts_with("HTTP/1.1 200") && head.contains("video/mp4") && head.contains("Accept-Ranges: bytes"), "{head}");
        assert_eq!(body, b"0123456789");
        for (range, bytes, says) in [("bytes=2-4", "234", "2-4/10"), ("bytes=7-", "789", "7-9/10"), ("bytes=-2", "89", "8-9/10"), ("bytes=8-99", "89", "8-9/10")] {
            let (head, body) = ask(&url, "GET", range);
            assert!(head.starts_with("HTTP/1.1 206") && head.contains(&format!("bytes {says}")), "{head}");
            assert_eq!(body, bytes.as_bytes());
        }
        assert!(ask(&url, "GET", "bytes=10-").0.starts_with("HTTP/1.1 416"));
        let (head, body) = ask(&url, "HEAD", "");
        assert!(head.contains("Content-Length: 10") && body.is_empty(), "{head}");

        let (base, _) = url.rsplit_once('/').unwrap();
        for wrong in [format!("{base}/"), format!("{base}/x"), format!("{url}/.."), format!("{base}/../b.mkv")] {
            assert!(ask(&wrong, "GET", "").0.starts_with("HTTP/1.1 404"), "{wrong}");
        }
        assert!(ask(&url, "POST", "").0.starts_with("HTTP/1.1 404"));
        assert_eq!(ask(&s.url(&b).unwrap(), "GET", "").1, b"other");
        assert!(ask(&url, "GET", "").0.starts_with("HTTP/1.1 404"), "the file opened before is no longer served");
    }

    #[test]
    fn odd_ranges() {
        assert_eq!(part("bytes=0-0", 5), Part::Bytes(0, 1));
        assert_eq!(part("bytes=-9", 5), Part::Bytes(0, 5));
        assert_eq!(part("bytes=0-", 0), Part::Outside);
        for all in ["bytes=4-2", "bytes=a-b", "items=0-1", "bytes=0-1,3-4", "bytes=-"] {
            assert_eq!(part(all, 5), Part::All, "{all}");
        }
    }
}
