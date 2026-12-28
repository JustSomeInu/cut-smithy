# Cut Smithy

**Cut and join videos without losing quality.** For macOS, Windows and Linux, in English and German.

English · [Deutsch](README.de.md)

![Cut Smithy](assets/screenshot.webp)

## What it does

- **Simple mode:** drop a file, set In/Out (`I`/`O`), and export. Drop several files to merge them.
- **Advanced mode:** a multi-segment timeline with keyframe markers, export as separate files or merged into one, per-stream selection for audio and subtitles, and a live preview of the `ffmpeg` command.
- **Auto split:** in Advanced mode, find scene changes, black sections or silence and turn them into segments, or divide the file into equal parts. Black and silent sections are left out of the result.
- **Waveform:** the sound of the video is drawn under the segments, so cut points can be found by ear and eye. It fills in while a long file is read, follows the first audio track you keep (or the one you pick above the timeline), and can be hidden with the button there or in Settings.
- **Segment names:** name a segment in Advanced mode and the name is added to its file name (`clip-cut-01-Intro.mp4`) when exporting separate files.
- **Captions:** turn on **Create captions** and the speech in the exported file becomes subtitles, in German, English or another language. This happens on this computer; no sound leaves it. The speech model (190 MB) is downloaded once, after you agree. Captions are saved as an `.srt` file next to the video, and never over an existing one. Advanced mode also offers a subtitle track in the video (MP4, MOV, MKV, WebM), larger models and a translation to English. Speech recognition takes a while and makes mistakes, so check the text before you publish it.
- **Caption editor:** the **Captions** tab corrects the text and timing of captions. Open a video there, or press **Edit captions** after an export. It shows the captions that belong to the video, creates them from the speech, or opens an `.srt` or `.vtt` file. Then save them as an `.srt` file or draw them into the picture; Advanced mode can also put them into a copy of the video as a track. The video you opened is never changed. Unsaved captions are back when the video is opened again.
- **Cut by text:** in Advanced mode, the speech of a video becomes text beside the player. Click a word to go there, drag over words and press **Remove** (or `Del`) to cut them out; removed words are struck through and can be restored. The search finds words. This uses the same speech model as the captions, on this computer, and the text is saved with the video's segments and in projects. Speech recognition makes mistakes and often leaves out filler sounds such as "um", so listen to the cuts.
- **Rotate:** turn the picture left or right with the buttons under it. Only the note that tells players how to show the video changes, so nothing is encoded. This works for MP4 and MOV; for other files, choose MP4 as the format. Clips that are turned differently can still be joined with **Convert**.
- **Save frame:** save the frame at the playhead as a full-resolution PNG in the output folder (`C`).
- **Restore:** the segments, names and stream choices of a video come back when you open it again. If the file has changed since, the app asks first. Turn this off or clear it in Settings.
- **Projects:** save the open video, its segments, the merge list and the export settings to a `.cutforge` file with `Ctrl/⌘+S`, and open it with `Ctrl/⌘+Shift+O` or by dropping it on the window. Media files are not copied into the project; if some have moved, the app looks near the project and otherwise asks where they are.
- **Undo and redo:** segment and merge list edits can be undone with `Ctrl/⌘+Z` and redone with `Ctrl/⌘+Shift+Z`.
- **Exact cuts:** a video can only be copied from certain frames, the keyframes. Cut Smithy encodes the frames between your In point and the next keyframe again (and a few at the Out point where needed), with settings that match the source, and copies the rest. The In frame is kept, the Out frame is the first one left out. Every result is compared with the original; if it does not match, or cannot be made, the cut starts at the keyframe before and the app says why. This works for H.264 and HEVC in MP4, MOV, MKV and MPEG-TS, but not for interlaced or HDR video or files with hardly any keyframes. Advanced mode can also cut at **Keyframes only**, which encodes nothing; In points can then snap to keyframes.
- **Merge:** join whole files, or segments of different videos sent over with **Add to Merge**, in any order. The app checks up front that codecs, resolution, frame rate and audio formats match. If they do, the join is lossless, without gaps in the picture and with the sound in sync. If they do not, choose **Convert** to re-encode every clip to H.264 and AAC with one size and frame rate.
- **Language:** English or German. The app follows the system; the menu at the top right changes it.
- **Open with:** open media files and `.cutforge` projects from the file manager; a running window takes them over. The app offers itself for media files, but never as the default.
- **After an export:** show the file in its folder, or send a video to Shrink Smithy and sound to Audio Smithy if these are installed. In Advanced mode, Settings can also play a sound, open the folder or put the computer to sleep when an export is finished. Sleep comes after a 30-second countdown that can be cancelled, and not after a failed export.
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

**Correcting captions**

1. Open the **Captions** tab and drop the video on it. If it has no captions yet, press **Create from speech**.
2. Click a caption, correct its text, and set its start and end by typing, with the arrow buttons or by dragging it on the timeline.
3. Choose **Caption file** or **In the picture** and save.

**Advanced** cuts several parts at once and can find scene changes, black parts and silence by itself.

## Settings explained

**Simple** makes one cut or joins clips. **Advanced** adds several segments and the choices below.

### Export

| Setting | What it means |
| --- | --- |
| Save to | The folder for results. **Next to source** at first. |
| Container | The file type. **Same as source** is the safest. **MP4** plays nearly everywhere, **MKV** holds almost everything, **M4A** and **MKA** are for sound only. |
| Segment output (Advanced) | **Separate files** makes one file per segment, **Merge into one** joins them. |
| Cut method (Advanced) | **Exact** cuts at the frame you picked. **Keyframes only** encodes nothing, but may start a little earlier. |
| Snap In points to keyframes (Advanced) | With Keyframes only: moves each start to where a clean cut is possible, so there are no surprises. |
| Streams (Advanced) | Which picture, audio and subtitle tracks to keep. |
| ffmpeg command (Advanced) | Shows the exact command that will run. |

### Auto split (Advanced)

| Setting | What it means |
| --- | --- |
| Scenes | Splits where the picture changes suddenly. A lower **threshold** (30 % at first) finds more scenes. |
| Black | Drops black sections, such as those around ad breaks. **Shortest black** is how long one must last. |
| Silence | Drops silent sections. **Quieter than** (-35 dB at first) is what counts as silence; a higher value such as -25 finds more. |
| Equal | Divides the file into parts of the same length. |
| Shortest segment | Leaves out pieces shorter than this. |

### Merge

| Setting | What it means |
| --- | --- |
| Lossless | Joins clips as they are. They need the same format, size and sound. |
| Convert | Makes all clips alike first. This takes longer and costs a little quality. |
| Size, Frame rate | For Convert. Taken from the first clip unless you choose others. Clips of another shape get black bars. |
| Quality | For Convert: **High**, **Balanced** or **Small file**. |

### Captions and cut by text

| Setting | What it means |
| --- | --- |
| Spoken language | Automatic, or chosen by hand if the wrong one is recognised. |
| Speech model (Advanced) | **Small** (190 MB), **Medium** (540 MB) or **Large (turbo)** (570 MB). Larger ones make fewer mistakes and take longer. |
| .srt file, Track in the video (Advanced) | A text file next to the video, or subtitles inside it that can be switched on and off. |
| Translate to English (Advanced) | Writes the captions in English. Not possible with Large (turbo). |

### Caption editor

| Setting | What it means |
| --- | --- |
| Start, End | When the caption is shown. The arrow buttons take the position of the video. A neighbour that would overlap makes room. |
| Split, Join | Makes two captions of one, where the text was clicked, or joins it with the next. |
| Replace (Advanced) | Replaces a word in all captions, such as a name that was misheard. Behind the button above the list. |
| Move all by seconds (Advanced) | Shows all captions earlier or later. Behind the same button. |
| Caption file | Saves an `.srt` file next to the video. If the captions came from an `.srt` file, that one is updated; other files are never replaced. |
| In the picture | Makes a new video, `name-captions`, in which the captions are always visible. The picture is encoded again, which takes a while; the sound is copied where possible. |
| Track (Advanced) | Makes a copy of the video with captions that can be switched on and off, without encoding. |
| S, M, L, At the top, Dark box (Advanced) | Letter size, place and background for **In the picture**. The preview shows the result. |

### The Settings window

| Setting | What it means |
| --- | --- |
| Tell me about new versions | Asks GitHub once per start. On at first. |
| Accent color | The color of buttons and marks. |
| Media engine | Which ffmpeg does the work. It is part of the app, so nothing has to be changed here. |
| Show the audio waveform on the timeline | Draws the sound under the segments. On at first. |
| Restore segments when a video is reopened | Brings back earlier segments and unsaved captions. On at first. **Clear remembered** forgets them all. |
| When finished (Advanced) | Play a sound, open the folder, or put the computer to sleep. All off at first. |

### Keyboard

| Key | What it does |
| --- | --- |
| `Space` | Play or pause |
| `I` / `O` | Set the start or the end |
| `←` / `→` | One frame back or forward. With `Shift` to the next keyframe, with `Alt` one second. |
| `Home` / `End` | Jump to the start or the end |
| `S` | Split the segment (Advanced) |
| `Del` | Delete the segment (Advanced) |
| `C` | Save the frame as a picture |
| `Ctrl/⌘+E` | Export or merge |
| `I` / `O`, `↑` / `↓` | In the Captions tab: start or end the caption here, go to the one before or after |
| `Ctrl/⌘+Enter` | While typing a caption: go to the next one |
| `Ctrl/⌘+S` | In the Captions tab: save the `.srt` file |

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
the workflow only builds and tests; it keeps nothing.

## License

Copyright © 2026 JustSomeInu. Free software under the [GNU General Public License](LICENSE), version 3 or
later. It comes without any warranty.

## Third-party parts

The bundled ffmpeg programs are GPL-licensed static builds from martin-riedl.de (macOS/Linux) and BtbN/FFmpeg-Builds (Windows). Captions use [whisper.cpp](https://github.com/ggml-org/whisper.cpp) (MIT). Captions in the picture are drawn with a part of the font [Inter](https://github.com/rsms/inter) (SIL Open Font License, `assets/fonts/OFL.txt`).
