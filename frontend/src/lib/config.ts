import type { AppConfig } from "./types";
import { DEFAULT_ACCENT, normalizeHex } from "./accent";

export const DEFAULT_CONFIG: AppConfig = {
  mode: "simple",
  language: "auto",
  update_notice: true,
  accent: DEFAULT_ACCENT,
  output_dir: null,
  container: "",
  cut_mode: "separate",
  cut_method: "exact",
  snap_keyframes: true,
  ffmpeg_dir: null,
  merge_streams: { video: true, audio: true, subtitles: true },
  merge_container: "",
  restore_sessions: true,
  waveform: true,
  when_finished: { sound: false, open_folder: false, sleep: false },
  captions: { enabled: false, language: null, model: "small", translate: false, file: true, track: false },
  caption_style: { size: "medium", top: false, box: false },
  tab: "cut",
};

export const cutsExactly = (c: Pick<AppConfig, "mode" | "cut_method">) => c.mode === "simple" || c.cut_method === "exact";

/** Whether In points move to keyframes. Exact cuts have no use for that. */
export const snaps = (c: AppConfig) => c.snap_keyframes && !cutsExactly(c);

/** Take over the stored on/off values that `to` knows. */
function switches<T extends object>(from: unknown, to: T) {
  if (!from || typeof from !== "object") return;
  for (const k of Object.keys(to) as (keyof T)[]) {
    const v = (from as T)[k];
    if (typeof v === "boolean") to[k] = v;
  }
}

/** Load a stored config over the defaults, field by field. */
export function mergeConfig(stored: Record<string, unknown>): AppConfig {
  const c: AppConfig = { ...DEFAULT_CONFIG, merge_streams: { ...DEFAULT_CONFIG.merge_streams }, captions: { ...DEFAULT_CONFIG.captions }, when_finished: { ...DEFAULT_CONFIG.when_finished }, caption_style: { ...DEFAULT_CONFIG.caption_style } };
  if (stored.mode === "simple" || stored.mode === "advanced") c.mode = stored.mode;
  if (stored.language === "en" || stored.language === "de") c.language = stored.language;
  if (typeof stored.update_notice === "boolean") c.update_notice = stored.update_notice;
  if (typeof stored.accent === "string") c.accent = normalizeHex(stored.accent) ?? DEFAULT_ACCENT;
  if (typeof stored.output_dir === "string" && stored.output_dir) c.output_dir = stored.output_dir;
  if (typeof stored.container === "string") c.container = stored.container;
  if (typeof stored.merge_container === "string") c.merge_container = stored.merge_container;
  if (stored.cut_mode === "separate" || stored.cut_mode === "merge") c.cut_mode = stored.cut_mode;
  // Exact cuts came later: who used Advanced before keeps what they had.
  if (stored.cut_method === "exact" || stored.cut_method === "keyframes") c.cut_method = stored.cut_method;
  else if (stored.mode === "advanced") c.cut_method = "keyframes";
  if (typeof stored.snap_keyframes === "boolean") c.snap_keyframes = stored.snap_keyframes;
  if (typeof stored.ffmpeg_dir === "string" && stored.ffmpeg_dir) c.ffmpeg_dir = stored.ffmpeg_dir;
  if (typeof stored.restore_sessions === "boolean") c.restore_sessions = stored.restore_sessions;
  if (typeof stored.waveform === "boolean") c.waveform = stored.waveform;
  if (stored.tab === "cut" || stored.tab === "merge") c.tab = stored.tab;
  switches(stored.merge_streams, c.merge_streams);
  switches(stored.when_finished, c.when_finished);
  switches(stored.captions, c.captions);
  switches(stored.caption_style, c.caption_style);
  const size = (stored.caption_style as { size?: unknown } | undefined)?.size;
  if (size === "small" || size === "large") c.caption_style.size = size;
  const captions = (stored.captions ?? {}) as Record<string, unknown>;
  if (typeof captions.language === "string") c.captions.language = captions.language;
  if (typeof captions.model === "string") c.captions.model = captions.model;
  if (!c.captions.file && !c.captions.track) c.captions.file = true;
  return c;
}
