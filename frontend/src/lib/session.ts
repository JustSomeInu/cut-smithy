// Remembers the edits of each video, so they are back when it is opened again.

import { t, tn } from "./i18n";
import * as ipc from "./ipc";
import { useStore } from "./store";
import { parseCut, readCut, type CutState } from "./project";
import type { AppConfig, MediaInfo } from "./types";
import { basename } from "./format";

const get = useStore.getState;
const SAVE_DELAY = 400;

type Shared = Pick<AppConfig, "container" | "cut_mode">;
const shared = ({ container, cut_mode }: Shared): Shared => ({ container, cut_mode });
const same = (a: Shared, b: Shared) => a.container === b.container && a.cut_mode === b.cut_mode;

/** The open video: its untouched state and what is stored for it now. */
let current: { path: string; fresh: string; stored: string } | null = null;
let pending: { path: string; data: CutState | null } | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let writing: Promise<unknown> = Promise.resolve();

/** Settings from before a video brought its own; other videos get them back. */
let borrowed: { before: Shared; during: Shared } | null = null;

/** Write what is still waiting. Writes run one after the other. */
export function flushSession(): Promise<unknown> {
  clearTimeout(timer);
  const p = pending;
  pending = null;
  if (p) writing = writing.then(() => ipc.saveSession(p.path, p.data)).catch((e) => get().notify(ipc.errorMessage(e), "error"));
  return writing;
}

function returnSettings() {
  if (borrowed && same(get().config, borrowed.during)) get().setConfig(borrowed.before);
  borrowed = null;
}

/** What to write to the config: not the settings a restored video brought along. */
export const settingsToStore = (c: AppConfig): AppConfig => (borrowed && same(c, borrowed.during) ? { ...c, ...borrowed.before } : c);

function apply(state: CutState) {
  const before = borrowed?.before ?? shared(get().config);
  get().restoreCut(state);
  borrowed = { before, during: shared(get().config) };
}

/**
 * Called right after a video was opened. Brings back `project` state if given,
 * otherwise what is remembered. Returns whether the video has another length
 * than the stored edits were made for.
 */
export async function beginSession(media: MediaInfo, project?: unknown): Promise<boolean> {
  returnSettings();
  const fresh = JSON.stringify(readCut(get()));
  current = null;
  let lengthDiffers = false;
  const start = (stored: string) => (current = { path: media.path, fresh, stored });

  if (project !== undefined) {
    const state = parseCut(project, media);
    if (state) apply(state);
    lengthDiffers = !state || Math.abs(state.duration - media.duration) > 0.5;
    start(fresh);
    remember();
    return lengthDiffers;
  }
  if (!get().config.restore_sessions) return false;

  await writing;
  const session = await ipc.loadSession(media.path).catch(() => null);
  if (get().media !== media) return false;
  const state = session && parseCut(session.data, media);
  if (!state || JSON.stringify(state) === fresh) {
    start(fresh);
    return false;
  }
  if (session.changed) {
    start(fresh);
    get().notify(t("{name} has changed since it was last edited here", { name: basename(media.path) }), "info", {
      label: t("Restore segments"),
      run: () => {
        get().closeToast();
        if (get().media === media) apply(state);
      },
    });
    return false;
  }
  apply(state);
  start(JSON.stringify(readCut(get())));
  const n = state.segments.length;
  get().notify(tn(n, "Restored the segment from last time", "Restored {n} segments from last time"), "ok", {
    label: t("Start over"),
    run: () => {
      get().closeToast();
      if (get().media !== media) return;
      returnSettings();
      get().resetKeep();
      get().setRotate(0);
      get().resetSegments();
    },
  });
  return false;
}

function remember() {
  const s = get();
  if (!current || s.media?.path !== current.path || !s.config.restore_sessions) return;
  const data = readCut(s);
  const text = JSON.stringify(data);
  if (text === current.stored) return;
  current.stored = text;
  pending = { path: current.path, data: text === current.fresh ? null : data };
  clearTimeout(timer);
  timer = setTimeout(flushSession, SAVE_DELAY);
}

/** Start following the store. Returns a function that stops it. */
export function watchSession(): () => void {
  const stop = useStore.subscribe((s, p) => {
    if (s.media !== p.media) {
      flushSession();
      if (!s.media) {
        current = null;
        returnSettings();
      }
      return;
    }
    if (s.segments !== p.segments || s.activeId !== p.activeId || s.keep !== p.keep || s.rotate !== p.rotate || s.transcript !== p.transcript || !same(s.config, p.config)) remember();
  });
  window.addEventListener("pagehide", flushSession);
  return () => {
    stop();
    window.removeEventListener("pagehide", flushSession);
  };
}
