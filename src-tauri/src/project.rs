//! Remembered edits per video (sessions) and project files. The frontend owns
//! the shape of what is stored, like with the config; this module only deals
//! with files: identity of the media, atomic writes and finding moved sources.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::write_json;
use crate::error::{ApiError, ApiResult};
use crate::paths;

// ---------------------------------------------------------------- sessions

/// Older sessions are removed beyond this number.
const MAX_SESSIONS: usize = 300;

/// What identifies the version of a media file that was edited.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = fs::metadata(path).ok()?;
    let modified = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(Stamp { size: m.len(), modified })
}

#[derive(Serialize, Deserialize)]
struct StoredSession {
    path: String,
    stamp: Option<Stamp>,
    data: Value,
}

#[derive(Debug, Serialize)]
pub struct Session {
    pub data: Value,
    /// The file is not the one that was edited: replaced or modified since.
    pub changed: bool,
}

/// Session file of a video: named after a hash of its path, which the
/// file itself repeats in case two paths share one.
fn session_file(dir: &Path, media: &str) -> PathBuf {
    dir.join(format!("{:016x}.json", paths::hash(media)))
}

fn session_files(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|e| e.path()).filter(|p| paths::extension(p) == "json").collect()
}

pub fn load_session(dir: &Path, media: &str) -> Option<Session> {
    let text = fs::read_to_string(session_file(dir, media)).ok()?;
    let s: StoredSession = serde_json::from_str(&text).ok()?;
    (s.path == media).then(|| Session { changed: s.stamp != stamp(Path::new(media)), data: s.data })
}

/// Store the edits of a video, or forget them with `None`.
pub fn save_session(dir: &Path, media: &str, data: Option<Value>) -> ApiResult<()> {
    let file = session_file(dir, media);
    let Some(data) = data else {
        return match fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    };
    let new = !file.exists();
    let stored = StoredSession { path: media.into(), stamp: stamp(Path::new(media)), data };
    write_json(&file, &json!(stored)).map_err(|e| ApiError::new(format!("could not remember the segments: {e}")))?;
    if new {
        prune(dir, MAX_SESSIONS);
    }
    Ok(())
}

fn prune(dir: &Path, keep: usize) {
    let mut files: Vec<_> = session_files(dir).into_iter().filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(p);
    }
}

/// Forget all videos. Returns how many there were.
pub fn clear_sessions(dir: &Path) -> usize {
    session_files(dir).into_iter().filter(|p| fs::remove_file(p).is_ok()).count()
}

// ---------------------------------------------------------------- projects

pub const PROJECT_EXT: &str = "cutforge";
const FORMAT: &str = "cut-forge project";
const VERSION: u64 = 1;

#[derive(Debug, Serialize)]
pub struct LoadedProject {
    pub data: Value,
    pub sources: Vec<Source>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Source {
    /// Where the file was when the project was saved.
    pub stored: String,
    /// Where it is now, if it was found.
    pub found: Option<String>,
}

/// `target` seen from the folder `base`, with `/` separators. `None` if they
/// have no common root, or either path is not absolute.
fn relative(base: &Path, target: &Path) -> Option<String> {
    if !base.is_absolute() || !target.is_absolute() {
        return None;
    }
    let (b, t): (Vec<Component>, Vec<Component>) = (base.components().collect(), target.components().collect());
    let same = b.iter().zip(&t).take_while(|(x, y)| x == y).count();
    if same == 0 {
        return None;
    }
    let up = std::iter::repeat_n("..".to_string(), b.len() - same);
    let down = t[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned());
    Some(up.chain(down).collect::<Vec<_>>().join("/"))
}

/// Follow a stored relative path from `base`, resolving `..` by name.
fn join_relative(base: &Path, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            out.pop();
        } else {
            out.push(part);
        }
    }
    out
}

/// Last part of a path written on any platform.
fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Write a project. `data` lists its media in `sources` as `{path, …}`; where
/// they are relative to the project is added. Returns the path written, which
/// gets the project extension if it has none.
pub fn save_project(path: &str, data: Value) -> ApiResult<String> {
    let mut file = PathBuf::from(path);
    if paths::extension(&file) != PROJECT_EXT {
        file = PathBuf::from(format!("{path}.{PROJECT_EXT}"));
        // The file dialog asked about the name without the extension.
        if file.exists() {
            return Err(ApiError::new(format!("{} already exists; choose that file to replace it", name_of(&file.to_string_lossy()))));
        }
    }
    let Value::Object(mut data) = data else { return Err(ApiError::new("a project must be a JSON object")) };
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    for source in data.get_mut("sources").and_then(Value::as_array_mut).into_iter().flatten() {
        let rel = source["path"].as_str().and_then(|p| relative(&dir, Path::new(p)));
        if let (Some(o), Some(rel)) = (source.as_object_mut(), rel) {
            o.insert("relative".into(), rel.into());
        }
    }
    data.insert("format".into(), FORMAT.into());
    data.insert("version".into(), VERSION.into());
    write_json(&file, &Value::Object(data)).map_err(|e| ApiError::new(format!("could not save the project: {e}")))?;
    Ok(string(&file))
}

fn string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Look for a source at its old place, at the same place relative to the
/// project, and next to the project.
fn find_source(dir: &Path, source: &Value) -> Source {
    let stored = source["path"].as_str().unwrap_or_default().to_string();
    let candidates = [Some(PathBuf::from(&stored)), source["relative"].as_str().map(|r| join_relative(dir, r)), Some(dir.join(name_of(&stored)))];
    let found = candidates.into_iter().flatten().find(|p| !stored.is_empty() && p.is_file());
    Source { found: found.map(|p| string(&p)), stored }
}

pub fn load_project(path: &str) -> ApiResult<LoadedProject> {
    let bad = || ApiError::new("this is not a Cut Smithy project, or it is damaged");
    let text = fs::read_to_string(path).map_err(|e| ApiError::new(format!("could not open the project: {e}")))?;
    let mut data: Value = serde_json::from_str(&text).map_err(|_| bad())?;
    if data["format"] != FORMAT {
        return Err(bad());
    }
    if data["version"].as_u64().is_none_or(|v| v > VERSION) {
        return Err(ApiError::new("this project was saved by a newer version of Cut Smithy"));
    }
    // On another computer the output folder may not exist; leave the choice alone then.
    if data["output_dir"].as_str().is_some_and(|d| !Path::new(d).is_dir()) {
        if let Some(o) = data.as_object_mut() {
            o.remove("output_dir");
        }
    }
    let dir = Path::new(path).parent().map(Path::to_path_buf).unwrap_or_default();
    let sources = data["sources"].as_array().map(|a| a.iter().map(|s| find_source(&dir, s)).collect()).unwrap_or_default();
    Ok(LoadedProject { data, sources })
}

/// Which of the missing files (given by old path) are in the folder of `near`.
pub fn find_near(near: &str, missing: &[String]) -> Vec<Option<String>> {
    let dir = Path::new(near).parent().map(Path::to_path_buf).unwrap_or_default();
    missing.iter().map(|m| Some(dir.join(name_of(m))).filter(|p| p.is_file()).map(|p| string(&p))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let d = paths::new_temp_dir();
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        fn file(&self, name: &str, text: &str) -> String {
            let p = self.0.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, text).unwrap();
            string(&p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sessions_come_back_and_notice_changed_files() {
        let d = Dir::new();
        let store = d.0.join("sessions");
        let media = d.file("a.mp4", "one");
        assert!(load_session(&store, &media).is_none());
        save_session(&store, &media, None).unwrap();
        save_session(&store, &media, Some(json!({"n": 1}))).unwrap();
        save_session(&store, &media, Some(json!({"n": 2}))).unwrap();
        let s = load_session(&store, &media).unwrap();
        assert_eq!((s.data["n"].as_u64(), s.changed), (Some(2), false));
        assert!(load_session(&store, "/other.mp4").is_none());

        d.file("a.mp4", "another file");
        assert!(load_session(&store, &media).unwrap().changed);
        save_session(&store, &media, None).unwrap();
        assert!(load_session(&store, &media).is_none());
    }

    #[test]
    fn sessions_are_limited_and_can_be_cleared() {
        let d = Dir::new();
        for i in 0..5 {
            save_session(&d.0, &format!("/v/{i}.mp4"), Some(json!({}))).unwrap();
        }
        d.file("notes.txt", "stays");
        prune(&d.0, 3);
        assert_eq!(session_files(&d.0).len(), 3);
        assert_eq!(clear_sessions(&d.0), 3);
        assert!(d.0.join("notes.txt").exists());
    }

    #[test]
    fn damaged_sessions_are_ignored() {
        let d = Dir::new();
        fs::write(session_file(&d.0, "/a.mp4"), "{oops").unwrap();
        assert!(load_session(&d.0, "/a.mp4").is_none());
    }

    #[test]
    fn projects_find_moved_sources() {
        let d = Dir::new();
        let a = d.file("work/media/a.mp4", "a");
        let b = d.file("elsewhere/b.mp4", "b");
        let gone = d.file("elsewhere/gone.mp4", "c");
        let data = json!({"sources": [{"path": a}, {"path": b}, {"path": gone}], "tab": "merge", "output_dir": "/nonexistent/out"});
        let saved = save_project(&string(&d.0.join("work/film")), data.clone()).unwrap();
        assert!(saved.ends_with("film.cutforge"));
        assert!(save_project(&string(&d.0.join("work/film")), data.clone()).is_err(), "never replaces a file the user was not asked about");
        assert_eq!(save_project(&saved, data).unwrap(), saved);

        let p = load_project(&saved).unwrap();
        assert_eq!((&p.data["tab"], p.data.get("output_dir")), (&json!("merge"), None));
        assert_eq!(p.sources.iter().map(|s| s.found.clone()).collect::<Vec<_>>(), vec![Some(a.clone()), Some(b), Some(gone.clone())]);

        // The project folder moves with its media; one source lands next to it.
        fs::rename(d.0.join("work"), d.0.join("moved")).unwrap();
        fs::rename(d.0.join("elsewhere/b.mp4"), d.0.join("moved/b.mp4")).unwrap();
        fs::remove_file(&gone).unwrap();
        let p = load_project(&string(&d.0.join("moved/film.cutforge"))).unwrap();
        let at = |s: &str| Some(string(&d.0.join(s)));
        assert_eq!(p.sources[0], Source { stored: a, found: at("moved/media/a.mp4") });
        assert_eq!(p.sources[1].found, at("moved/b.mp4"));
        assert_eq!(p.sources[2].found, None);
    }

    #[test]
    fn rejects_other_files() {
        let d = Dir::new();
        assert!(load_project(&d.file("a.cutforge", "text")).is_err());
        assert!(load_project(&d.file("b.cutforge", "{}")).is_err());
        let e = load_project(&d.file("c.cutforge", r#"{"format":"cut-forge project","version":2}"#)).unwrap_err();
        assert!(e.message.contains("newer"));
        assert!(load_project("/nonexistent/x.cutforge").is_err());
    }

    #[test]
    fn relative_paths() {
        assert_eq!(relative(Path::new("/a/b"), Path::new("/a/c/d.mp4")).as_deref(), Some("../c/d.mp4"));
        assert_eq!(relative(Path::new("/a"), Path::new("/a/d.mp4")).as_deref(), Some("d.mp4"));
        assert_eq!(relative(Path::new("a"), Path::new("/a/d.mp4")), None);
        assert_eq!(join_relative(Path::new("/x/b"), "../c/d.mp4"), Path::new("/x/c/d.mp4"));
        assert_eq!(name_of(r"C:\v\a.mp4"), "a.mp4");
    }

    #[test]
    fn finds_other_files_next_to_a_located_one() {
        let d = Dir::new();
        let a = d.file("a.mp4", "");
        let b = d.file("b.mp4", "");
        assert_eq!(find_near(&a, &[r"D:\old\b.mp4".into(), "/old/c.mp4".into()]), vec![Some(b), None]);
    }
}
