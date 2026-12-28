// Typed wrappers over Tauri IPC: one function per #[tauri::command].

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { tb } from "./i18n";
import type { Transcript } from "./transcript";
import type {
  ApiError,
  CaptionExport,
  CaptionInfo,
  CaptionList,
  CaptionOrigin,
  CaptionRequest,
  CutRequest,
  DetectRequest,
  DownloadProgress,
  ExactRequest,
  JobProgress,
  JobResult,
  LoadedProject,
  MediaInfo,
  MergeRequest,
  SendTarget,
  WhenFinished,
  Plan,
  StoredSession,
  TimeRange,
  ToolStatus,
  TranscriptRequest,
  Verdict,
  WaveformChunk,
  WaveformRequest,
} from "./types";

export const isTauri = () => "__TAURI_INTERNALS__" in window;

export function toApiError(e: unknown): ApiError {
  if (typeof e === "string") return { message: e };
  if (e && typeof e === "object" && "message" in e) {
    const o = e as Partial<ApiError>;
    return { message: String(o.message), code: o.code, details: o.details };
  }
  return { message: String(e) };
}

export const errorMessage = (e: unknown) => tb(toApiError(e).message);
export const isCancelled = (e: unknown) => toApiError(e).code === "cancelled";

/** The address for the player. Linux needs its own, see stream.rs. */
export const mediaSrc = async (path: string) => (await invoke<string | null>("stream_url", { path })) ?? convertFileSrc(path);

export const toolsStatus = (refresh = false) => invoke<ToolStatus>("tools_status", { refresh });
export const downloadTools = () => invoke<ToolStatus>("download_tools");
export const probeMedia = (path: string) => invoke<MediaInfo>("probe_media", { path });
export const scanKeyframes = (path: string) => invoke<number[]>("scan_keyframes", { path });
export const scanWaveform = (request: WaveformRequest) => invoke<{ rate: number; data: string }>("scan_waveform", { request });
export const cancelWaveform = (id: number) => invoke<void>("cancel_waveform", { id });
export const openGop = (path: string, codec: string, time: number) => invoke<boolean>("open_gop", { path, codec, time });
export const grabFrame = (path: string, time: number, height: number) =>
  invoke<string>("grab_frame", { path, time, height });
export const saveFrame = (path: string, stream: number, seek: number, time: number, outputDir: string | null, rotate: number) =>
  invoke<string>("save_frame", { path, stream, seek, time, outputDir, rotate });
export const exactCheck = (request: ExactRequest) => invoke<Verdict[]>("exact_check", { request });
export const planCut = (request: CutRequest) => invoke<Plan>("plan_cut", { request });
export const planMerge = (request: MergeRequest) => invoke<Plan>("plan_merge", { request });
export const runCut = (request: CutRequest, finish: WhenFinished | null, captions: CaptionRequest | null) =>
  invoke<JobResult>("run_cut", { request, finish, captions });
export const runMerge = (request: MergeRequest, finish: WhenFinished | null, captions: CaptionRequest | null) =>
  invoke<JobResult>("run_merge", { request, finish, captions });
export const detectSplits = (request: DetectRequest) => invoke<TimeRange[]>("detect_splits", { request });
export const transcribe = (request: TranscriptRequest) => invoke<Transcript>("transcribe", { request });
export const findCaptions = (path: string) => invoke<(CaptionList & { origin: CaptionOrigin }) | null>("find_captions", { path });
export const readCaptions = (path: string) => invoke<CaptionList["cues"]>("read_captions", { path });
export const makeCaptions = (path: string, request: CaptionRequest) => invoke<CaptionList>("make_captions", { path, request });
export const saveCaptions = (video: string, target: string | null, captions: CaptionList) => invoke<string>("save_captions", { video, target, captions });
export const runCaptions = (request: CaptionExport, finish: WhenFinished | null) => invoke<JobResult>("run_captions", { request, finish });
export const loadCaptionDraft = (path: string) => invoke<unknown>("load_caption_draft", { path });
export const saveCaptionDraft = (path: string, data: unknown) => invoke<void>("save_caption_draft", { path, data });
export const cancelJob = () => invoke<boolean>("cancel_job");
export const getConfig = () => invoke<Record<string, unknown>>("get_config");
export const putConfig = (config: unknown) => invoke<void>("put_config", { config });
export const loadSession = (path: string) => invoke<StoredSession | null>("load_session", { path });
export const saveSession = (path: string, data: unknown) => invoke<void>("save_session", { path, data });
export const clearSessions = () => invoke<number>("clear_sessions");
export const saveProject = (path: string, data: unknown) => invoke<string>("save_project", { path, data });
export const loadProject = (path: string) => invoke<LoadedProject>("load_project", { path });
export const findNear = (near: string, missing: string[]) => invoke<(string | null)[]>("find_near", { near, missing });
export const openPath = (path: string) => invoke<void>("open_path", { path });
export const captionInfo = () => invoke<CaptionInfo>("caption_info");
export const downloadModel = (id: string) => invoke<boolean>("download_model", { id });
export const cancelModelDownload = () => invoke<void>("cancel_model_download");
export const takeOpened = () => invoke<string[]>("take_opened");
export const cancelSleep = () => invoke<void>("cancel_sleep");
export const sendTargets = (files: string[]) => invoke<SendTarget[]>("send_targets", { files });
export const sendTo = (target: string, files: string[]) => invoke<void>("send_to", { target, files });
export const errorReport = (request: { message: string; details?: string; context: [string, string][]; files: string[] }) =>
  invoke<string>("error_report", { request });
export const revealPath = (path: string) => invoke<void>("reveal_path", { path });

export const onJobProgress = (cb: (e: JobProgress) => void): Promise<UnlistenFn> =>
  listen<JobProgress>("job://progress", (e) => cb(e.payload));

export const onWaveformChunk = (cb: (e: WaveformChunk) => void): Promise<UnlistenFn> =>
  listen<WaveformChunk>("waveform://chunk", (e) => cb(e.payload));

export const onDownloadProgress = (cb: (e: DownloadProgress) => void): Promise<UnlistenFn> =>
  listen<DownloadProgress>("tools://download", (e) => cb(e.payload));

export const onOpened = (cb: () => void): Promise<UnlistenFn> => listen("app://opened", cb);
export const onFinishSound = (cb: () => void): Promise<UnlistenFn> => listen("finish://sound", cb);
/** Seconds until the computer sleeps; `null` when it no longer will. */
export const onSleep = (cb: (left: number | null) => void): Promise<UnlistenFn> => listen<number | null>("finish://sleep", (e) => cb(e.payload));
export const onSleepFailed = (cb: (message: string) => void): Promise<UnlistenFn> => listen<string>("finish://failed", (e) => cb(e.payload));
export const onModelProgress = (cb: (id: string, bytes: number) => void): Promise<UnlistenFn> =>
  listen<[string, number]>("captions://model", (e) => cb(...e.payload));

export const newerVersion = () => invoke<string | null>("newer_version");
export const openDownloadPage = () => invoke<void>("open_download_page");
