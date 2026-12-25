//! Every text of the app has a German entry in `frontend/src/lib/de.ts`, with
//! the same placeholders, and no entry is left over.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use regex::Regex;

const TEXT: &str = r#""((?:[^"\\]|\\(?s:.))*)""#;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn unescape(raw: &str) -> String {
    let continued = Regex::new(r"\\\n\s*").unwrap().replace_all(raw, "").into_owned();
    continued.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\")
}

fn find(pattern: &str, text: &str) -> Vec<String> {
    let found = Regex::new(pattern).unwrap();
    found.captures_iter(text).flat_map(|c| c.iter().skip(1).flatten().map(|m| unescape(m.as_str())).collect::<Vec<_>>()).collect()
}

/// All files below a folder.
fn read(dir: &Path, skip: impl Fn(&str) -> bool + Copy) -> String {
    let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    paths.sort();
    let mut all = String::new();
    for path in paths {
        if path.is_dir() {
            all += &read(&path, skip);
        } else if !skip(&path.file_name().unwrap().to_string_lossy()) {
            all += &std::fs::read_to_string(&path).unwrap();
        }
    }
    all
}

fn dictionary() -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(root().join("../frontend/src/lib/de.ts")).unwrap();
    let entry = Regex::new(r#"(?m)^  "((?:[^"\\]|\\.)*)": "((?:[^"\\]|\\.)*)",$"#).unwrap();
    let found: Vec<_> = entry.captures_iter(&text).map(|c| (unescape(&c[1]), unescape(&c[2]))).collect();
    let entries = text.lines().filter(|l| l.starts_with("  \"")).count();
    let map: BTreeMap<_, _> = found.iter().cloned().collect();
    assert_eq!((found.len(), map.len()), (entries, entries), "an entry is written differently or twice");
    map
}

fn frontend() -> String {
    read(&root().join("../frontend/src"), |f| f == "de.ts" || f == "i18n.ts" || f.ends_with(".css"))
}

/// Texts passed to the functions of i18n.ts. "tr" is "t" where that name is taken.
fn frontend_texts() -> BTreeSet<String> {
    let code = frontend();
    let mut found = BTreeSet::new();
    found.extend(find(&format!(r"\b(?:t|tr|N)\(\s*{TEXT}"), &code));
    found.extend(find(&format!(r#"\btn\([^"]*?{TEXT}, {TEXT}"#), &code));
    found.extend(find(&format!(r"\b(?:t|tr)\([^?,\n]*? \? {TEXT} : {TEXT}"), &code));
    found
}

/// A text with its placeholders blanked out: names differ between Rust and
/// TypeScript.
fn shape(text: &str) -> String {
    Regex::new(r"\{[^{}]*\}").unwrap().replace_all(text, "{}").into_owned()
}

fn backend() -> String {
    let tests = Regex::new(r"(?s)\n#\[cfg\(test\)\]\n(?:pub )?mod \w*tests \{.*?\n\}\n").unwrap();
    let code = read(&root().join("src"), |f| f.contains("tests") || !f.ends_with(".rs"));
    let code = tests.replace_all(&code, "\n").into_owned();
    Regex::new(r"(?m)^\s*//.*$").unwrap().replace_all(&code, "").into_owned()
}

/// What the backend tells the user.
fn messages(code: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let inner = format!(r"\s*(?:format!\()?\s*{TEXT}");
    for start in [
        r"ApiError::(?:new|with_code)\(",
        r"\b(?:no|failed|note|bad|Because|unusable)\(",
        r"io::Error::(?:new\([\w:]+,|other\()",
        r"Err\(",
        r"\bok_or\(",
        r"const ODD_VIDEO: &str =",
        r"let label =",
        r"let taken = \|\|",
        r"fn bad\([^{]*\{",
        r"(?:part|cut|concat)_step\([^;]*?",
    ] {
        found.extend(find(&format!("{start}{inner}"), code));
    }
    found.extend(find(&format!(r"\bno\(if [^{{]*\{{ {TEXT}(?:\.into\(\))? \}} else \{{ (?:format!\()?{TEXT}"), code));
    // Single words are names and codes; the user sees a cancelled job, not this.
    found.retain(|s| Regex::new(r"[a-z]{2,} \S|\S [a-z]{2,}").unwrap().is_match(&shape(s)) && !s.ends_with("cancelled"));
    for internal in ["state poisoned", "parameter set number"] {
        found.remove(internal);
    }
    found
}

#[test]
fn every_text_has_a_german_entry() {
    let de = dictionary();
    let shapes: BTreeSet<String> = de.keys().map(|k| shape(k)).collect();
    let mut missing: Vec<String> = frontend_texts().into_iter().filter(|k| !de.contains_key(k)).collect();
    missing.extend(messages(&backend()).into_iter().filter(|m| !shapes.contains(&shape(m))));
    assert!(missing.is_empty(), "without a German entry:\n{}", missing.join("\n"));
}

/// Words between tags, in attributes and after a question mark that are not passed to t().
#[test]
fn no_text_is_left_untranslated() {
    let code = frontend();
    let mut found = find(r"(?m)^\s+([A-Z][a-z]+(?: [\w-]+)*[.…]?)$", &code);
    found.extend(find(r">([A-Z][a-z][^<>{}=;]*)</", &code));
    found.extend(find(r#"\b(?:title|label|aria-label|placeholder|hint|note|okText)="([^"]*[a-z][^"]*)""#, &code));
    found.extend(find(r#"notify\("([^"]*)""#, &code));
    found.extend(find(r"notify\(`([A-Z][^`]*)`", &code));
    assert!(found.is_empty(), "not passed to t():\n{}", found.join("\n"));
}

#[test]
fn placeholders_are_the_same_in_german() {
    let names = |s: &str| find(r"\{(\w+)\}", s).into_iter().collect::<BTreeSet<_>>();
    for (key, text) in dictionary() {
        assert_eq!(names(&key), names(&text), "{key}");
        assert!(!text.is_empty() && text.trim() == text, "{key}");
    }
}

#[test]
fn no_entry_is_left_over() {
    let used = frontend_texts();
    let literals: BTreeSet<String> = find(TEXT, &backend()).iter().map(|s| shape(s)).chain(messages(&backend()).iter().map(|s| shape(s))).collect();
    let unused: Vec<String> = dictionary().into_keys().filter(|k| !used.contains(k) && !literals.contains(&shape(k))).collect();
    assert!(unused.is_empty(), "not used any more:\n{}", unused.join("\n"));
}
