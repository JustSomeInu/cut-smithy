// Async workflows that touch both the backend and the store.

import { open } from "@tauri-apps/plugin-dialog";
import { N, t, tb, tbLines, tn } from "./i18n";
import * as ipc from "./ipc";
import { exportSegments, useStore } from "./store";
import type { ApiError, CutRequest, Detector, JobResult, MediaInfo, MergeItem, MergeRequest, Tab } from "./types";
import { basename, dirname, frameSeek, mainAudio, mainVideo } from "./format";
import { convertTarget } from "./compat";
import { cutsExactly, snaps } from "./config";
import { equalPoints, keepBetween, splitAt } from "./autosplit";
import { copyKey, prevKeyframe } from "./keyframes";
import { copyText } from "./clipboard";
import { captionRequest, chooseModel } from "./captions";
import { dropOnCaptions } from "./captionActions";
import { useCaptions } from "./captionStore";
import { packTranscript, removeTime, restoreTime, spanTime, unpackTranscript, type Span } from "./transcript";
import { beginSession } from "./session";
import { isProject, openProject } from "./projectActions";

export const VIDEO_EXTENSIONS = [
  "mp4", "m4v", "mov", "mkv", "webm", "avi", "ts", "mts", "m2ts", "mpg", "mpeg", "flv", "wmv", "3gp", "ogv", "mxf",
  "mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "mka",
];
// Linux (GTK) file filters are case-sensitive.
export const DIALOG_EXTENSIONS = [...VIDEO_EXTENSIONS, ...VIDEO_EXTENSIONS.map((e) => e.toUpperCase())];

const get = useStore.getState;

let loadSeq = 0;

/** One keyframe from the middle tells how the whole file was encoded. */
function checkOpenGop(info: MediaInfo, keyframes: number[]) {
  const codec = mainVideo(info)?.codec;
  const time = keyframes[Math.ceil((keyframes.length - 1) / 2)];
  if (!codec || !time) return;
  ipc
    .openGop(info.path, codec, time)
    .then((open) => get().media === info && get().setOpenGop(open))
    .catch(() => {});
}

/**
 * Open a video in the cutter, with the edits it had last time. `project` holds
 * its edits when it is opened as part of a project. Returns whether it opened.
 */
export async function openMedia(path: string, project?: { cut: unknown }): Promise<boolean> {
  const s = get();
  if (s.running) return false;
  const seq = ++loadSeq;
  s.setLoadingMedia(true);
  try {
    const info = await ipc.probeMedia(path);
    if (seq !== loadSeq) return false;
    get().setMedia(info);
    get().setTab("cut");
    // Saving a project over one that holds another video needs a new decision.
    if (!project) get().setProject(null);
    if (await beginSession(info, project?.cut)) get().notify(t("{name} is not as long as when the project was saved; check its segments", { name: info.name }), "error");
    const hasVideo = info.streams.some((x) => x.kind === "video" && !x.attached_pic);
    if (!hasVideo) {
      get().setKeyframes([], false);
      return true;
    }
    ipc
      .scanKeyframes(path)
      .then((kf) => {
        // Packet times are absolute; the player and ffmpeg's input -ss are
        // relative to the container's start time.
        const rel = kf.map((t) => Math.max(0, t - info.start_time));
        if (get().media?.path !== path) return;
        get().setKeyframes(rel, false);
        checkOpenGop(info, rel);
      })
      .catch((e) => {
        if (ipc.isCancelled(e) || get().media?.path !== path) return;
        get().setKeyframes([], false);
        get().notify(t("The keyframes could not be read: {reason}", { reason: ipc.errorMessage(e) }), "error");
      });
    return true;
  } catch (e) {
    if (seq === loadSeq) {
      get().setError(ipc.toApiError(e));
    }
    return false;
  } finally {
    if (seq === loadSeq) get().setLoadingMedia(false);
  }
}

export async function pickMedia() {
  const picked = await open({ title: t("Open file"), multiple: false, directory: false, filters: [{ name: t("Media"), extensions: DIALOG_EXTENSIONS }] });
  if (typeof picked === "string") await openMedia(picked);
}

export async function addMergePaths(paths: string[]) {
  const existing = new Set(get().mergeItems.filter((m) => !m.range).map((m) => m.path));
  const fresh = paths.filter((p) => !existing.has(p));
  if (!fresh.length) return;
  const items: MergeItem[] = fresh.map((path) => ({ id: crypto.randomUUID(), path, info: null }));
  get().addMergeItems(items);
  await loadMergeClips(items);
}

/** Send the segments the current mode would export to the end of the merge list. */
export function addSegmentsToMerge() {
  const s = get();
  if (!s.media || s.running) return;
  const labels = s.config.mode === "advanced";
  const items: MergeItem[] = exportSegments(s).map(({ start, end, label }) => ({
    id: crypto.randomUUID(),
    path: s.media!.path,
    info: s.media,
    // A segment over the full length is just the file.
    range: start > 0.001 || end < s.media!.duration - 0.001 ? { start, end } : undefined,
    label: labels ? label : undefined,
    key: copyKey(s.keyframes, start) ?? undefined,
    openGop: s.openGop,
    rotate: s.rotate || undefined,
  }));
  if (!items.length) return;
  s.addMergeItems(items);
  const total = get().mergeItems.length;
  s.notify(tn(items.length, "Added 1 clip to the merge list ({total} in total)", "Added {n} clips to the merge list ({total} in total)", { total }), "ok", { label: t("Show"), run: () => (get().setTab("merge"), get().closeToast()) });
}

export async function loadMergeClips(items: MergeItem[]) {
  // Many clips can come from one file.
  const infos = new Map<string, Promise<MediaInfo>>();
  await Promise.all(
    items.map(async (it) => {
      try {
        const probe = infos.get(it.path) ?? ipc.probeMedia(it.path);
        infos.set(it.path, probe);
        const info = await probe;
        if (it.range && it.range.start >= info.duration - 0.001) get().updateMergeItem(it.id, { error: t("This file is too short for the clip") });
        else get().updateMergeItem(it.id, { info, range: it.range && { ...it.range, end: Math.min(it.range.end, info.duration) } });
      } catch (e) {
        get().updateMergeItem(it.id, { error: ipc.errorMessage(e) });
      }
    }),
  );
}

export async function pickMergeFiles() {
  const picked = await open({ title: t("Add files to merge"), multiple: true, directory: false, filters: [{ name: t("Media"), extensions: DIALOG_EXTENSIONS }] });
  if (picked) await addMergePaths(Array.isArray(picked) ? picked : [picked]);
}

export async function pickOutputDir(current: string | null): Promise<string | null> {
  const dir = await open({ title: t("Output folder"), directory: true, multiple: false, defaultPath: current ?? undefined });
  return typeof dir === "string" ? dir : null;
}

/** Drop handler: one file opens in the cutter; several go to the merge list. */
export async function handleDrop(paths: string[]) {
  const project = paths.find(isProject);
  if (project) return openProject(project);
  const media = paths.filter((p) => VIDEO_EXTENSIONS.includes(p.split(".").pop()?.toLowerCase() ?? ""));
  if (get().tab === "captions") return dropOnCaptions(paths, media);
  const list = media.length ? media : paths;
  if (!list.length) return;
  if (get().tab === "merge" || list.length > 1) {
    get().setTab("merge");
    await addMergePaths(list);
  } else {
    await openMedia(list[0]);
  }
}

/** Files from the file manager, the command line or another app; they go in like dropped ones. */
export async function takeOpened() {
  const files = await ipc.takeOpened();
  if (!files.length) return;
  if (get().running || get().relink) get().notify(t("Finish or cancel what is running, then open the file again."), "error");
  else {
    // They were sent to be cut.
    if (get().tab === "captions") get().setTab("cut");
    await handleDrop(files);
  }
}

/** What helps to find the cause of an error, without private data. It is made when the
 *  error appears, as copying only works right after a click. */
let report: { error: ApiError; text: Promise<string> } | null = null;

export function prepareReport(error: ApiError) {
  const s = get();
  const captions = useCaptions.getState();
  const names = [...s.segments, ...s.mergeItems].flatMap((x) => (x.label ? [x.label] : []));
  const text = ipc.errorReport({
    message: error.message,
    details: error.details,
    context: [
      ["Mode", s.config.mode],
      ["View", s.tab],
      ["Format", (s.tab === "cut" ? s.config.container : s.config.merge_container) || "same as source"],
      ["Cuts", cutsExactly(s.config) ? "exact" : "keyframes"],
      ["Streams", (s.tab === "captions" ? (captions.media?.streams ?? []) : s.tab === "cut" ? (s.media?.streams ?? []) : (s.mergeItems[0]?.info?.streams ?? [])).map((x) => x.codec).join(", ")],
    ],
    files: [...new Set([...(s.media ? [s.media.path] : []), ...s.mergeItems.map((m) => m.path), ...(captions.media ? [captions.media.path] : []), ...(captions.origin?.kind === "file" ? [captions.origin.path] : []), ...(s.config.output_dir ? [s.config.output_dir] : []), ...names])],
  });
  text.catch(() => {});
  report = { error, text };
}

/** Tells whether it worked; if not, the reason is shown. */
export async function copyReport(error: ApiError): Promise<boolean> {
  if (report?.error !== error) prepareReport(error);
  try {
    await copyText(await report!.text);
    return true;
  } catch (e) {
    get().notify(ipc.errorMessage(e), "error");
    return false;
  }
}

export function buildCutRequest(): CutRequest | null {
  const s = get();
  if (!s.media) return null;
  // Labels are only visible, and so only used, in Advanced mode.
  const labels = s.config.mode === "advanced";
  const segments = exportSegments(s).map(({ start, end, label }) => ({ start, end, label: (labels && label) || null, key: copyKey(s.keyframes, start) }));
  const kept = s.media.streams.filter((x) => s.keep[x.index]);
  const video = kept.find((x) => x.kind === "video" && !x.attached_pic);
  return {
    input: s.media.path,
    segments,
    streams: kept.map((x) => x.index),
    kinds: kept.map((x) => (x.attached_pic ? "attachment" : x.kind)),
    video: video ? { codec: video.codec, b_frames: video.b_frames } : null,
    output_dir: s.config.output_dir,
    container: s.config.container || null,
    mode: s.config.mode === "simple" ? "separate" : s.config.cut_mode,
    exact: !!video && cutsExactly(s.config),
    rotate: s.rotate,
  };
}

export function buildMergeRequest(): MergeRequest | null {
  const s = get();
  const ready = s.mergeItems.filter((m): m is MergeItem & { info: MediaInfo } => !!m.info);
  if (ready.length < 2) return null;
  return {
    clips: ready.map((m) => ({
      path: m.path,
      range: m.range ? [m.range.start, m.range.end] : null,
      key: m.key ?? null,
      duration: m.info.duration,
      streams: m.info.streams,
      rotate: m.rotate ?? 0,
    })),
    output_dir: s.config.output_dir,
    container: s.config.merge_container || null,
    ...s.config.merge_streams,
    convert: s.mergeMethod === "convert" ? convertTarget(ready, s.mergeConvert) : null,
    exact: s.config.merge_streams.video && cutsExactly(s.config),
  };
}

/** Whether the result of an export will have sound to make captions from. */
export function hasSound(tab: Tab, s = get()): boolean {
  if (tab === "cut") return !!s.media?.streams.some((x) => x.kind === "audio" && s.keep[x.index]);
  return s.config.merge_streams.audio && s.mergeItems.some((m) => m.info?.streams.some((x) => x.kind === "audio"));
}

/** Advanced settings do nothing while Simple mode hides them. */
export const whenFinished = () => (get().config.mode === "advanced" ? get().config.when_finished : null);

function finished({ outputs, ms, warnings, inexact, captions }: JobResult) {
  // Shown in the status bar, where it is not in the way.
  get().setResult({ files: outputs, ms, captions: captions?.made ?? [] });
  get().closeToast();
  const notes = captions?.notes.map((n) => `${basename(n.file)}: ${n.text}`) ?? [];
  const failed = captions?.notes.some((n) => n.failed);
  if (captions?.cancelled) get().notify(t("Captions cancelled; the exported file is complete."));
  else if (failed) get().setError({ message: N("The export is complete, but its captions are not"), code: "captions", details: [...notes, warnings].filter(Boolean).join("\n") });
  else if (notes.length) get().notify(captions!.notes[0].text === "no speech was found" ? t("Saved without captions: no speech was found.") : t("Saved. {note}", { note: tbLines(notes[0]) }));
  if (failed) return;
  if (inexact.length)
    get().setError({
      message: N("Some cuts start at the keyframe before, not on the exact frame"),
      code: "warnings",
      details: [...inexact.map(([i, why]) => t("Segment {n}: {reason}", { n: i + 1, reason: tb(why) })), warnings].filter(Boolean).join("\n"),
    });
  else if (warnings) get().setError({ message: N("The export is finished, with warnings from ffmpeg"), code: "warnings", details: warnings });
}

export async function runJob(kind: Tab, run: () => Promise<JobResult>) {
  const s = get();
  if (s.running) return;
  s.setRunning(kind);
  s.setError(null);
  s.setResult(null);
  s.setProgress(null);
  try {
    const r = await run();
    finished(r);
  } catch (e) {
    if (ipc.isCancelled(e)) get().notify(t("Export cancelled; partial files were removed."));
    else {
      // The status bar opens its drawer for this.
      get().closeToast();
      get().setError(ipc.toApiError(e));
    }
  } finally {
    get().setRunning(null);
    get().setProgress(null);
  }
}

export function exportCut() {
  const req = buildCutRequest();
  if (!req) return;
  return runJob("cut", () => ipc.runCut(req, whenFinished(), hasSound("cut") ? captionRequest() : null));
}

export function exportMerge() {
  const m = buildMergeRequest();
  if (!m) return;
  return runJob("merge", () => ipc.runMerge(m, whenFinished(), hasSound("merge") ? captionRequest() : null));
}

let savingFrame = false;

/** Save the frame at the playhead as a PNG in the output folder. */
export async function saveFrame() {
  const { media, time, config, rotate } = get();
  const video = mainVideo(media);
  if (!media || !video || savingFrame) return;
  savingFrame = true;
  try {
    const out = await ipc.saveFrame(media.path, video.index, frameSeek(time, video.fps), time, config.output_dir, rotate);
    get().notify(t("Saved {name}", { name: basename(out) }), "ok", { label: t("Show"), run: () => ipc.revealPath(out).catch(() => ipc.openPath(dirname(out))) });
  } catch (e) {
    get().setError(ipc.toApiError(e));
  } finally {
    savingFrame = false;
  }
}

export type SplitMethod = Detector["kind"] | "equal";

export interface AutoSplitOptions {
  method: SplitMethod;
  /** Used by every method except "equal". */
  detector: Detector;
  /** Used by "equal". */
  parts: number;
  minLength: number;
}

const NOTHING_FOUND: Record<Detector["kind"], string> = {
  scene: N("No scene changes found. Try a lower threshold."),
  black: N("No black sections found."),
  silence: N("No silence found. Try a higher level or a shorter length."),
};

/** Replace the segments with scenes, the parts between black/silence, or equal parts. */
export async function autoSplit({ method, detector, parts, minLength }: AutoSplitOptions) {
  const s = get();
  const { media, keyframes } = s;
  if (!media || s.running) return;
  const { duration } = media;
  // Detected times can sit a rounding error before the keyframe they belong to.
  const half = 0.5 / (mainVideo(media)?.fps ?? 1000);
  const snap = (t: number) => (snaps(s.config) && keyframes?.length ? (prevKeyframe(keyframes, t + half) ?? t) : t);

  let ranges;
  if (method === "equal") {
    ranges = splitAt(equalPoints(duration, parts), duration, 0, snap);
  } else {
    const stream = detector.kind === "silence" ? mainAudio(media) : mainVideo(media);
    if (!stream) return;
    s.setRunning("scan");
    s.setError(null);
    s.setProgress(null);
    try {
      const found = await ipc.detectSplits({ input: media.path, stream: stream.index, start_time: media.start_time, duration, detector });
      if (!found.length) return get().notify(t(NOTHING_FOUND[detector.kind]));
      ranges =
        detector.kind === "scene"
          ? splitAt(found.map((r) => r.start), duration, minLength, snap)
          : keepBetween(found, duration, minLength, snap);
    } catch (e) {
      if (ipc.isCancelled(e)) get().notify(t("Scan cancelled; segments are unchanged."));
      else {
        get().setError(ipc.toApiError(e));
      }
      return;
    } finally {
      get().setRunning(null);
      get().setProgress(null);
    }
  }
  if (!ranges.length) return get().notify(t("Nothing would be left to keep, so the segments are unchanged."));
  if (ranges.length === 1 && ranges[0].start === 0 && ranges[0].end === duration)
    return get().notify(t("No usable split points: they are too close together or not on a keyframe. Segments are unchanged."));
  get().replaceSegments(ranges);
  const fewer = method === "equal" && ranges.length < parts ? ` ${t("(too few keyframes for more)")}` : "";
  get().notify(tn(ranges.length, "Split into 1 segment", "Split into {n} segments") + fewer, "ok", { label: t("Undo"), run: () => (get().undo(), get().closeToast()) });
}

// ------------------------------------------------------------- cut by text

/** Write down the speech of the open video, after asking for the model if it is not there. */
export async function makeTranscript() {
  const s = get();
  const { media, speech } = s;
  const sound = media?.streams.find((x) => x.kind === "audio" && s.keep[x.index]) ?? mainAudio(media);
  if (!media || !sound || s.running || !speech) return;
  const { model, language } = s.config.captions;
  if (!speech.models.find((m) => m.id === model)?.installed) return chooseModel(model, false, true);
  s.setRunning("listen");
  s.setError(null);
  s.setProgress(null);
  try {
    // The same rounding as when it is read back later.
    const heard = unpackTranscript(packTranscript(await ipc.transcribe({ input: media.path, stream: sound.index, language, model })));
    if (get().media !== media) return;
    if (heard) get().setTranscript(heard);
    else get().notify(t("No speech was found."));
  } catch (e) {
    if (ipc.isCancelled(e)) get().notify(t("Cancelled; nothing was changed."));
    else get().setError(ipc.toApiError(e));
  } finally {
    get().setRunning(null);
    get().setProgress(null);
  }
}

/** Cut words out of the segments that are exported. */
export function removeText(span: Span) {
  const { transcript, segments, editSegments, notify, running } = get();
  if (!transcript || running) return;
  const next = removeTime(segments, spanTime(transcript, span));
  if (next.some((x) => x.enabled)) editSegments(next);
  else notify(t("Nothing would be left to keep, so the segments are unchanged."));
}

export function restoreText(span: Span) {
  const { transcript, segments, editSegments, running } = get();
  if (transcript && !running) editSegments(restoreTime(segments, spanTime(transcript, span)));
}

export const cancelExport = () => ipc.cancelJob().catch(() => {});
