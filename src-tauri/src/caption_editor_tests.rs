use super::*;
use crate::jobs;
use crate::media;
use crate::tools::Encoders;
use tokio_util::sync::CancellationToken;

const PLAIN: Style = Style { size: Size::Medium, top: false, boxed: false };

fn line(start: f64, end: f64, text: &str) -> Line {
    Line { start, end, text: text.into() }
}

fn edited(cues: Vec<Line>) -> Edited {
    Edited { language: "de".into(), cues }
}

fn tools() -> Option<Tools> {
    let ok = std::process::Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success());
    ok.then(|| Tools { ffmpeg: "ffmpeg".into(), ffprobe: "ffprobe".into(), drops_packets: false, encoders: Encoders::default() })
}

fn make(path: &Path, args: &str) -> String {
    let status = std::process::Command::new("ffmpeg").args(["-v", "error"]).args(args.split(' ')).arg(path).status().unwrap();
    assert!(status.success());
    path_str(path)
}

fn request(input: &str, how: How, cues: Vec<Line>) -> Request {
    Request { input: input.into(), captions: edited(cues), how, style: PLAIN, track: None, output_dir: None }
}

async fn burn(tools: &Tools, request: &Request) -> String {
    let info = media::probe(&tools.ffprobe, &request.input).await.unwrap();
    let plan = plan_burn(request, &info, &tools.engine()).unwrap();
    let tmp = plan.temp_dir.clone().unwrap();
    let mut done = jobs::run(tools, &Default::default(), plan, CancellationToken::new(), |_| {}).await.unwrap();
    assert!(!Path::new(&tmp).exists(), "the script and the font are gone");
    assert_eq!(done.warnings, "", "the user would be told");
    done.outputs.remove(0)
}

/// Mean brightness of a part of the picture (`crop` filter values) at a time.
fn brightness(file: &str, time: &str, crop: &str) -> f64 {
    let filter = format!("crop={crop},scale=1:1:flags=area,format=gray");
    let out = std::process::Command::new("ffmpeg").args(["-v", "error", "-ss", time, "-i", file, "-frames:v", "1", "-vf", &filter, "-f", "rawvideo", "-"]).output().unwrap();
    f64::from(out.stdout[0])
}

#[test]
fn reads_srt_and_vtt_as_programs_write_them() {
    let srt = "1\r\n00:00:01,500 --> 00:00:03,000\r\nGrüße,\r\naus Wien\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,000 X1:10\r\nZwei\r\n3\r\n00:01:00,000 --> 00:01:01,000\r\n42\r\n\r\n";
    let want = [line(1.5, 3.0, "Grüße,\naus Wien"), line(4.0, 5.0, "Zwei"), line(60.0, 61.0, "42")];
    assert_eq!(parse(srt), want);
    let vtt = "WEBVTT\n\nNOTE no caption\n\nintro\n00:01.000 --> 00:02.500 align:start\nHello\n\n01:00:00.000 --> 01:00:01.000\nBye\n";
    assert_eq!(parse(vtt), [line(1.0, 2.5, "Hello"), line(3600.0, 3601.0, "Bye")]);
    assert!(parse("just text\n1 --> 2\n").is_empty());
}

#[test]
fn reads_old_encodings() {
    assert_eq!(decode(b"Gr\xfc\xdfe \x96 \x80"), "Grüße – €");
    assert_eq!(decode("\u{feff}Grüße".as_bytes()), "Grüße");
    let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain("Grüße".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    assert_eq!(decode(&utf16), "Grüße");
}

#[test]
fn saves_over_the_edited_file_only() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("clip.mp4");
    let cues = edited(vec![line(2.0, 3.0, "zwei"), line(0.0, 1.0, " eins \n\n noch \n"), line(4.0, 5.0, "  ")]);
    let first = save_file(&video, None, &cues).unwrap();
    assert_eq!(first, dir.path().join("clip.srt"));
    // In order, and no empty line that would end a caption.
    assert_eq!(read_file(&first).unwrap(), [line(0.0, 1.0, "eins\nnoch"), line(2.0, 3.0, "zwei")]);
    assert_eq!(save_file(&video, None, &cues).unwrap(), dir.path().join("clip (2).srt"), "a file of someone else stays");
    let new = edited(vec![line(0.0, 1.0, "neu")]);
    assert_eq!(save_file(&video, Some(&first), &new).unwrap(), first);
    assert_eq!(read_file(&first).unwrap(), new.cues);
    let vtt = dir.path().join("clip.vtt");
    assert_eq!(save_file(&video, Some(&vtt), &new).unwrap(), dir.path().join("clip (3).srt"));
    assert_eq!(save_file(&video, Some(&first), &edited(vec![])).unwrap_err().message, "there are no captions to save");
    assert_eq!(read_file(&first).unwrap(), new.cues);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3, "nothing is left behind");
}

#[test]
fn text_cannot_become_a_command() {
    assert_eq!(ass_text("a\nb <i>c</i> <font color=\"red\">d</font>"), "a\\Nb {\\i1}c{\\i0} d");
    assert_eq!(ass_text("{x} C:\\New 1 < 2 > 0"), "\\{x\\} C:\\\u{2060}New 1 < 2 > 0");
    assert_eq!(ass_text("{\\an8}oben"), "oben");
}

#[tokio::test]
async fn a_track_is_found_and_replaced_in_a_copy() {
    let Some(tools) = tools() else { return };
    let dir = tempfile::tempdir().unwrap();
    for ext in ["mp4", "mkv"] {
        let file = make(&dir.path().join(format!("a-{ext}.{ext}")), "-f lavfi -i testsrc2=s=128x72:r=25:d=4 -f lavfi -i sine=d=4 -map 0 -map 1 -c:v mpeg4 -bf 2");
        let size = fs::metadata(&file).unwrap().len();
        let info = media::probe(&tools.ffprobe, &file).await.unwrap();
        assert!(find(&tools, &info).await.is_none());
        let first = save_track(&tools, &request(&file, How::Track, vec![line(1.0, 2.0, "Fehla")]), &CancellationToken::new()).await.unwrap();
        assert_eq!(first, dir.path().join(format!("a-{ext}-captions.{ext}")));
        let info = media::probe(&tools.ffprobe, &path_str(&first)).await.unwrap();
        let found = find(&tools, &info).await.unwrap();
        assert_eq!((found.captions.language.as_str(), found.captions.cues), ("de", vec![line(1.0, 2.0, "Fehla")]));
        let Origin::Track { index } = found.origin else { panic!("{:?}", found.origin) };
        let again = Request { track: Some(index), ..request(&path_str(&first), How::Track, vec![line(1.2, 2.0, "Fehler")]) };
        let second = save_track(&tools, &again, &CancellationToken::new()).await.unwrap();
        let info = media::probe(&tools.ffprobe, &path_str(&second)).await.unwrap();
        assert_eq!(info.streams.len(), 3, "the wrong ones are gone");
        assert_eq!(find(&tools, &info).await.unwrap().captions.cues, [line(1.2, 2.0, "Fehler")]);
        assert_eq!(fs::metadata(&file).unwrap().len(), size);
    }
}

#[tokio::test]
async fn captions_are_drawn_where_and_when_they_belong() {
    let Some(tools) = tools() else { return };
    let dir = tempfile::tempdir().unwrap();
    // Starts at 1.4 s, as MPEG-TS does, and has sound that MP4 cannot take.
    let file = make(&dir.path().join("black.ts"), "-f lavfi -i color=black:s=640x360:r=25:d=4 -f lavfi -i sine=d=4 -c:v mpeg2video -c:a mp2");
    let cues = vec![line(1.0, 2.0, "MMMMMMMMMMMM"), line(3.0, 3.5, "MMMMMMMMMMMM")];
    let out = burn(&tools, &request(&file, How::Burn, cues.clone())).await;
    assert!(out.ends_with("black-captions.mp4"));
    let info = media::probe(&tools.ffprobe, &out).await.unwrap();
    assert_eq!(info.streams.iter().map(|t| t.codec.as_str()).collect::<Vec<_>>(), ["h264", "aac"]);
    assert!((info.duration - 4.0).abs() < 0.1, "{}", info.duration);
    let (bottom, top) = ("320:40:160:300", "320:40:160:20");
    let look = |file: &str, time: &str| (brightness(file, time, bottom) > 12.0, brightness(file, time, top) > 12.0);
    assert_eq!(["0.8", "1.1", "1.9", "2.1", "3.2"].map(|t| look(&out, t)), [(false, false), (true, false), (true, false), (false, false), (true, false)]);
    let above = Request { style: Style { top: true, boxed: true, size: Size::Large }, ..request(&file, How::Burn, cues) };
    let out = burn(&tools, &above).await;
    assert!(out.ends_with("black-captions (2).mp4"));
    assert_eq!(look(&out, "1.5"), (false, true));
}

#[tokio::test]
async fn turned_videos_stay_upright() {
    let Some(tools) = tools() else { return };
    let dir = tempfile::tempdir().unwrap();
    let flat = make(&dir.path().join("flat.mp4"), "-f lavfi -i color=black:s=640x360:r=25:d=1 -c:v mpeg4");
    crate::rotate::turn(Path::new(&flat), 90).unwrap();
    let out = burn(&tools, &request(&flat, How::Burn, vec![line(0.0, 1.0, "MMMMMM")])).await;
    let info = media::probe(&tools.ffprobe, &out).await.unwrap();
    assert_eq!((info.streams[0].width, info.streams[0].height, info.streams[0].rotation), (Some(360), Some(640), 0));
    assert!(brightness(&out, "0.5", "120:30:120:570") > 12.0);
}

/// HDR keeps its ten bits and its colors.
#[tokio::test]
async fn hdr_stays_hdr() {
    let Some(tools) = tools() else { return };
    let dir = tempfile::tempdir().unwrap();
    let args = "-f lavfi -i color=black:s=320x180:r=25:d=0.4 -c:v libx265 -x265-params log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc -pix_fmt yuv420p10le";
    let file = make(&dir.path().join("hdr.mp4"), args);
    let out = burn(&tools, &request(&file, How::Burn, vec![line(0.0, 0.4, "MMMMMM")])).await;
    let info = media::probe(&tools.ffprobe, &out).await.unwrap();
    let v = &info.streams[0];
    assert_eq!((v.codec.as_str(), v.pix_fmt.as_deref(), v.color_transfer.as_deref()), ("hevc", Some("yuv420p10le"), Some("arib-std-b67")));
}

#[test]
fn paths_survive_the_filter() {
    let Some(_) = tools() else { return };
    let dir = tempfile::tempdir().unwrap();
    let name = if cfg!(windows) { "it's [a], b; c" } else { "it's [a], b; c: \\d" };
    let odd = dir.path().join(name);
    fs::create_dir_all(&odd).unwrap();
    let cues = Captions { language: "de".into(), cues: vec![Cue { start: 0.0, end: 1.0, text: "x".into() }] };
    fs::write(odd.join("c.ass"), to_ass(&cues, (640, 360), PLAIN)).unwrap();
    let filter = format!("subtitles=filename={}:fontsdir={}", filter_value(&path_str(&odd.join("c.ass"))), filter_value(&path_str(&odd)));
    let out = std::process::Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=s=64x36:d=0.1", "-vf", &filter, "-f", "null", "-"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
