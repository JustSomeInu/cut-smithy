// Merge compatibility (concat demuxer + stream copy needs matching streams)
// and container warnings for cuts.

import { N, num, t, tb } from "./i18n";
import type { ConvertSettings, MediaInfo, MergeItem, MergeStreams, StreamTrack } from "./types";
import { extname, formatFps, mainAudio, mainVideo } from "./format";

export interface Issue {
  level: "error" | "warn";
  text: string;
}

const close = (a: number | null, b: number | null) => a === b || (a != null && b != null && Math.abs(a - b) < 0.01);
const isHdr = (v: StreamTrack | null) => v?.color_transfer === "smpte2084" || v?.color_transfer === "arib-std-b67";
const count = (m: MediaInfo, k: StreamTrack["kind"]) => m.streams.filter((s) => s.kind === k && !s.attached_pic).length;

type Clip = MergeItem & { info: MediaInfo };

/** The main video of a clip as it is shown, with the turn it was given. */
function shownVideo({ info, rotate = 0 }: Clip): StreamTrack | null {
  const v = mainVideo(info);
  if (!v || !rotate) return v;
  const rotation = (v.rotation + rotate) % 360;
  return rotate % 180 ? { ...v, rotation, display_width: v.display_height, display_height: v.display_width } : { ...v, rotation };
}

/** Turning without encoding only works where players respect it. */
export function rotateIssues(source: string, container: string, rotate = 0): Issue[] {
  if (!rotate || MP4_FAMILY.has(container || extname(source))) return [];
  return [{ level: "error", text: t("Only MP4 and MOV files can be rotated without quality loss. Choose MP4 as the format.") }];
}

/** Drop repeats: many clips can come from the same file. */
const unique = (issues: Issue[]) => issues.filter((a, i) => issues.findIndex((b) => b.text === a.text && b.level === a.level) === i);

/** Why the clips cannot, or may not cleanly, be joined without re-encoding. `reasons` says which
 *  clips cannot be cut exactly, when that is wanted. */
export function mergeIssues(items: Clip[], keep: MergeStreams, reasons?: Record<string, string | null>): Issue[] {
  if (items.length < 2) return [];
  const issues: Issue[] = [];
  const add = (level: Issue["level"], text: string) => issues.push({ level, text });
  const [{ info: ref }, ...rest] = items;
  const first = ref.name;
  const rv = keep.video ? shownVideo(items[0]) : null;
  const ra = keep.audio ? mainAudio(ref) : null;

  for (const clip of rest) {
    const m = clip.info;
    const v = keep.video ? shownVideo(clip) : null;
    const a = keep.audio ? mainAudio(m) : null;
    const who = m.name;
    if (!!rv !== !!v) add("error", t(v ? "{who} has video, {first} has none" : "{who} has no video, {first} has", { who, first }));
    if (rv && v) {
      if (rv.codec !== v.codec) add("error", t("{who}: video codec {a} instead of {b}", { who, a: v.codec, b: rv.codec }));
      if (rv.width !== v.width || rv.height !== v.height) add("error", t("{who}: size {a} instead of {b}", { who, a: `${v.width}×${v.height}`, b: `${rv.width}×${rv.height}` }));
      if (rv.rotation !== v.rotation) add("error", t("{who}: rotated by {a}° instead of {b}°", { who, a: v.rotation, b: rv.rotation }));
      if (!close(rv.fps, v.fps)) add("warn", t("{who}: {a} instead of {b}", { who, a: formatFps(v.fps) || "?", b: formatFps(rv.fps) || "?" }));
      if (rv.pix_fmt !== v.pix_fmt) add("warn", t("{who}: pixel format {a} instead of {b}", { who, a: v.pix_fmt ?? "?", b: rv.pix_fmt ?? "?" }));
      if (rv.profile !== v.profile) add("warn", t("{who}: video profile {a} instead of {b}", { who, a: v.profile ?? "?", b: rv.profile ?? "?" }));
      if (isHdr(rv) !== isHdr(v)) add("warn", t("{who}: {a} instead of {b}", { who, a: isHdr(v) ? "HDR" : "SDR", b: isHdr(rv) ? "HDR" : "SDR" }));
    }
    if (!!ra !== !!a) add("error", t(a ? "{who} has sound, {first} has none" : "{who} has no sound, {first} has", { who, first }));
    if (ra && a) {
      if (ra.codec !== a.codec) add("error", t("{who}: audio codec {a} instead of {b}", { who, a: a.codec, b: ra.codec }));
      if (ra.sample_rate !== a.sample_rate) add("error", t("{who}: sample rate {a} instead of {b}", { who, a: a.sample_rate, b: ra.sample_rate }));
      if (ra.channels !== a.channels) add("warn", t("{who}: {a} audio channels instead of {b}", { who, a: a.channels, b: ra.channels }));
      if (ra.profile !== a.profile) add("warn", t("{who}: audio profile {a} instead of {b}", { who, a: a.profile ?? "?", b: ra.profile ?? "?" }));
    }
    for (const [k, on] of [["audio", keep.audio], ["subtitle", keep.subtitles]] as const) {
      if (on && count(m, k) !== count(ref, k))
        add("warn", t(k === "audio" ? "{who}: number of audio tracks {a} instead of {b}" : "{who}: number of subtitle tracks {a} instead of {b}", { who, a: count(m, k), b: count(ref, k) }));
    }
  }

  if (keep.video) {
    const early = items.filter((m) => m.range && m.key !== undefined && m.range.start - m.key > 0.02);
    for (const m of early.filter((m) => !reasons || reasons[m.id]))
      add("warn", t("Clip {n} starts {s} s early, at the keyframe before its In point", { n: items.indexOf(m) + 1, s: num((m.range!.start - m.key!).toFixed(2)) }) + (reasons ? ` (${tb(reasons[m.id]!)})` : ""));
    if (items.some((m, i) => i > 0 && m.openGop && m.range && m.range.start > 0 && (!reasons || reasons[m.id]))) add("warn", t(OPEN_GOP));
  }
  return unique(issues);
}

export const OPEN_GOP = N("Frames may be garbled where clips meet: the keyframes of this video depend on the frames before them (open GOP). Converting avoids this");

/** What converting to a common format gives up. */
export function convertIssues(items: Clip[], keep: MergeStreams, container: string): Issue[] {
  const issues: Issue[] = [];
  if (!keep.video && !keep.audio) issues.push({ level: "error", text: t("Keep video or audio to convert") });
  if (container === "webm") issues.push({ level: "error", text: t("Converted clips are H.264 and AAC, which WebM cannot hold; use .mp4 or .mkv") });
  if (keep.video && (container === "m4a" || container === "mka")) issues.push({ level: "error", text: t(".{ext} only holds audio; turn off video or use .mp4", { ext: container }) });
  if (keep.video && items.some((m) => isHdr(mainVideo(m.info)))) issues.push({ level: "warn", text: t("HDR video is converted to SDR without tone mapping; colors may look flat") });
  if (keep.audio && items.some((m) => count(m.info, "audio") > 1)) issues.push({ level: "warn", text: t("Only the first audio track of each clip is kept") });
  if (keep.subtitles && items.some((m) => count(m.info, "subtitle") > 0)) issues.push({ level: "warn", text: t("Subtitles are left out") });
  return issues;
}

/** Size and frame rate clips are converted to. */
export function convertTarget(items: Clip[], c: ConvertSettings) {
  const v = items.map(shownVideo).find((x) => x) ?? null;
  const even = (n: number) => n - (n % 2);
  return {
    width: c.size?.width ?? even(v?.display_width ?? 1280),
    height: c.size?.height ?? even(v?.display_height ?? 720),
    fps: c.fps ?? v?.fps ?? 30,
    quality: c.quality,
  };
}

/** Sizes and rates found in the clips, plus common ones. */
export function convertChoices(items: Clip[]) {
  const videos = items.map(shownVideo).filter((v): v is StreamTrack => !!v);
  const sizes = videos.flatMap((v) => (v.display_width && v.display_height ? [`${v.display_width - (v.display_width % 2)}x${v.display_height - (v.display_height % 2)}`] : []));
  const rates = videos.flatMap((v) => (v.fps ? [Number(v.fps.toFixed(3))] : []));
  return {
    sizes: [...new Set([...sizes, "3840x2160", "1920x1080", "1280x720"])],
    rates: [...new Set([...rates, 60, 30, 25])].sort((a, b) => b - a),
  };
}

const MP4_FAMILY = new Set(["mp4", "m4v", "mov"]);
const MP4_SUBS = new Set(["mov_text", "tx3g"]);
const MKV_ONLY_VIDEO = new Set(["vp8", "vp9", "theora"]);

/** Problems with stream-copying the kept streams into the target container. */
export function containerIssues(source: string, container: string, kept: StreamTrack[]): Issue[] {
  const ext = container || extname(source);
  const issues: Issue[] = [];
  if (MP4_FAMILY.has(ext)) {
    const subs = kept.filter((s) => s.kind === "subtitle" && !MP4_SUBS.has(s.codec));
    if (subs.length)
      issues.push({ level: "error", text: t("Subtitles of the type {codec} do not fit into .{ext}; use .mkv or leave them out", { codec: subs.map((s) => s.codec).join(", "), ext }) });
    if (kept.some((s) => s.kind === "video" && MKV_ONLY_VIDEO.has(s.codec)))
      issues.push({ level: "warn", text: t("Many players cannot show VP8/VP9 video in .{ext}; .mkv or .webm is safer", { ext }) });
  }
  if (extname(source) === "avi" && ext !== "avi") {
    const v = kept.find((s) => s.kind === "video" && s.b_frames > 0 && ["h264", "hevc"].includes(s.codec));
    if (v) issues.push({ level: "error", text: t("An AVI does not store the order in which its {codec} frames are shown, so they cannot be copied into .{ext}; keep “Same as source”", { codec: v.codec.toUpperCase(), ext }) });
  }
  if (ext === "webm" && kept.some((s) => (s.kind === "video" && !["vp8", "vp9", "av1"].includes(s.codec)) || (s.kind === "audio" && !["opus", "vorbis"].includes(s.codec))))
    issues.push({ level: "error", text: t("WebM only holds VP8/VP9/AV1 video and Opus/Vorbis audio") });
  if (kept.some((s) => s.kind === "data" || s.kind === "attachment") && ext !== "mkv")
    issues.push({ level: "warn", text: t("Data/attachment streams are usually only supported in .mkv") });
  return issues;
}

export const CONTAINERS = [
  { value: "", label: N("Same as source") },
  { value: "mkv", label: "MKV" },
  { value: "mp4", label: "MP4" },
  { value: "mov", label: "MOV" },
  { value: "ts", label: "MPEG-TS" },
  { value: "webm", label: "WebM" },
  { value: "m4a", label: N("M4A (audio)") },
  { value: "mka", label: N("MKA (audio)") },
];
