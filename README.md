# Cut Smithy

**Cut and join videos without losing quality.** For macOS, Windows and Linux, in English and German.

![Cut Smithy](assets/screenshot.webp)

## What it does

- **Simple mode:** drop a file, set In/Out (`I`/`O`), and export. Drop several files to merge them.
- **Advanced mode:** a multi-segment timeline with keyframe markers, export as separate files or merged into one, per-stream selection for audio and subtitles, and a live preview of the `ffmpeg` command.
- **Auto split:** in Advanced mode, find scene changes, black sections or silence and turn them into segments, or divide the file into equal parts. Black and silent sections are left out of the result.
- **Waveform:** the sound of the video is drawn under the segments, so cut points can be found by ear and eye. It fills in while a long file is read, follows the first audio track you keep (or the one you pick above the timeline), and can be hidden with the button there or in Settings.
- **Segment names:** name a segment in Advanced mode and the name is added to its file name (`clip-cut-01-Intro.mp4`) when exporting separate files.
- **Captions:** turn on **Create captions** and the speech in the exported file becomes subtitles, in German, English or another language. This happens on this computer; no sound leaves it. The speech model (190 MB) is downloaded once, after you agree. Captions are saved as an `.srt` file next to the video, and never over an existing one. Advanced mode also offers a subtitle track in the video (MP4, MOV, MKV, WebM), larger models and a translation to English. Speech recognition takes a while and makes mistakes, so check the text before you publish it.
- **Cut by text:** in Advanced mode, the speech of a video becomes text beside the player. Click a word to go there, drag over words and press **Remove** (or `Del`) to cut them out; removed words are struck through and can be restored. The search finds words. This uses the same speech model as the captions, on this computer, and the text is saved with the video's segments and in projects. Speech recognition makes mistakes and often leaves out filler sounds such as "um", so listen to the cuts.
- **Rotate:** turn the picture left or right with the buttons under it. Only the note that tells players how to show the video changes, so nothing is encoded. This works for MP4 and MOV; for other files, choose MP4 as the format. Clips that are turned differently can still be joined with **Convert**.
- **Save frame:** save the frame at the playhead as a full-resolution PNG in the output folder (`C`).
- **Restore:** the segments, names and stream choices of a video come back when you open it again. If the file has changed since, the app asks first. Turn this off or clear it in Settings.
- **Projects:** save the open video, its segments, the merge list and the export settings to a `.cutforge` file with `Ctrl/⌘+S`, and open it with `Ctrl/⌘+Shift+O` or by dropping it on the window. Media files are not copied into the project; if some have moved, the app looks near the project and otherwise asks where they are.
- **Undo and redo:** segment and merge list edits can be undone with `Ctrl/⌘+Z` and redone with `Ctrl/⌘+Shift+Z`.
- **Exact cuts:** a video can only be copied from certain frames, the keyframes. Cut Smithy encodes the frames between your In point and the next keyframe again (and a few at the Out point where needed), with settings that match the source, and copies the rest. The In frame is kept, the Out frame is the first one left out. Every result is compared with the original; if it does not match, or cannot be made, the cut starts at the keyframe before and the app says why. This works for H.264 and HEVC in MP4, MOV, MKV and MPEG-TS, but not for interlaced or HDR video or files with hardly any keyframes. Advanced mode can also cut at **Keyframes only**, which encodes nothing; In points can then snap to keyframes.
- **Merge:** join whole files, or segments of different videos sent over with **Add to Merge**, in any order. The app checks up front that codecs, resolution, frame rate and audio formats match. If they do, the join is lossless, without gaps in the picture and with the sound in sync. If they do not, choose **Convert** to re-encode every clip to H.264 and AAC with one size and frame rate.
- **Language:** English or German. The app follows the system; the menu at the top right changes it.
- **Accent color:** pick a preset or any hex value in Settings.
- **Open with:** open media files and `.cutforge` projects from the file manager; a running window takes them over. The app offers itself for media files, but never as the default.
- **After an export:** show the file in its folder, or send it to Shrink Smithy if that is installed. In Advanced mode, Settings can also play a sound, open the folder or put the computer to sleep when an export is finished. Sleep comes after a 30-second countdown that can be cancelled, and not after a failed export.
- **Copy error report:** when an export fails, copy a text for asking for help. It leaves out file names, your home folder and passwords, and nothing is sent anywhere.

## Download

Take the file for your system from the [latest release](https://github.com/JustSomeInu/cut-smithy/releases/latest). Everything the app needs is included.

| System | File |
| --- | --- |
| macOS (Apple chip) | `Cut-Smithy_<version>_aarch64.dmg` |
| Windows (64-bit) | `Cut-Smithy_<version>_x64-setup.exe` |
| Linux (64-bit) | `Cut-Smithy_<version>_amd64.AppImage` |

[Smithy Hub](https://github.com/JustSomeInu/smithy-hub/releases/latest) installs and updates all Smithy apps in one place.

To check a download, put `SHA256SUMS.txt` from the same page next to it and run
`sha256sum -c --ignore-missing SHA256SUMS.txt` (macOS: `shasum -a 256 -c --ignore-missing SHA256SUMS.txt`).
On Windows, compare the result of `Get-FileHash <file>` in PowerShell with the list.

### First start

The apps are not signed with a paid certificate, so macOS and Windows warn once.

- **macOS:** open the app and close the warning. Then go to **System Settings → Privacy & Security**,
  scroll down to the note about Cut Smithy and choose **Open Anyway**.
- **Windows:** when SmartScreen appears, choose **More info**, then **Run anyway**.
- **Linux:** make the `.AppImage` executable (file properties, or `chmod +x`) and start it.

### Updating

Install the new version over the old one: run the new `-setup.exe`, replace the app in
Applications, or swap the `.AppImage`. Settings are kept.

## How to use it

**Cutting**

1. Drop a video on the window.
2. Move to where the part should start and press **Set In** (`I`), then to the end and press **Set Out** (`O`).
3. Click the path under **Save to** if it should not go next to the original, and press **Export cut**.

**Joining:** open the **Merge** tab, add clips and drag them into order. The app says whether they fit
together without loss or have to be converted first.

**Advanced** cuts several parts at once and can find scene changes, black parts and silence by itself.

## Privacy

Videos never leave the computer. The app downloads something only after asking: the speech model for captions, and ffmpeg if none is found. Once per start the app asks GitHub whether there is a newer version. This can be turned off, and nothing is installed by itself.

## For developers

### ffmpeg

The app looks for `ffmpeg` and `ffprobe` in this order:

1. A custom folder set in Settings
2. The app's managed download folder
3. Sidecars bundled next to the executable
4. `PATH`
5. Common install locations such as `/opt/homebrew/bin`

If none are found, the app offers to download a static build. Release builds made by CI embed the sidecars.

### Development

Besides Node.js, Rust and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/), building needs CMake, a C++ compiler and libclang (for whisper.cpp).

```bash
npm ci
npm run tauri dev
```

Checks:

```bash
npm run build && (cd src-tauri && cargo clippy --all-targets -- -D warnings && cargo test --lib)
```

### Builds

| Platform | Output | Local command |
| --- | --- | --- |
| macOS (Apple Silicon) | `.app`, `.dmg` | `./build_macos.sh` (`--bundle` to embed ffmpeg) |
| Windows (x64) | `-setup.exe` | `npx tauri build --bundles nsis` |
| Linux (x64) | `.AppImage` | `npx tauri build --bundles appimage` |

To embed ffmpeg as a sidecar, run this before building:

```bash
npm run fetch-ffmpeg && npx tauri build --config src-tauri/tauri.bundle-ffmpeg.json
```

The script writes `src-tauri/binaries/ffmpeg-<target-triple>` and `ffprobe-<target-triple>`.

`ci.yml` runs type-checking, clippy and tests on every push, except when only texts changed.

### Releases

Set the version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, commit, and push the tag `v<version>`.
`.github/workflows/release.yml` stops if the two do not match. It builds the three files into a draft,
adds `SHA256SUMS.txt` and publishes the release once every build has succeeded. Started by hand,
the workflow only builds and keeps the files for a few days, without a release.

## License

Copyright © 2026 JustSomeInu. Free software under the [GNU General Public License](LICENSE), version 3 or
later. It comes without any warranty.

## Third-party parts

The bundled ffmpeg programs are GPL-licensed static builds from martin-riedl.de (macOS/Linux) and BtbN/FFmpeg-Builds (Windows). Captions use [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (MIT).
