// App state (zustand). Selectors keep timeline scrubbing cheap: only the
// playhead and time readouts subscribe to `time`.

import { create } from "zustand";
import { t as tr } from "./i18n";
import type { ApiError, AppConfig, CaptionInfo, CaptionSettings, ConvertSettings, Job, JobProgress, MediaInfo, MergeItem, LoadedProject, MergeMethod, Segment, Tab, TimeRange, ToolStatus, Verdict, Waveform } from "./types";
import { useShallow } from "zustand/react/shallow";
import { DEFAULT_CONFIG, cutsExactly, snaps } from "./config";
import { prevKeyframe } from "./keyframes";
import type { CutState, StoredProject } from "./project";
import { unpackTranscript, type Transcript } from "./transcript";

export interface ToastData {
  id: number;
  message: string;
  tone: "ok" | "error" | "info";
  action?: { label: string; run: () => void };
}

export interface OpenProject {
  path: string;
  /** `projectKey` of the state that is in the file. */
  saved: string;
}

const uid = () => crypto.randomUUID();
const EPS = 0.001;
const MAX_HISTORY = 200;

/** What undo restores: the segments and which one was selected. */
type Snapshot = Pick<State, "segments" | "activeId">;

interface State {
  config: AppConfig;
  setConfig: (patch: Partial<AppConfig>) => void;
  replaceConfig: (c: AppConfig) => void;

  tools: ToolStatus | null;
  setTools: (t: ToolStatus) => void;

  tab: Tab;
  setTab: (t: Tab) => void;

  // ---- cut workspace
  media: MediaInfo | null;
  loadingMedia: boolean;
  keyframes: number[] | null;
  keyframesLoading: boolean;
  /** See `MergeItem.openGop`. */
  openGop: boolean;
  /** Which of the exported segments can be cut exactly; `null` while unknown. */
  verdicts: Verdict[] | null;
  waveform: Waveform | null;
  /** Audio track picked for the waveform; `null` follows the streams that are kept. */
  waveTrack: number | null;
  segments: Segment[];
  activeId: string | null;
  keep: Record<number, boolean>;
  /** Degrees the picture is turned clockwise: 0, 90, 180 or 270. */
  rotate: number;
  /** The speech of the open video, to cut by it. */
  transcript: Transcript | null;
  /** What is shown beside the player in Advanced. */
  side: "segments" | "text";
  time: number;
  playing: boolean;
  setLoadingMedia: (v: boolean) => void;
  setMedia: (m: MediaInfo) => void;
  closeMedia: () => void;
  setKeyframes: (k: number[] | null, loading: boolean) => void;
  setOpenGop: (v: boolean) => void;
  setVerdicts: (v: Verdict[] | null) => void;
  setWaveform: (w: Waveform | null) => void;
  setWaveTrack: (index: number) => void;
  setTime: (t: number) => void;
  setPlaying: (p: boolean) => void;
  snap: (t: number) => number;
  setIn: (t: number) => string | null;
  setOut: (t: number) => string | null;
  split: (t: number) => string | null;
  addSegment: (t: number) => void;
  removeSegment: (id: string) => void;
  /** Edits sharing a `gesture` (e.g. one drag) undo as a single step. */
  updateSegment: (id: string, patch: Partial<Segment>, gesture?: string) => void;
  moveSegment: (id: string, dir: -1 | 1) => void;
  selectSegment: (id: string) => void;
  resetSegments: () => void;
  /** Take over segments that were changed by the text. */
  editSegments: (segments: Segment[]) => void;
  /** Replace all segments, e.g. with the result of an auto split. */
  replaceSegments: (ranges: TimeRange[]) => void;
  past: Snapshot[];
  future: Snapshot[];
  gesture: string | null;
  undo: () => void;
  redo: () => void;
  setKeep: (index: number, keep: boolean) => void;
  resetKeep: () => void;
  setRotate: (degrees: number) => void;
  setTranscript: (t: Transcript | null) => void;
  setSide: (side: "segments" | "text") => void;
  /** Replace the edits of the open video with stored ones. */
  restoreCut: (c: CutState) => void;

  // ---- merge workspace
  mergeItems: MergeItem[];
  addMergeItems: (items: MergeItem[]) => void;
  updateMergeItem: (id: string, patch: Partial<MergeItem>) => void;
  removeMergeItem: (id: string) => void;
  moveMergeItem: (from: number, to: number) => void;
  clearMerge: () => void;
  /** Every clip that was ever listed, so undo can bring it back as it is now. */
  mergeKnown: Record<string, MergeItem>;
  mergePast: string[][];
  mergeFuture: string[][];
  undoMerge: () => void;
  redoMerge: () => void;
  /** Replace the list and its settings with those of a project. */
  loadMerge: (items: MergeItem[], m: StoredProject["merge"]) => void;
  mergeMethod: MergeMethod;
  mergeConvert: ConvertSettings;
  setMergeMethod: (m: MergeMethod) => void;
  setMergeConvert: (patch: Partial<ConvertSettings>) => void;

  // ---- project
  project: OpenProject | null;
  setProject: (p: OpenProject | null) => void;
  /** Set while the user is asked where the files of a project are. */
  relink: { path: string; loaded: LoadedProject } | null;
  setRelink: (r: State["relink"]) => void;

  // ---- jobs & feedback
  /** Speech models and languages. */
  speech: CaptionInfo | null;
  /** The model that is asked for, or loaded once `bytes` is set. `on` turns captions on after it; `forText` asks for cutting by text. */
  speechAsk: { id: string; on: boolean; bytes: number | null; forText?: boolean } | null;
  setSpeech: (i: CaptionInfo) => void;
  setSpeechAsk: (a: State["speechAsk"]) => void;
  setCaptions: (patch: Partial<CaptionSettings>) => void;

  running: Job | null;
  progress: JobProgress | null;
  lastError: ApiError | null;
  /** Files of the last export, until they are dismissed or the next one starts. */
  result: { files: string[]; ms: number; captions: [string, string | null][] } | null;
  setResult: (r: State["result"]) => void;
  toast: ToastData | null;
  setRunning: (r: Job | null) => void;
  setProgress: (p: JobProgress | null) => void;
  setError: (e: ApiError | null) => void;
  notify: (message: string, tone?: ToastData["tone"], action?: ToastData["action"]) => void;
  closeToast: () => void;
}

const sameSegments = (a: Segment[], b: Segment[]) =>
  a.length === b.length && a.every((x, i) => (Object.keys({ ...x, ...b[i] }) as (keyof Segment)[]).every((k) => x[k] === b[i][k]));

/** State patch for a segment edit: records the previous state for undo and skips edits that change nothing. */
function edit(s: State, next: Snapshot, gesture: string | null = null): Partial<State> {
  if (sameSegments(s.segments, next.segments)) return { activeId: next.activeId };
  const grouped = gesture !== null && gesture === s.gesture;
  const past = grouped ? s.past : [...s.past, { segments: s.segments, activeId: s.activeId }].slice(-MAX_HISTORY);
  return { ...next, past, future: [], gesture };
}

/** State patch for a change of the merge list; `items` is the new list. */
function editMerge(s: State, items: MergeItem[]): Partial<State> {
  const mergeKnown = { ...s.mergeKnown, ...Object.fromEntries(items.map((m) => [m.id, m])) };
  return { mergeItems: items, mergeKnown, mergePast: [...s.mergePast, s.mergeItems.map((m) => m.id)].slice(-MAX_HISTORY), mergeFuture: [] };
}

export const DEFAULT_CONVERT: ConvertSettings = { size: null, fps: null, quality: "balanced" };

const NO_HISTORY = { past: [], future: [], gesture: null };

const fullSegment = (duration: number): Segment => ({ id: uid(), start: 0, end: duration, enabled: true });

/** Default stream selection: everything except data streams and cover art. */
const defaultKeep = (m: MediaInfo) =>
  Object.fromEntries(m.streams.map((s) => [s.index, (s.kind === "video" && !s.attached_pic) || s.kind === "audio" || s.kind === "subtitle"]));

export const useStore = create<State>()((set, get) => ({
  config: DEFAULT_CONFIG,
  setConfig: (patch) => set((s) => ({ config: { ...s.config, ...patch } })),
  replaceConfig: (config) => set({ config, tab: config.tab }),

  tools: null,
  setTools: (tools) => set({ tools }),

  tab: "cut",
  setTab: (tab) => set((s) => ({ tab, config: { ...s.config, tab } })),

  media: null,
  loadingMedia: false,
  keyframes: null,
  keyframesLoading: false,
  openGop: false,
  verdicts: null,
  waveform: null,
  waveTrack: null,
  segments: [],
  activeId: null,
  keep: {},
  rotate: 0,
  transcript: null,
  side: "segments",
  time: 0,
  playing: false,
  setLoadingMedia: (loadingMedia) => set({ loadingMedia }),
  setMedia: (media) => {
    const seg = fullSegment(media.duration);
    set({ media, segments: [seg], activeId: seg.id, keep: defaultKeep(media), rotate: 0, transcript: null, time: 0, playing: false, keyframes: null, keyframesLoading: true, openGop: false, waveTrack: null, ...NO_HISTORY });
  },
  // Without the video, saving over the project would drop its segments.
  closeMedia: () => set({ project: null, media: null, segments: [], activeId: null, keep: {}, rotate: 0, transcript: null, keyframes: null, keyframesLoading: false, time: 0, playing: false, ...NO_HISTORY }),
  setKeyframes: (keyframes, keyframesLoading) => set({ keyframes, keyframesLoading }),
  setOpenGop: (openGop) => set({ openGop }),
  setVerdicts: (verdicts) => set({ verdicts }),
  setWaveform: (waveform) => set({ waveform }),
  setWaveTrack: (waveTrack) => set({ waveTrack }),
  setTime: (time) => set({ time }),
  setPlaying: (playing) => set({ playing }),

  snap: (t) => {
    const { config, keyframes } = get();
    if (!snaps(config) || !keyframes?.length) return t;
    return prevKeyframe(keyframes, t) ?? t;
  },

  setIn: (t) => {
    const { segments, activeId, snap, media } = get();
    const seg = segments.find((s) => s.id === activeId) ?? segments[0];
    if (!seg || !media) return tr("Open a video first");
    const start = snap(t);
    if (start >= seg.end - EPS) {
      get().updateSegment(seg.id, { start, end: media.duration });
      return start >= media.duration - EPS ? tr("In point is at the very end") : null;
    }
    get().updateSegment(seg.id, { start });
    return null;
  },
  setOut: (t) => {
    const { segments, activeId, media } = get();
    const seg = segments.find((s) => s.id === activeId) ?? segments[0];
    if (!seg || !media) return tr("Open a video first");
    if (t <= seg.start + EPS) return tr("Out point must come after the In point");
    get().updateSegment(seg.id, { end: Math.min(t, media.duration) });
    return null;
  },
  split: (t) => {
    const { segments, activeId, snap } = get();
    const at = snap(t);
    const inside = (s: Segment) => at > s.start + EPS && at < s.end - EPS;
    const seg = segments.find((s) => s.id === activeId && inside(s)) ?? segments.find(inside);
    if (!seg) return tr("Move the playhead inside a segment (away from a keyframe-snapped edge) to split it");
    const second: Segment = { id: uid(), start: at, end: seg.end, enabled: seg.enabled };
    const i = segments.indexOf(seg);
    const next = [...segments];
    next.splice(i, 1, { ...seg, end: at }, second);
    set((s) => edit(s, { segments: next, activeId: second.id }));
    return null;
  },
  addSegment: (t) => {
    const { media, segments, snap } = get();
    if (!media) return;
    const start = Math.min(snap(t), Math.max(0, media.duration - 1));
    const end = Math.min(media.duration, start + Math.max(1, Math.min(10, media.duration / 10)));
    const seg: Segment = { id: uid(), start, end, enabled: true };
    const next = [...segments, seg].sort((a, b) => a.start - b.start);
    set((s) => edit(s, { segments: next, activeId: seg.id }));
  },
  removeSegment: (id) => {
    const { segments, media, activeId } = get();
    let next = segments.filter((s) => s.id !== id);
    if (!next.length && media) next = [fullSegment(media.duration)];
    set((s) => edit(s, { segments: next, activeId: activeId === id ? next[0]?.id ?? null : activeId }));
  },
  updateSegment: (id, patch, gesture) =>
    set((s) => {
      const segments = s.segments.map((seg) => {
        if (seg.id !== id) return seg;
        const dur = s.media?.duration ?? Infinity;
        const next = { ...seg, ...patch };
        next.start = Math.max(0, Math.min(next.start, dur));
        next.end = Math.max(0, Math.min(next.end, dur));
        return next;
      });
      return edit(s, { segments, activeId: s.activeId }, gesture);
    }),
  moveSegment: (id, dir) =>
    set((s) => {
      const i = s.segments.findIndex((x) => x.id === id);
      const j = i + dir;
      if (i < 0 || j < 0 || j >= s.segments.length) return s;
      const next = [...s.segments];
      [next[i], next[j]] = [next[j], next[i]];
      return edit(s, { segments: next, activeId: s.activeId });
    }),
  selectSegment: (activeId) => set({ activeId }),
  resetSegments: () => {
    const { media, segments } = get();
    if (!media) return;
    const seg = fullSegment(media.duration);
    const only = segments.length === 1 ? segments[0] : null;
    if (only && sameSegments([{ ...only, id: seg.id }], [seg])) return;
    set((s) => edit(s, { segments: [seg], activeId: seg.id }));
  },
  editSegments: (segments) =>
    set((s) => edit(s, { segments, activeId: segments.some((x) => x.id === s.activeId) ? s.activeId : (segments[0]?.id ?? null) })),
  replaceSegments: (ranges) => {
    if (!ranges.length) return;
    const segments: Segment[] = ranges.map(({ start, end }) => ({ id: uid(), start, end, enabled: true }));
    set((s) => edit(s, { segments, activeId: segments[0].id }));
  },
  ...NO_HISTORY,
  undo: () =>
    set((s) => {
      const prev = s.past[s.past.length - 1];
      if (!prev) return s;
      return { ...prev, past: s.past.slice(0, -1), future: [...s.future, { segments: s.segments, activeId: s.activeId }], gesture: null };
    }),
  redo: () =>
    set((s) => {
      const next = s.future[s.future.length - 1];
      if (!next) return s;
      return { ...next, past: [...s.past, { segments: s.segments, activeId: s.activeId }], future: s.future.slice(0, -1), gesture: null };
    }),
  setKeep: (index, keep) => set((s) => ({ keep: { ...s.keep, [index]: keep }, waveTrack: null })),

  resetKeep: () => set((s) => (s.media ? { keep: defaultKeep(s.media) } : s)),
  setRotate: (degrees) => set({ rotate: ((degrees % 360) + 360) % 360 }),
  setTranscript: (transcript) => set({ transcript }),
  setSide: (side) => set({ side }),
  restoreCut: (c) =>
    set((s) => {
      if (!s.media) return s;
      const segments: Segment[] = c.segments.map((x) => ({ id: uid(), ...x }));
      const keep = Object.fromEntries(s.media.streams.map((x) => [x.index, c.keep.includes(x.index)]));
      return { segments, activeId: (segments[c.active] ?? segments[0]).id, keep, rotate: c.rotate ?? 0, transcript: unpackTranscript(c.transcript) ?? s.transcript, config: { ...s.config, container: c.container, cut_mode: c.cut_mode }, ...NO_HISTORY };
    }),

  mergeItems: [],
  addMergeItems: (items) => set((s) => editMerge(s, [...s.mergeItems, ...items])),
  updateMergeItem: (id, patch) =>
    set((s) => {
      const known = s.mergeKnown[id];
      if (!known) return s;
      const next = { ...known, ...patch };
      return { mergeKnown: { ...s.mergeKnown, [id]: next }, mergeItems: s.mergeItems.map((m) => (m.id === id ? next : m)) };
    }),
  removeMergeItem: (id) => set((s) => editMerge(s, s.mergeItems.filter((m) => m.id !== id))),
  moveMergeItem: (from, to) =>
    set((s) => {
      if (from === to || from < 0 || to < 0 || from >= s.mergeItems.length || to >= s.mergeItems.length) return s;
      const next = [...s.mergeItems];
      const [it] = next.splice(from, 1);
      next.splice(to, 0, it);
      return editMerge(s, next);
    }),
  clearMerge: () => set((s) => (s.mergeItems.length ? editMerge(s, []) : s)),
  mergeKnown: {},
  mergePast: [],
  mergeFuture: [],
  undoMerge: () =>
    set((s) => {
      const prev = s.mergePast[s.mergePast.length - 1];
      if (!prev) return s;
      return { mergeItems: prev.map((id) => s.mergeKnown[id]), mergePast: s.mergePast.slice(0, -1), mergeFuture: [...s.mergeFuture, s.mergeItems.map((m) => m.id)] };
    }),
  redoMerge: () =>
    set((s) => {
      const next = s.mergeFuture[s.mergeFuture.length - 1];
      if (!next) return s;
      return { mergeItems: next.map((id) => s.mergeKnown[id]), mergePast: [...s.mergePast, s.mergeItems.map((m) => m.id)], mergeFuture: s.mergeFuture.slice(0, -1) };
    }),
  loadMerge: (items, { method, convert, container, streams }) =>
    set((s) => ({
      ...(items.length || s.mergeItems.length ? editMerge(s, items) : {}),
      mergeMethod: method,
      mergeConvert: convert,
      config: { ...s.config, merge_container: container, merge_streams: streams },
    })),
  mergeMethod: "copy",
  mergeConvert: DEFAULT_CONVERT,
  setMergeMethod: (mergeMethod) => set({ mergeMethod }),
  setMergeConvert: (patch) => set((s) => ({ mergeConvert: { ...s.mergeConvert, ...patch } })),

  project: null,
  setProject: (project) => set({ project }),
  relink: null,
  setRelink: (relink) => set({ relink }),

  speech: null,
  speechAsk: null,
  setSpeech: (speech) => set({ speech }),
  setSpeechAsk: (speechAsk) => set({ speechAsk }),
  setCaptions: (patch) => set((s) => ({ config: { ...s.config, captions: { ...s.config.captions, ...patch } } })),

  running: null,
  progress: null,
  lastError: null,
  result: null,
  setResult: (result) => set({ result }),
  toast: null,
  setRunning: (running) => set({ running }),
  setProgress: (progress) => set({ progress }),
  setError: (lastError) => set({ lastError }),
  notify: (message, tone = "info", action) => set({ toast: { id: Date.now(), message, tone, action } }),
  closeToast: () => set({ toast: null }),
}));

/** Segments the current mode exports: Simple uses only the active one. */
export function exportSegments(s: Pick<State, "segments" | "activeId" | "config">): Segment[] {
  if (s.config.mode === "simple") {
    const seg = s.segments.find((x) => x.id === s.activeId) ?? s.segments[0];
    return seg ? [seg] : [];
  }
  return s.segments.filter((x) => x.enabled && x.end - x.start > EPS);
}

/** Exported segments that are cut at a keyframe, as far as that is known. */
export function useInexact(): string[] {
  return useStore(
    useShallow((s) => {
      const exact = cutsExactly(s.config);
      return exportSegments(s).flatMap((x, i) => (!exact || s.verdicts?.[i]?.reason ? [x.id] : []));
    }),
  );
}
