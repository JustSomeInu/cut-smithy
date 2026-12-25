//! What happens after an export: a sound, the folder opens, the computer goes to
//! sleep. Sleep comes after a countdown the user can stop, and only when everything
//! worked out and nothing new has begun.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::commands::AppState;

/// Play the sound now.
pub const SOUND_EVENT: &str = "finish://sound";
/// Seconds until the computer sleeps, or null when it no longer will.
pub const SLEEP_EVENT: &str = "finish://sleep";
/// The computer refused to sleep.
pub const FAILED_EVENT: &str = "finish://failed";
const COUNTDOWN: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct WhenFinished {
    pub sound: bool,
    pub open_folder: bool,
    pub sleep: bool,
}

/// How an export went.
#[derive(Debug, Clone, PartialEq)]
pub enum Ended {
    /// All was made as asked.
    Good(Option<PathBuf>),
    /// Files were made, but a part of the work failed.
    Partly(Option<PathBuf>),
    Failed,
    Cancelled,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub sound: bool,
    pub folder: Option<PathBuf>,
    pub sleep: bool,
}

pub fn plan(want: WhenFinished, ended: &Ended) -> Plan {
    let (Ended::Good(output) | Ended::Partly(output)) = ended else {
        return Plan { sound: want.sound && *ended == Ended::Failed, ..Plan::default() };
    };
    Plan {
        sound: want.sound,
        folder: output.as_deref().and_then(Path::parent).filter(|_| want.open_folder).map(Path::to_path_buf),
        sleep: want.sleep && matches!(ended, Ended::Good(_)),
    }
}

/// The countdown. Each start and stop raises the number, so that a countdown
/// that was replaced or stopped cannot come to its end.
pub struct Countdown {
    current: Mutex<u64>,
    second: Duration,
    sleep: fn() -> std::io::Result<()>,
}

/// Does nothing to the computer; the app itself puts in the real thing.
impl Default for Countdown {
    fn default() -> Self {
        Countdown::new(Duration::from_secs(1), || Ok(()))
    }
}

impl Countdown {
    pub fn new(second: Duration, sleep: fn() -> std::io::Result<()>) -> Self {
        Countdown { current: Mutex::new(0), second, sleep }
    }

    fn next(&self) -> u64 {
        let mut n = self.current.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        *n
    }

    fn is(&self, own: u64) -> bool {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) == own
    }
}

/// Stops the countdown: the user said so, or there is something new to do.
pub fn stop<R: Runtime>(app: &AppHandle<R>) {
    app.state::<AppState>().countdown.next();
    let _ = app.emit(SLEEP_EVENT, None::<u32>);
}

pub fn ended<R: Runtime>(app: &AppHandle<R>, want: WhenFinished, ended: &Ended, open: impl FnOnce(&Path)) {
    let plan = plan(want, ended);
    if plan.sound {
        let _ = app.emit(SOUND_EVENT, ());
    }
    if let Some(folder) = plan.folder {
        open(&folder);
    }
    if plan.sleep {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { count_down(app).await });
    }
}

async fn count_down<R: Runtime>(app: AppHandle<R>) {
    let state = app.state::<AppState>();
    let c = &state.countdown;
    let own = c.next();
    for left in (1..=COUNTDOWN).rev() {
        if !c.is(own) {
            return;
        }
        let _ = app.emit(SLEEP_EVENT, Some(left));
        tokio::time::sleep(c.second).await;
    }
    if !c.is(own) {
        return;
    }
    let _ = app.emit(SLEEP_EVENT, None::<u32>);
    if !state.is_running() {
        let sleep = c.sleep;
        if let Ok(Err(e)) = tauri::async_runtime::spawn_blocking(sleep).await {
            let _ = app.emit(FAILED_EVENT, e.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const ALL: WhenFinished = WhenFinished { sound: true, open_folder: true, sleep: true };

    fn good() -> Ended {
        Ended::Good(Some("/out/a.mp4".into()))
    }

    #[test]
    fn sleep_needs_an_export_that_went_well() {
        assert_eq!(plan(ALL, &good()), Plan { sound: true, folder: Some("/out".into()), sleep: true });
        assert_eq!(plan(ALL, &Ended::Partly(Some("/out/a.mp4".into()))), Plan { sound: true, folder: Some("/out".into()), sleep: false });
        assert_eq!(plan(ALL, &Ended::Failed), Plan { sound: true, folder: None, sleep: false });
        assert_eq!(plan(ALL, &Ended::Cancelled), Plan::default());
        assert_eq!(plan(WhenFinished::default(), &good()), Plan::default(), "off by default");
    }

    #[test]
    fn the_countdown_ends_in_sleep_only_if_nothing_stops_it() {
        static SLEPT: AtomicUsize = AtomicUsize::new(0);
        let count = || {
            SLEPT.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let state = AppState::new(Countdown::new(Duration::from_millis(10), count));
        let app = tauri::test::mock_builder().manage(state).build(tauri::test::mock_context(tauri::test::noop_assets())).unwrap();
        let h = app.handle();
        let rest = |ms| std::thread::sleep(Duration::from_millis(ms));
        let slept = || SLEPT.load(Ordering::SeqCst);
        ended(h, WhenFinished { sleep: false, ..ALL }, &good(), |_| {});
        rest(600);
        assert_eq!(slept(), 0, "not asked for");
        ended(h, ALL, &good(), |_| {});
        rest(60);
        stop(h);
        rest(600);
        assert_eq!(slept(), 0, "stopped");
        ended(h, ALL, &good(), |_| {});
        rest(60);
        ended(h, ALL, &good(), |_| {});
        rest(900);
        assert_eq!(slept(), 1, "once, even after two exports");
    }
}
