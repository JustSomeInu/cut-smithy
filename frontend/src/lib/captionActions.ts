// What the Captions tab does: opening, creating, editing and saving captions.

import { open } from "@tauri-apps/plugin-dialog";
import { t, tn } from "./i18n";
import * as ipc from "./ipc";
import { runJob, whenFinished, DIALOG_EXTENSIONS } from "./actions";
import { chooseModel } from "./captions";
import { useCaptions } from "./captionStore";
import { addCue, joinNext, parseCues, replaceText, setEnd, setStart, shiftAll, splitCue, withoutIds, type Cue } from "./cues";
import { basename, dirname, extname, mainAudio, mainVideo } from "./format";
import { player } from "./player";
import { useStore } from "./store";
import type { CaptionHow, CaptionOrigin, CaptionStyle, MediaInfo } from "./types";

const get = useCaptions.getState;
const app = useStore.getState;

const CAPTION_FILES = ["srt", "vtt"];
export const isCaptionFile = (path: string) => CAPTION_FILES.includes(extname(path));

/** Whether something would be lost without saving. */
export const isDirty = (s = get()) => s.editing && s.cues !== s.saved;

// ------------------------------------------------------------------ drafts

const SAVE_DELAY = 400;
let pending: { path: string; data: unknown } | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let writing: Promise<unknown> = Promise.resolve();

function flushDraft(): Promise<unknown> {
  clearTimeout(timer);
  const p = pending;
  pending = null;
  if (p) writing = writing.then(() => ipc.saveCaptionDraft(p.path, p.data)).catch((e) => app().notify(ipc.errorMessage(e), "error"));
  return writing;
}

/** Keeps unsaved captions, so they are back when the video is opened again. */
export function watchCaptions(): () => void {
  const stop = useCaptions.subscribe((s, p) => {
    if (s.media !== p.media) return void flushDraft();
    if (!s.media || !s.editing || (s.cues === p.cues && s.saved === p.saved) || !app().config.restore_sessions) return;
    pending = { path: s.media.path, data: isDirty(s) ? { cues: withoutIds(s.cues), language: s.language, origin: s.origin } : null };
    clearTimeout(timer);
    timer = setTimeout(flushDraft, SAVE_DELAY);
  });
  window.addEventListener("pagehide", flushDraft);
  return () => {
    stop();
    window.removeEventListener("pagehide", flushDraft);
  };
}

function readOrigin(raw: unknown): CaptionOrigin | null {
  const o = (raw ?? {}) as Record<string, unknown>;
  if (o.kind === "file" && typeof o.path === "string") return { kind: "file", path: o.path };
  if (o.kind === "track" && Number.isInteger(o.index)) return { kind: "track", index: o.index as number };
  return null;
}

// ----------------------------------------------------------------- opening

let loadSeq = 0;

/** Open a video with the captions that belong to it, or with those in `file`. */
export async function openCaptions(path: string, file?: string | null) {
  if (app().running) return;
  const seq = ++loadSeq;
  await flushDraft();
  get().setLoading(true);
  try {
    const media = await ipc.probeMedia(path);
    const found = file ? { cues: await ipc.readCaptions(file), language: "und", origin: { kind: "file", path: file } as const } : await ipc.findCaptions(path);
    const draft = app().config.restore_sessions && !file ? ((await ipc.loadCaptionDraft(path).catch(() => null)) as Record<string, unknown> | null) : null;
    if (seq !== loadSeq) return;
    get().open(media);
    if (!mainVideo(media)) get().setHow("file");
    app().setTab("captions");
    const cues = parseCues(found?.cues);
    const begin = () => found && get().start(cues, { language: found.language, origin: found.origin });
    const drafted = parseCues(draft?.cues);
    if (!drafted.length) return void begin();
    get().start(drafted, { language: typeof draft?.language === "string" ? draft.language : "und", origin: readOrigin(draft?.origin), saved: cues });
    app().notify(t("Your unsaved captions from last time are back"), "ok", {
      label: t("Discard them"),
      run: () => {
        app().closeToast();
        if (get().media !== media) return;
        if (found) begin();
        else get().open(media);
        ipc.saveCaptionDraft(path, null).catch(() => {});
      },
    });
  } catch (e) {
    if (seq === loadSeq) app().notify(ipc.errorMessage(e), "error");
  } finally {
    if (seq === loadSeq) get().setLoading(false);
  }
}

export async function pickCaptionVideo() {
  const picked = await open({ title: t("Open file"), multiple: false, directory: false, filters: [{ name: t("Media"), extensions: DIALOG_EXTENSIONS }] });
  if (typeof picked === "string") await openCaptions(picked);
}

export async function pickCaptionFile() {
  const picked = await open({ title: t("Open caption file"), multiple: false, directory: false, filters: [{ name: t("Captions"), extensions: [...CAPTION_FILES, ...CAPTION_FILES.map((e) => e.toUpperCase())] }] });
  if (typeof picked === "string") await loadCaptionFile(picked);
}

/** Use the captions in a file for the open video. */
export async function loadCaptionFile(path: string) {
  const { media } = get();
  if (app().running) return;
  if (!media) return app().notify(t("Open the video first, then its captions."));
  try {
    const cues = parseCues(await ipc.readCaptions(path));
    if (get().media === media) get().start(cues, { language: "und", origin: { kind: "file", path } });
  } catch (e) {
    app().notify(ipc.errorMessage(e), "error");
  }
}

/** Files dropped while the tab is open. */
export async function dropOnCaptions(paths: string[], videos: string[]) {
  const file = paths.find(isCaptionFile);
  if (videos.length) await openCaptions(videos[0], file);
  else if (file) await loadCaptionFile(file);
}

export async function closeCaptions() {
  await flushDraft();
  get().open(null);
}

/** Turn the speech into captions, after asking for the model if it is not there. */
export async function createCaptions() {
  const { media } = get();
  const { speech, running, config } = app();
  if (!media || !mainAudio(media) || running || !speech) return;
  const { model, language, translate } = config.captions;
  const chosen = speech.models.find((m) => m.id === model);
  if (!chosen?.installed) return chooseModel(model, false, true);
  const s = app();
  s.setRunning("listen");
  s.setError(null);
  s.setResult(null);
  s.setProgress(null);
  try {
    const made = await ipc.makeCaptions(media.path, { language, model, translate: config.mode === "advanced" && translate && chosen.translates, file: true, track: false });
    if (get().media !== media) return;
    const cues = parseCues(made.cues);
    // Nothing is in a file yet.
    if (cues.length) get().start(cues, { language: made.language, origin: null, saved: [] });
    else app().notify(t("No speech was found."));
  } catch (e) {
    if (ipc.isCancelled(e)) app().notify(t("Cancelled; nothing was changed."));
    else app().setError(ipc.toApiError(e));
  } finally {
    app().setRunning(null);
    app().setProgress(null);
  }
}

// ----------------------------------------------------------------- editing

const length = () => get().media?.duration ?? 0;

/** Runs an edit on the selected caption. */
function onActive(edit: (cues: Cue[], i: number) => void) {
  const { cues, activeId } = get();
  const i = cues.findIndex((c) => c.id === activeId);
  if (i >= 0 && !app().running) edit(cues, i);
}

export const startHere = () => onActive((cues, i) => get().edit(setStart(cues, i, get().time)));
export const endHere = () => onActive((cues, i) => get().edit(setEnd(cues, i, get().time, length())));
export const setTimes = (which: "start" | "end", time: number) => onActive((cues, i) => get().edit(which === "start" ? setStart(cues, i, time) : setEnd(cues, i, time, length())));

export const setText = (id: string, text: string) => get().edit(get().cues.map((c) => (c.id === id ? { ...c, text } : c)), id, `text-${id}`);

export const split = (caret: number | null) =>
  onActive((cues, i) => {
    const next = splitCue(cues, i, get().time, caret);
    if (next === cues) app().notify(t("This caption is too short to split."));
    else get().edit(next);
  });

export const join = () => onActive((cues, i) => get().edit(joinNext(cues, i)));

export const remove = () =>
  onActive((cues, i) => {
    const next = cues.filter((_, k) => k !== i);
    get().edit(next, next[Math.min(i, next.length - 1)]?.id ?? null);
  });

export function add() {
  if (!get().media || app().running) return;
  const added = addCue(get().cues, get().time, length());
  if (added) get().edit(added.cues, added.id);
  else app().notify(t("There is no room for a new caption here. Move to a gap first."));
}

export function go(by: number) {
  const { cues, activeId, select } = get();
  const next = cues[cues.findIndex((c) => c.id === activeId) + by];
  if (!next) return;
  select(next.id);
  player.seek(next.start);
}

export function shift(by: number) {
  if (!app().running) get().edit(shiftAll(get().cues, by));
}

export function replaceAll(find: string, by: string) {
  if (app().running) return;
  const { cues, count } = replaceText(get().cues, find, by);
  get().edit(cues);
  app().notify(count ? tn(count, "Replaced in 1 place", "Replaced in {n} places") : t("Not found in the captions."), count ? "ok" : "info");
}

// ------------------------------------------------------------------ saving

/** Simple has no track and no choice of looks. */
export const effectiveHow = (how: CaptionHow, advanced: boolean, media: MediaInfo | null): CaptionHow =>
  !mainVideo(media) || (how === "track" && !advanced) ? "file" : how;

export const PLAIN_STYLE: CaptionStyle = { size: "medium", top: false, box: false };
export const currentStyle = (config = app().config): CaptionStyle => (config.mode === "advanced" ? config.caption_style : PLAIN_STYLE);

/** Write the .srt file. */
export async function saveCaptionFile() {
  const { media, cues, language, origin, editing } = get();
  if (!media || !editing || app().running) return;
  try {
    const path = await ipc.saveCaptions(media.path, origin?.kind === "file" ? origin.path : null, { language, cues: withoutIds(cues) });
    if (get().media !== media) return;
    get().markSaved(cues, { kind: "file", path });
    app().notify(t("Saved {name}", { name: basename(path) }), "ok", { label: t("Show"), run: () => ipc.revealPath(path).catch(() => ipc.openPath(dirname(path))) });
  } catch (e) {
    app().notify(ipc.errorMessage(e), "error");
  }
}

/** Save in the way that is chosen. */
export async function exportCaptions() {
  const { media, cues, language, origin, editing } = get();
  const { config } = app();
  if (!media || !editing || !cues.some((c) => c.text.trim()) || app().running) return;
  const how = effectiveHow(get().how, config.mode === "advanced", media);
  if (how === "file") return saveCaptionFile();
  const track = origin?.kind === "track" ? origin.index : null;
  await runJob("captions", () =>
    ipc.runCaptions({ input: media.path, captions: { language, cues: withoutIds(cues) }, how, style: currentStyle(), track, output_dir: config.output_dir }, whenFinished()),
  );
}

// ---------------------------------------------------------------- keyboard

/** Shortcuts of the tab while no text is being typed. Returns whether the key was one. */
export function captionKey(e: KeyboardEvent): boolean {
  const { media, time, select, activeId } = get();
  if (!media || e.ctrlKey || e.metaKey) return false;
  const fps = mainVideo(media)?.fps ?? 25;
  const step = (n: number) => (player.pause(), player.seek(Math.max(0, (Math.round(time * fps) + n) / fps + 0.0005)));
  switch (e.key) {
    case " ":
      player.toggle();
      return true;
    case "ArrowLeft":
    case "ArrowRight": {
      const dir = e.key === "ArrowLeft" ? -1 : 1;
      if (e.altKey) player.seek(time + dir);
      else step(dir);
      return true;
    }
    case "ArrowUp":
    case "ArrowDown":
      go(e.key === "ArrowUp" ? -1 : 1);
      return true;
    case "i":
    case "I":
      startHere();
      return true;
    case "o":
    case "O":
      endHere();
      return true;
    case "Delete":
    case "Backspace":
      remove();
      return true;
    case "Escape":
      select(null);
      return !!activeId;
    case "Home":
      player.seek(0);
      return true;
    case "End":
      player.seek(media.duration);
      return true;
    default:
      return false;
  }
}
