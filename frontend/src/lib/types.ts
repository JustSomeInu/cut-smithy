// Shapes shared with the Rust backend (serde snake_case) plus UI-only models.

export type Mode = "simple" | "advanced";
export type Tab = "cut" | "merge" | "captions";
/** What the backend is busy with: an export, an auto split scan, or writing down the speech. */
export type Job = Tab | "scan" | "listen";
/** Cut on the very frame, encoding a little, or copy from a keyframe. */
export type CutMethod = "exact" | "keyframes";
export type CutMode = "separate" | "merge";
export type StreamKind = "video" | "audio" | "subtitle" | "data" | "attachment";

export interface ApiError {
  message: string;
  code?: string;
  details?: string;
}

export interface StreamTrack {
  index: number;
  kind: StreamKind;
  codec: string;
  codec_long: string;
  profile: string | null;
  language: string | null;
  title: string | null;
  width: number | null;
  height: number | null;
  /** Clockwise rotation applied on playback. */
  rotation: number;
  /** Size on screen, after rotation and pixel aspect ratio. */
  display_width: number | null;
  display_height: number | null;
  fps: number | null;
  time_base: string | null;
  color_space: string | null;
  color_transfer: string | null;
  pix_fmt: string | null;
  channels: number | null;
  channel_layout: string | null;
  sample_rate: number | null;
  bit_rate: number | null;
  is_default: boolean;
  attached_pic: boolean;
  /** Frames a decoder holds back to show them in order; 0 without B-frames. */
  b_frames: number;
}

export interface MediaInfo {
  path: string;
  name: string;
  size: number;
  duration: number;
  start_time: number;
  format_name: string;
  format_long: string;
  bit_rate: number | null;
  streams: StreamTrack[];
}

export interface Segment {
  id: string;
  start: number;
  end: number;
  enabled: boolean;
  /** Added to the file name when segments are exported as separate files. */
  label?: string;
}

export interface MergeItem {
  id: string;
  path: string;
  info: MediaInfo | null;
  /** The part to use; without it, the whole file. */
  range?: TimeRange;
  /** Segment name, shown in the list. */
  label?: string;
  /** Keyframe a lossless copy of the range starts at, when known. */
  key?: number;
  /** Degrees the picture is turned clockwise, on top of `StreamTrack.rotation`. */
  rotate?: number;
  /** The file's keyframes cannot start a clip cleanly in the middle of a join. */
  openGop?: boolean;
  error?: string;
}

export interface ToolInfo {
  path: string;
  version: string;
  source: "custom" | "downloaded" | "bundled" | "system";
}

export interface ToolStatus {
  ffmpeg: ToolInfo | null;
  ffprobe: ToolInfo | null;
  download_supported: boolean;
  managed_dir: string;
}

export interface DownloadProgress {
  stage: "download" | "extract" | "done";
  file: string;
  received: number;
  total: number | null;
}

export interface ExportOptions {
  output_dir: string | null;
  /** Extension without dot; "" keeps the source container. */
  container: string;
  mode: CutMode;
}

export interface CutRequest {
  input: string;
  segments: { start: number; end: number; label: string | null; key: number | null }[];
  streams: number[];
  kinds: StreamKind[];
  /** The video stream, if it is kept. */
  video: Pick<StreamTrack, "codec" | "b_frames"> | null;
  output_dir: string | null;
  container: string | null;
  mode: CutMode;
  exact: boolean;
  /** Degrees to turn the picture clockwise. */
  rotate: number;
}

export interface ExactRequest {
  input: string;
  streams: number[];
  kinds: StreamKind[];
  segments: [number, number][];
  container: string;
}

/** Whether a segment can be cut exactly. */
export interface Verdict {
  /** Why not; `null` if it can. */
  reason: string | null;
  /** Seconds that are encoded again. */
  encoded: number;
}

export type Detector =
  | { kind: "scene"; threshold: number }
  | { kind: "black"; min_duration: number }
  | { kind: "silence"; level_db: number; min_duration: number };

export interface DetectRequest {
  input: string;
  stream: number;
  start_time: number;
  duration: number;
  detector: Detector;
}

/** Seconds; scene changes are points (`start === end`). */
export interface TimeRange {
  start: number;
  end: number;
}

export type MergeMethod = "copy" | "convert";
export type Quality = "high" | "balanced" | "small";

/** Choices for converting; `null` follows the first clip. */
export interface ConvertSettings {
  size: { width: number; height: number } | null;
  fps: number | null;
  quality: Quality;
}

export interface MergeRequest {
  clips: { path: string; range: [number, number] | null; key: number | null; duration: number; streams: StreamTrack[]; rotate: number }[];
  output_dir: string | null;
  container: string | null;
  video: boolean;
  audio: boolean;
  subtitles: boolean;
  convert: { width: number; height: number; fps: number; quality: Quality } | null;
  exact: boolean;
}

export interface Plan {
  steps: { label: string; output: string; duration: number; temporary: boolean }[];
  outputs: string[];
  temp_dir: string | null;
  commands: string[];
}

export interface JobProgress {
  step: number;
  steps: number;
  label: string;
  fraction: number;
  speed: string | null;
  /** The files are done and get their captions now. */
  captions: boolean;
}

export interface JobResult {
  outputs: string[];
  ms: number;
  warnings: string;
  /** Segments, counted from 0, that were cut at a keyframe after all, and why. */
  inexact: [number, string][];
  captions: CaptionOutcome | null;
}

export interface MergeStreams {
  video: boolean;
  audio: boolean;
  subtitles: boolean;
}

/** What happens after an export; only in Advanced mode. */
export interface WhenFinished {
  sound: boolean;
  open_folder: boolean;
  sleep: boolean;
}

export interface CaptionSettings {
  enabled: boolean;
  /** Two-letter code of the spoken language; `null` finds out. */
  language: string | null;
  model: string;
  /** This and the rest are only used in Advanced; Simple writes an .srt file. */
  translate: boolean;
  file: boolean;
  track: boolean;
}

export type CaptionRequest = Omit<CaptionSettings, "enabled">;

/** Asks for the speech of a video as text. */
export interface TranscriptRequest {
  input: string;
  stream: number;
  language: string | null;
  model: string;
}

export interface SpeechModel {
  id: string;
  name: string;
  /** Download size in bytes. */
  size: number;
  translates: boolean;
  installed: boolean;
}

export interface CaptionInfo {
  /** Why this computer cannot make captions. */
  problem: string | null;
  models: SpeechModel[];
  /** Code and English name. */
  languages: [string, string][];
}

/** How the captions of an export went. */
export interface CaptionOutcome {
  done: number;
  files: string[];
  /** The videos that have captions now, each with its .srt file if it got one. */
  made: [string, string | null][];
  cancelled: boolean;
  notes: { file: string; text: string; failed: boolean }[];
}

/** Another app of the suite that finished files can be sent to. */
export interface SendTarget {
  id: string;
  name: string;
}

export interface AppConfig {
  /** "auto" follows the system. */
  language: "auto" | "en" | "de";
  /** Ask GitHub at the start whether there is a newer version. */
  update_notice: boolean;
  mode: Mode;
  accent: string;
  output_dir: string | null;
  container: string;
  cut_mode: CutMode;
  /** Used in Advanced; Simple always cuts exactly. */
  cut_method: CutMethod;
  snap_keyframes: boolean;
  ffmpeg_dir: string | null;
  merge_streams: MergeStreams;
  merge_container: string;
  /** Bring back the segments of a video when it is opened again. */
  restore_sessions: boolean;
  /** Show the waveform on the timeline. */
  waveform: boolean;
  when_finished: WhenFinished;
  captions: CaptionSettings;
  /** Looks of captions drawn into the picture; used in Advanced. */
  caption_style: CaptionStyle;
  /** The view that was open last. */
  tab: Tab;
}

export interface WaveformRequest {
  /** Counts up; a cancel applies to all requests up to its number. */
  id: number;
  path: string;
  stream: number;
  start_time: number;
  duration: number;
  channels: number | null;
  sample_rate: number | null;
}

/** A piece of a waveform that is being made; `data` is base64. */
export interface WaveformChunk {
  id: number;
  rate: number;
  slots: number;
  offset: number;
  data: string;
  done: number;
}

export interface Waveform {
  status: "loading" | "ready" | "failed";
  /** Slots per second. */
  rate: number;
  /** Loudness per slot from the start of the file: 0 is no audio, 1 silence, 255 full scale. */
  slots: Uint8Array;
  /** Seconds that have been read. */
  done: number;
}

export interface StoredSession {
  data: unknown;
  /** The file was replaced or modified since. */
  changed: boolean;
}

export interface LoadedProject {
  data: unknown;
  /** Where each source was, and where it is now. */
  sources: { stored: string; found: string | null }[];
}

/** Where the captions of the Captions tab came from. */
export type CaptionOrigin = { kind: "file"; path: string } | { kind: "track"; index: number };

/** Captions as the backend reads and writes them. */
export interface CaptionList {
  /** Two-letter code, or "und". */
  language: string;
  cues: { start: number; end: number; text: string }[];
}

/** An .srt file, drawn into the picture, or a subtitle track. */
export type CaptionHow = "file" | "burn" | "track";

export interface CaptionStyle {
  size: "small" | "medium" | "large";
  top: boolean;
  /** On a dark box and not with an outline. */
  box: boolean;
}

export interface CaptionExport {
  input: string;
  captions: CaptionList;
  how: Exclude<CaptionHow, "file">;
  style: CaptionStyle;
  /** The track the captions came from; the new one takes its place. */
  track: number | null;
  output_dir: string | null;
}
