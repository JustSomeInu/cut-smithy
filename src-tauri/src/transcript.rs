//! The speech of the open video as text, to cut by it. Uses the recogniser of the
//! captions and adds, for every word, the best moment to cut before it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::captions::{self, Cancel, Error, Options, Word, RATE};
use crate::error::{ApiError, ApiResult};
use crate::subtitles;
use crate::tools::Tools;

#[derive(Debug, Clone, Deserialize)]
pub struct Request {
    pub input: String,
    /// The audio stream to listen to.
    pub stream: u32,
    /// Two-letter code of the spoken language; None = find out.
    pub language: Option<String>,
    /// Id of one of `captions::MODELS`.
    pub model: String,
}

impl Request {
    pub fn validate(&self) -> ApiResult<PathBuf> {
        subtitles::check(&self.model, self.language.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spoken {
    /// Includes the space before it, if there is one.
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// Where to cut between the word before and this one.
    pub cut: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transcript {
    pub language: String,
    /// Empty when no speech was found.
    pub words: Vec<Spoken>,
    /// Where to cut after the last word.
    pub end: f64,
}

/// Recognises words; the real one is `captions::transcribe_words`.
pub type Listen = fn(&Path, &[f32], &Options, &Cancel, &mut dyn FnMut(f32)) -> Result<captions::Transcript, Error>;

pub fn recognise(model: &Path, sound: &[f32], options: &Options, cancel: &Cancel, progress: &mut dyn FnMut(f32)) -> Result<captions::Transcript, Error> {
    captions::transcribe_words(model, sound, options, cancel, progress)
}

/// Write down what is said. `progress` gets 0 to 1, from the moment the sound is read.
pub async fn make(tools: &Tools, request: &Request, model: &Path, cancel: &CancellationToken, listen: Listen, progress: impl Fn(f64) + Send + 'static) -> ApiResult<Transcript> {
    let Some(sound) = subtitles::samples(tools, &request.input, Some(request.stream), cancel).await? else {
        return Err(ApiError::new("the file has no sound"));
    };
    let options = Options { language: request.language.clone(), translate: false };
    let model = model.to_path_buf();
    subtitles::work(cancel, progress, move |stop, show| {
        let heard = listen(&model, &sound, &options, stop, show)?;
        let mut cuts = cut_points(&heard.words, &sound);
        let end = cuts.pop().unwrap_or(0.0);
        let words = heard.words.into_iter().zip(cuts).map(|(w, cut)| Spoken { text: w.text, start: w.start, end: w.end, cut }).collect();
        Ok(Transcript { language: heard.language, words, end })
    })
    .await
}

/// Before a word that follows a pause, this much of the pause stays with it.
const LEAD: f64 = 0.15;
/// A gap between words that can be heard as a pause.
const PAUSE: f64 = 0.4;

/// The moments to cut before each word, and after the last one. The times of the
/// words are only good to about a tenth of a second, so the quietest moment near
/// the gap between two words is taken.
fn cut_points(words: &[Word], sound: &[f32]) -> Vec<f64> {
    let length = sound.len() as f64 / RATE as f64;
    let middle = |w: &Word| (w.start + w.end.max(w.start)) / 2.0;
    let mut last = 0.0;
    (0..=words.len())
        .map(|i| {
            let before = i.checked_sub(1).map(|i| &words[i]);
            let (wanted, from, to) = match (before, words.get(i)) {
                (None, None) => (0.0, 0.0, 0.0),
                (None, Some(next)) => (next.start - LEAD, next.start - 2.0 * LEAD, next.start),
                (Some(prev), None) => (prev.end + LEAD, prev.end, prev.end + 2.0 * LEAD),
                (Some(prev), Some(next)) if next.start - prev.end > PAUSE => (next.start - LEAD, next.start - 2.0 * LEAD, next.start),
                (Some(prev), Some(next)) => {
                    let wanted = (prev.end + next.start) / 2.0;
                    // Never into the middle of either word.
                    let from = (prev.end - LEAD).max(middle(prev)).min(wanted);
                    (wanted, from, (next.start + LEAD).min(middle(next)).max(wanted))
                }
            };
            last = quietest(sound, from, to, wanted).clamp(last, length.max(last));
            last
        })
        .collect()
}

/// The quietest moment between `from` and `to`; of similar ones that near `wanted`.
fn quietest(sound: &[f32], from: f64, to: f64, wanted: f64) -> f64 {
    const HALF: usize = RATE / 100;
    /// Decibels a second of distance is worth.
    const FAR: f64 = 40.0;
    let level = |t: f64| {
        let at = (t.max(0.0) * RATE as f64) as usize;
        let part = &sound[at.saturating_sub(HALF).min(sound.len())..(at + HALF).min(sound.len())];
        let power = part.iter().map(|s| f64::from(s * s)).sum::<f64>() / part.len().max(1) as f64;
        // What is this quiet is silence.
        (10.0 * (power + 1e-12).log10()).max(-60.0)
    };
    let steps = ((to - from) / 0.01).max(0.0) as usize;
    let score = |t: &f64| level(*t) + FAR * (t - wanted).abs();
    let tried = (0..=steps).map(|i| from + i as f64 * 0.01).chain([wanted]);
    tried.min_by(|a, b| score(a).total_cmp(&score(b))).unwrap_or(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Encoders;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word { text: text.into(), start, end }
    }

    /// Sound everywhere but in the given gaps.
    fn sound(length: f64, gaps: &[(f64, f64)]) -> Vec<f32> {
        (0..(length * RATE as f64) as usize)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                if gaps.iter().any(|(a, b)| (*a..*b).contains(&t)) { 0.0 } else { (t * 1400.0).sin() as f32 * 0.3 }
            })
            .collect()
    }

    #[test]
    fn cuts_fall_into_the_gaps_between_words() {
        // The real gaps are a little beside where the words are said to meet.
        let gaps = [(0.0, 0.5), (1.08, 1.12), (1.52, 1.56), (2.0, 4.0), (4.9, 6.0)];
        let words = [word(" a", 0.5, 1.0), word(" b", 1.0, 1.6), word(" c", 1.6, 2.0), word(" d", 4.0, 4.9)];
        let cuts = cut_points(&words, &sound(6.0, &gaps));
        assert_eq!(cuts.len(), 5);
        for (cut, (from, to)) in cuts.iter().zip(gaps) {
            assert!((from..=to).contains(cut), "{cuts:?}");
        }
        assert!((cuts[3] - 3.85).abs() < 0.02, "a pause stays with what was said before it: {cuts:?}");
        assert!((cuts[0] - 0.35).abs() < 0.02 && (cuts[4] - 5.05).abs() < 0.02, "{cuts:?}");
    }

    #[test]
    fn cuts_stay_in_order_and_inside_even_for_odd_times() {
        assert_eq!(cut_points(&[], &[]), [0.0]);
        let words = [word("a", 0.0, 0.0), word("b", 0.0, 0.0), word("c", 0.6, 0.2), word("d", 0.3, 0.9), word("e", 5.0, 9.0)];
        let cuts = cut_points(&words, &sound(1.0, &[]));
        assert!(cuts.windows(2).all(|w| w[0] <= w[1]) && cuts.iter().all(|c| (0.0..=1.0).contains(c)), "{cuts:?}");
        // Without a quiet moment the middle of the gap is used.
        let cuts = cut_points(&[word("a", 0.1, 0.4), word("b", 0.5, 0.9)], &vec![0.2; RATE]);
        assert!((cuts[1] - 0.45).abs() < 0.011, "{cuts:?}");
    }

    /// Hears a word wherever there is sound.
    fn fake(_: &Path, sound: &[f32], options: &Options, stop: &Cancel, progress: &mut dyn FnMut(f32)) -> Result<captions::Transcript, Error> {
        progress(1.0);
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let mut words: Vec<Word> = Vec::new();
        for (i, part) in sound.chunks(RATE / 50).enumerate() {
            let (start, end) = (i as f64 * 0.02, (i + 1) as f64 * 0.02);
            if part.iter().all(|s| s.abs() < 0.01) {
                continue;
            }
            match words.last_mut() {
                Some(w) if start - w.end < 0.05 => w.end = end,
                _ => words.push(word(&format!(" w{}", words.len()), start, end)),
            }
        }
        Ok(captions::Transcript { language: options.language.clone().unwrap_or("en".into()), words })
    }

    #[tokio::test]
    async fn listens_to_the_chosen_track_of_a_video() {
        if !std::process::Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) {
            return;
        }
        let tools = Tools { ffmpeg: "ffmpeg".into(), ffprobe: "ffprobe".into(), drops_packets: false, encoders: Encoders::default() };
        let dir = std::env::temp_dir().join(format!("cut-transcript-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.mkv").to_string_lossy().into_owned();
        // The second track speaks from 1 to 1.5 and from 3 to 3.5 seconds.
        let talk = "aevalsrc='0.5*sin(2*PI*300*t)*(between(t,1,1.5)+between(t,3,3.5))':d=5:s=48000";
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:d=5", "-f", "lavfi", "-i", talk, "-map", "0", "-map", "1", "-c:a", "flac", "-t", "5", &file])
            .status()
            .unwrap();
        assert!(made.success());
        let request = |stream| Request { input: file.clone(), stream, language: Some("de".into()), model: "small".into() };
        let run = |stream, token: CancellationToken| {
            let (tools, request) = (&tools, request(stream));
            async move { make(tools, &request, Path::new(""), &token, fake, |_| {}).await }
        };
        let t = run(1, CancellationToken::new()).await.unwrap();
        assert_eq!((t.language.as_str(), t.words.len()), ("de", 2));
        assert!((t.words[0].start - 1.0).abs() < 0.03 && (t.words[1].end - 3.5).abs() < 0.03, "{t:?}");
        assert!((t.words[1].cut - 2.85).abs() < 0.04 && (t.end - 3.65).abs() < 0.04, "{t:?}");
        assert_eq!(run(0, CancellationToken::new()).await.unwrap().words, []);
        let token = CancellationToken::new();
        token.cancel();
        assert_eq!(run(1, token).await.unwrap_err().code.as_deref(), Some("cancelled"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
