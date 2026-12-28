# Cut Smithy

## Project Overview
**Cut Smithy** is a desktop application for lossless video cutting, trimming, and merging using `ffmpeg` stream-copy (`-c copy`) without re-encoding (a streamlined, modern alternative to LosslessCut). It serves as a companion tool to **Record Smithy** and **Shrink Smithy**, sharing the exact same design language, architecture, and user experience.

---

## Core Tech Stack & Architecture
- **Framework:** Tauri v2 (Rust backend + Web frontend) *or* Electron (align strictly with Record Smithy / Shrink Smithy stack—prefer Tauri v2 for lightweight native performance and bundling).
- **Frontend:** React + TypeScript + Vite + Tailwind CSS.
- **Media Engine:** `ffmpeg` & `ffprobe` (bundled as sidecar binaries or resolved via system PATH, executing stream-copy operations without transcoding).
- **State Management:** Zustand or React Context (keep lightweight and responsive for timeline scrubbing).

---

## UI/UX & Design System
The visual design must strictly match the **forge-suite** (Record Smithy and Shrink Smithy):
- **Theme:** Modern Dark-Mode first (deep slate/zinc backgrounds, subtle borders, high-contrast typography, clean card layouts).
- **Dynamic Accent Color:**
  - Implement a user-selectable accent color system (e.g., via CSS custom properties `--accent-primary`, `--accent-hover`, `--accent-muted` mapped in Tailwind).
  - Persist the selected accent color in local storage / app config.
  - Provide a quick-select color picker in the header or settings modal with curated presets (e.g., Amber/Orange, Emerald, Cyan, Violet, Rose) plus optional custom hex support.
- **Layout:**
  - Minimalist, distraction-free workspace.
  - Central HTML5/Canvas video preview player with frame-accurate seeking (keyframe snapping indicators).
  - Interactive timeline below the player for setting In/Out points, splitting segments, reordering clips, and toggling segment inclusion.
  - Bottom/Side action bar for quick export/merge triggers and batch queue status.

---

## Key Features & Functional Requirements
1. **Lossless Cutting & Trimming:**
   - Use `ffmpeg -ss <start> -to <end> -i <input> -c copy -avoid_negative_ts make_zero <output>`.
   - Detect and highlight keyframes (I-frames) using `ffprobe` so users know where clean cuts occur without visual artifacts.
   - AVI does not store when each frame is shown. Older codecs with B-frames get their times back when copied into another container; H.264 and HEVC with B-frames can only be copied into AVI, and other containers are refused with an explanation (`VideoOrder` in `src-tauri/src/plan.rs`).
   - Exact cuts (`src-tauri/src/exact/`) are the default; `cut_method: "keyframes"` in Advanced copies only. `index.rs` reads the time of every frame, `cuts.rs` decides what is encoded and copied, `nal.rs` gives the encoder's parameter sets numbers of their own, `mkv.rs` and `fmp4.rs` carry the frames from and to ffmpeg, `mod.rs` checks what is possible, exports and compares the result with the source.
   - Every `Step` with an exact cut also has the arguments of the copy at a keyframe, which runs when the exact cut is refused or does not match. Never loosen `check` or `check_joined`: a file that may be broken is worse than a cut at a keyframe. Anything new (codec, container) needs a case in `exact/tests.rs`, run with `cargo test --lib exact -- --ignored`.
2. **Lossless Merging / Concatenation:**
   - Support adding multiple clips (or exported segments from the same source) to a merge list.
   - Validate codec/resolution/framerate compatibility before merging.
   - Use `ffmpeg -f concat -safe 0 -i filelist.txt -c copy <output>`.
   - Trimmed clips, or files whose streams differ in order or time base, are first copied into parts with one layout (`src-tauri/src/merge.rs`).
   - Joins are aligned to the video (`media::measure_joins`); overlapping audio packets are dropped with `-bsf:a noise=drop=…` (ffmpeg 5.0 or newer, otherwise a plain join).
   - Re-encoding (H.264/AAC) only happens when the user picks **Convert** in the Merge tab.
   - `rotate.rs` turns the picture by changing the display matrix of the finished MP4/MOV in place, after every check of the export, so cuts and joins know nothing about it. Converted clips are turned by a filter instead. Clips can only be copied together if they end up turned the same way.
3. **Stream Inspection & Track Selection:**
   - Display video, audio, and subtitle streams via `ffprobe`.
   - Allow toggling specific audio/subtitle tracks to keep or strip during stream-copy.
4. **Sessions & Projects** (`src-tauri/src/project.rs`, `frontend/src/lib/{project,session,projectActions}.ts`):
   - Edits per video are stored in `sessions/` in the config folder; project files (`.cutforge`) are versioned JSON. The frontend owns the contents and checks every field when reading them back.
   - A project keeps absolute and relative source paths. Raise `VERSION` only for changes that older versions cannot read.
5. **Waveform** (`src-tauri/src/waveform.rs`, `frontend/src/lib/waveform.ts`, `frontend/src/components/WaveformLane.tsx`):
   - ffmpeg decodes one audio track; each frame is placed by its own time stamp (`-copyts` minus the file's start time), so late or interrupted audio stays aligned. Never count samples instead.
   - One byte per slot, at most a million per file. Results are cached in the OS cache folder (64 MB in total) and only match an unchanged file.
   - It starts after the keyframe scan, waits while a job runs, and is cancelled when another file or track is opened.
6. **Captions** (`src-tauri/src/captions.rs`):
   - Speech to text on this computer with whisper.cpp (`whisper-rs`); only the speech model is downloaded, from one fixed revision, checked by size and SHA-256, into `<cache dir>/forge-suite/whisper`, which Shrink Smithy shares. That app uses the same file unchanged: keep it free of anything about this app.
   - `src-tauri/.cargo/config.toml` belongs to it: no `-march=native`, and a static C++ runtime on Windows. Building needs cmake and libclang.
   - `subtitles.rs` is this app's side: it listens to the finished file, so times fit every cut and join, and puts the text next to it or into it. Nothing in it may cost the export: a track is added to a copy that replaces the file only if all packets are the same.
   - Multilingual models only; the language is decided once per file. Real recognition is an ignored test (`recognises_speech`).
   - Cutting by text: `transcript.rs` gets single words from `captions::transcribe_words` and looks for the quietest moment near each gap between two words (`cut`). `frontend/src/lib/transcript.ts` turns removed and restored words into ordinary segments and nothing else, so undo, export and projects need not know about it; its tests run with `npm test`. The text is stored as `transcript` in the cut state of sessions and projects.
   - Caption editor (tab "captions"): `caption_editor.rs` reads and saves captions, `frontend/src/lib/cues.ts` has the edits as pure functions (`npm test`), `captionStore.ts` its own state and undo, `captionActions.ts` the rest. It works on a finished file and never changes it; only the .srt file being edited is written over. Unsaved captions are kept in `sessions/captions/`. Projects know nothing about it.
   - Captions are drawn with libass and `assets/fonts/captions.ttf`: Inter at weight 600, cut down to Latin, Greek and Cyrillic, under a name of its own. The preview in `CaptionPlayer.tsx` uses the same font; sizes and margins there and in `to_ass` must stay the same.
7. **Around the window** (shared with the other forge apps):
   - `window.rs` brings back size and position, `open.rs` keeps files from the command line, the file manager or a second start until the frontend takes them (`take_opened`); they go in like dropped files. `MEDIA` there, `VIDEO_EXTENSIONS` in `actions.ts` and `fileAssociations` in `tauri.conf.json` must stay the same list (a test checks it).
   - `suite.rs` is the same file in every app: do not edit it here. `send_to` passes on only files this app exported: videos to Shrink Smithy, sound to Audio Smithy.
   - `finish.rs` decides what happens after an export. `Countdown::default()` never touches the computer; only `run()` puts in `suite::sleep_now`. Never call that in a test.
   - `report.rs` builds the text of "Copy error report"; everything in it goes through `clean`.
8. **Workflow Integration:**
   - Drag-and-drop file loading.
   - Keyboard shortcuts for fast editing (`Space` play/pause, `I` set in-point, `O` set out-point, `S` split, `Left/Right` frame/keyframe step).

---

## Build & Release Targets
Configure the build pipeline (GitHub Actions / local build scripts) to produce native installers/binaries for:
- **macOS (Apple Silicon):** `aarch64-apple-darwin` (`.dmg` / `.app`)
- **Windows (x64):** `x86_64-pc-windows-msvc` (`-setup.exe`, NSIS, per user)
- **Linux (x64):** `x86_64-unknown-linux-gnu` (`.AppImage`)

Releases (`.github/workflows/release.yml`): pushing a tag `v<version>` that equals the version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` builds exactly one file per system into a draft: `Cut-Smithy_<version>_aarch64.dmg`, `Cut-Smithy_<version>_x64-setup.exe` (NSIS, per user) and `Cut-Smithy_<version>_amd64.AppImage`. The publish job adds `SHA256SUMS.txt` and publishes only when every build succeeded. Smithy Hub finds the files by the ends of these names, so do not change them or add other kinds of installers. A manual run only builds and tests; it keeps nothing.

*Note on `ffmpeg` bundling:* Ensure platform-specific static builds of `ffmpeg` and `ffprobe` are properly placed in `src-tauri/binaries/` with the required target-triple suffixes (`-aarch64-apple-darwin`, `-x86_64-pc-windows-msvc.exe`, `-x86_64-unknown-linux-gnu`) if bundled as sidecars.

---

## Coding Conventions & Best Practices
- **File windows and questions:** `tauri-plugin-dialog` is built with `xdg-portal`, so Linux shows the desktop's own file window (KDE, GNOME…); give each one a `title`. Never ask questions with the plugin's `ask`/`message`: on Linux they need `zenity` and answer Cancel without it.
- **TypeScript:** Strict mode enabled. No `any` types; define clear interfaces for `MediaInfo`, `Segment`, `StreamTrack`, and `ExportOptions`.
- **Rust / Backend:** Keep `ffmpeg` child processes asynchronous, stream `stderr` progress back to the frontend via Tauri events, and ensure clean process termination on cancel or app exit.
- **Playback:** the player reads `asset:` addresses, except on Linux: GStreamer cannot, so `src-tauri/src/stream.rs` serves the one open file on 127.0.0.1 under a random address.
- **Error Handling:** Surface readable `ffmpeg` error logs in a collapsible UI drawer if a stream-copy fails (e.g., incompatible containers or codecs).
- **Languages:** English texts are the keys, passed to `t("…")`, `tn(n, "…", "…")` or marked with `N("…")` (`lib/i18n.ts`); `lib/de.ts` has the German ones. The backend speaks English only, and `tb()` translates its messages by their entry, with `{names}` as wildcards. `language_tests.rs` fails when an entry is missing or left over, or placeholders differ. German is short and neutral (no du/Sie). Logs, error reports, stored settings and values for tools stay English.
- **Design:** colors, radii (4px controls, 6px panels), states and the smallest text size (11px) are set in `styles.css`. Text needs a contrast of 4.5:1, disabled text 3:1. Check changes in both languages at the smallest window size.
- **UI Consistency:** Reuse component patterns, spacing (`p-4`, `gap-3`, `rounded-lg`), icon sets (`lucide-react`), and button states from Record Smithy.
- `update.rs` is the same file in all seven apps: it asks GitHub once per start for the newest release (setting `update_notice`) and only shows a button that opens the download page. Errors stay silent; nothing is downloaded.
- The accent color is the one of the icon (`assets/icon.svg`). Every app has its own color; the icon style is shared.
- The app was called `cut-forge` before 1.0. That name stays inside: package and program name, identifier, settings folder, stored keys and the id in `forge-suite`. Changing any of them loses people's settings or breaks "Send to" and Smithy Hub.
- `NEWS.md` says what is new in the next version, in English under "New" and in German under "Neu", one short line each, for people who are not technical. It becomes the start of the release notes, and Smithy Hub shows it before an update, up to the "end of news" line. Empty both lists after a release.
