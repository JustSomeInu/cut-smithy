// What is kept of the workspace in sessions (per video) and project files, and
// how it is read back. Stored data is checked field by field: it may come from
// another version, or belong to a file that has changed.

import { packTranscript, unpackTranscript, type StoredTranscript, type Transcript } from "./transcript";
import type { AppConfig, ConvertSettings, CutMethod, CutMode, MediaInfo, MergeItem, MergeMethod, MergeStreams, Quality, Segment, Tab } from "./types";

type Raw = Record<string, unknown>;
const isObject = (v: unknown): v is Raw => !!v && typeof v === "object" && !Array.isArray(v);
const isTime = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v) && v >= 0;
const text = (v: unknown) => (typeof v === "string" && v ? v : undefined);
const quarter = (v: unknown) => ([90, 180, 270] as unknown[]).includes(v) ? (v as number) : undefined;
const MIN_LENGTH = 0.001;

/** The edits of one video. */
export interface CutState {
  duration: number;
  segments: Omit<Segment, "id">[];
  /** Position of the selected segment. */
  active: number;
  /** Stream indexes to keep. */
  keep: number[];
  container: string;
  cut_mode: CutMode;
  /** Left out when the picture is not turned. */
  rotate?: number;
  transcript?: StoredTranscript;
}

interface CutWorkspace {
  media: MediaInfo | null;
  segments: Segment[];
  activeId: string | null;
  keep: Record<number, boolean>;
  rotate: number;
  transcript: Transcript | null;
  config: AppConfig;
}

export function readCut(s: CutWorkspace): CutState | null {
  if (!s.media) return null;
  return {
    duration: s.media.duration,
    segments: s.segments.map(({ start, end, enabled, label }) => ({ start, end, enabled, ...(label ? { label } : {}) })),
    active: Math.max(0, s.segments.findIndex((x) => x.id === s.activeId)),
    keep: s.media.streams.filter((x) => s.keep[x.index]).map((x) => x.index),
    container: s.config.container,
    cut_mode: s.config.cut_mode,
    ...(s.rotate ? { rotate: s.rotate } : {}),
    ...(s.transcript ? { transcript: packTranscript(s.transcript) } : {}),
  };
}

/** Fit stored edits to the video that is open now; `null` when nothing is usable. */
export function parseCut(raw: unknown, media: MediaInfo): CutState | null {
  if (!isObject(raw) || !Array.isArray(raw.segments)) return null;
  const segments: CutState["segments"] = [];
  let active = 0;
  raw.segments.forEach((x: unknown, i) => {
    if (!isObject(x) || !isTime(x.start) || !isTime(x.end)) return;
    const end = Math.min(x.end, media.duration);
    if (end - x.start < MIN_LENGTH) return;
    if (i === raw.active) active = segments.length;
    const label = text(x.label);
    segments.push({ start: x.start, end, enabled: x.enabled !== false, ...(label ? { label } : {}) });
  });
  if (!segments.length) return null;
  const transcript = unpackTranscript(raw.transcript);
  const has = new Set(media.streams.map((s) => s.index));
  return {
    duration: isTime(raw.duration) ? raw.duration : media.duration,
    segments,
    active,
    keep: Array.isArray(raw.keep) ? raw.keep.filter((i): i is number => has.has(i as number)) : [...has],
    container: typeof raw.container === "string" ? raw.container : "",
    cut_mode: raw.cut_mode === "merge" ? "merge" : "separate",
    ...(quarter(raw.rotate) ? { rotate: quarter(raw.rotate) } : {}),
    ...(transcript ? { transcript: packTranscript(transcript) } : {}),
  };
}

type Clip = Pick<MergeItem, "range" | "key" | "label" | "openGop" | "rotate"> & { source: number };

/** Contents of a project file. `source` numbers point into `sources`. */
export interface Project {
  sources: { path: string }[];
  tab: "cut" | "merge";
  mode: AppConfig["mode"];
  output_dir: string | null;
  snap_keyframes: boolean;
  cut_method: CutMethod;
  cut: (CutState & { source: number }) | null;
  merge: { clips: Clip[]; method: MergeMethod; convert: ConvertSettings; container: string; streams: MergeStreams };
}

interface Workspace extends CutWorkspace {
  tab: Tab;
  mergeItems: MergeItem[];
  mergeMethod: MergeMethod;
  mergeConvert: ConvertSettings;
}

export function readProject(s: Workspace): Project {
  const paths: string[] = [];
  const source = (path: string) => {
    if (!paths.includes(path)) paths.push(path);
    return paths.indexOf(path);
  };
  const cut = readCut(s);
  const clips = s.mergeItems.map(({ path, range, key, label, openGop, rotate }) => ({ source: source(path), range, key, label, openGop, rotate }));
  return {
    cut: cut && s.media && { source: source(s.media.path), ...cut },
    merge: { clips, method: s.mergeMethod, convert: s.mergeConvert, container: s.config.merge_container, streams: s.config.merge_streams },
    sources: paths.map((path) => ({ path })),
    // Captions are not part of a project.
    tab: s.tab === "merge" ? "merge" : "cut",
    mode: s.config.mode,
    output_dir: s.config.output_dir,
    snap_keyframes: s.config.snap_keyframes,
    cut_method: s.config.cut_method,
  };
}

/** Tells whether two states of the workspace are the same project. */
export const projectKey = (p: Project) => JSON.stringify({ ...p, tab: undefined, mode: undefined, cut: p.cut && { ...p.cut, active: 0 } });

/** Checked project data; the cut state is checked later, against its video. */
export type StoredProject = Omit<Project, "cut" | "sources" | "output_dir"> & { output_dir?: string | null; cut: (Raw & { source: number }) | null };

export function parseProject(raw: unknown): StoredProject {
  const p = isObject(raw) ? raw : {};
  const count = Array.isArray(p.sources) ? p.sources.length : 0;
  const isSource = (v: unknown): v is number => Number.isInteger(v) && (v as number) >= 0 && (v as number) < count;
  const m = isObject(p.merge) ? p.merge : {};
  const convert = isObject(m.convert) ? m.convert : {};
  const size = isObject(convert.size) ? convert.size : {};
  const streams = isObject(m.streams) ? m.streams : {};
  const clips = (Array.isArray(m.clips) ? m.clips : []).flatMap((c: unknown): Clip[] => {
    if (!isObject(c) || !isSource(c.source)) return [];
    const r = isObject(c.range) ? c.range : null;
    const range = r && isTime(r.start) && isTime(r.end) && r.end > r.start ? { start: r.start, end: r.end } : undefined;
    if (r && !range) return [];
    return [{ source: c.source, range, key: isTime(c.key) ? c.key : undefined, label: text(c.label), openGop: c.openGop === true || undefined, rotate: quarter(c.rotate) }];
  });
  return {
    tab: p.tab === "merge" ? "merge" : "cut",
    mode: p.mode === "simple" ? "simple" : "advanced",
    // Left out when the folder does not exist here.
    output_dir: p.output_dir === null ? null : text(p.output_dir),
    snap_keyframes: p.snap_keyframes !== false,
    // Projects from before exact cuts existed were made with keyframes in mind.
    cut_method: p.cut_method === "exact" ? "exact" : "keyframes",
    cut: isObject(p.cut) && isSource(p.cut.source) ? { ...p.cut, source: p.cut.source } : null,
    merge: {
      clips,
      method: m.method === "convert" ? "convert" : "copy",
      convert: {
        size: isTime(size.width) && isTime(size.height) && size.width >= 16 && size.height >= 16 ? { width: size.width, height: size.height } : null,
        fps: isTime(convert.fps) && convert.fps >= 1 ? convert.fps : null,
        quality: (["high", "balanced", "small"] as Quality[]).find((q) => q === convert.quality) ?? "balanced",
      },
      container: typeof m.container === "string" ? m.container : "",
      streams: { video: streams.video !== false, audio: streams.audio !== false, subtitles: streams.subtitles !== false },
    },
  };
}
