//! Files the user opens with this app: from the file manager, the command line or
//! another app. They wait here until the window asks for them, so none is lost
//! while it is still starting.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::commands::AppState;
use crate::project::PROJECT_EXT as PROJECT;
use crate::{finish, suite, window};

/// Files are waiting; the window fetches them with `take_opened`.
pub const OPENED_EVENT: &str = "app://opened";

/// What can be cut or merged. The same list as in `frontend/src/lib/actions.ts`.
pub const MEDIA: [&str; 24] = [
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "ts", "mts", "m2ts", "mpg", "mpeg", "flv", "wmv", "3gp", "ogv", "mxf", "mp3", "m4a", "aac", "flac",
    "wav", "ogg", "opus", "mka",
];

pub type Opened = Mutex<Vec<String>>;

/// The files in a command line that begins with the program itself.
fn from_args(args: impl IntoIterator<Item = impl AsRef<OsStr>>, cwd: &Path) -> Vec<PathBuf> {
    let mut known = MEDIA.to_vec();
    known.push(PROJECT);
    suite::files_from_args(args.into_iter().skip(1), cwd, &known)
}

/// Takes in the command line this copy was started with.
pub fn first_copy<R: Runtime>(app: &AppHandle<R>) {
    add(app, from_args(std::env::args_os(), &std::env::current_dir().unwrap_or_default()));
}

pub fn add<R: Runtime>(app: &AppHandle<R>, files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    let state = app.state::<AppState>();
    if let Ok(mut opened) = state.opened.lock() {
        opened.extend(files.into_iter().map(|p| p.to_string_lossy().into_owned()));
    }
    finish::stop(app); // the user is at the computer
    let _ = app.emit(OPENED_EVENT, ());
}

pub fn take(opened: &Opened) -> Vec<String> {
    opened.lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default()
}

/// Another copy was started: it hands over its files and this window comes up.
pub fn second_copy<R: Runtime>(app: &AppHandle<R>, args: &[String], cwd: &str) {
    add(app, from_args(args, Path::new(cwd)));
    window::to_front(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_wait_until_they_are_asked_for_and_are_handed_over_once() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["a b.MP4", "c.cutforge", "notes.txt"] {
            std::fs::write(tmp.path().join(n), "x").unwrap();
        }
        let app = tauri::test::mock_builder().manage(AppState::default()).build(tauri::test::mock_context(tauri::test::noop_assets())).unwrap();
        let args: Vec<String> = ["/bin/c.cutforge", "a b.MP4", "notes.txt", "gone.mkv", "--flag"].map(String::from).to_vec();
        second_copy(app.handle(), &args, tmp.path().to_str().unwrap());
        add(app.handle(), vec![tmp.path().join("c.cutforge")]);
        let state = app.state::<AppState>();
        let full = |n: &str| tmp.path().join(n).to_string_lossy().into_owned();
        assert_eq!(take(&state.opened), [full("a b.MP4"), full("c.cutforge")]);
        assert!(take(&state.opened).is_empty());
    }

    /// The file types offered in the file manager are those the app takes.
    #[test]
    fn registered_file_types_match_what_is_accepted() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut exts: Vec<&str> = vec![];
        for a in conf["bundle"]["fileAssociations"].as_array().unwrap() {
            let own: Vec<&str> = a["ext"].as_array().unwrap().iter().map(|e| e.as_str().unwrap()).collect();
            if own != [PROJECT] {
                assert_eq!(a["rank"], "Alternate", "never the default app for media");
                exts.extend(own);
            }
        }
        exts.sort_unstable();
        let mut known = MEDIA.to_vec();
        known.sort_unstable();
        assert_eq!(exts, known);
        let script = include_str!("../../frontend/src/lib/actions.ts");
        let list = script.split("VIDEO_EXTENSIONS = [").nth(1).unwrap().split(']').next().unwrap();
        let there: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
        assert_eq!(there, MEDIA);
    }
}
