// Display helpers for times, sizes and stream summaries.

import { num, t as tr } from "./i18n";
import type { MediaInfo, MergeItem, StreamTrack } from "./types";

/** 3725.5 → "01:02:05.500"; drops hours when the media is shorter than one. */
export function formatTime(t: number, withHours = true): string {
  if (!Number.isFinite(t) || t < 0) t = 0;
  const ms = Math.round(t * 1000);
  const h = Math.floor(ms / 3_600_000);
  const m = Math.floor((ms % 3_600_000) / 60_000);
  const s = Math.floor((ms % 60_000) / 1000);
  const f = ms % 1000;
  const pad = (n: number, w = 2) => String(n).padStart(w, "0");
  const core = `${pad(m)}:${pad(s)}.${pad(f, 3)}`;
  return withHours || h > 0 ? `${pad(h)}:${core}` : core;
}

/** Short duration: "4.2s", "3m 05s", "1h 02m". */
export function formatDuration(t: number): string {
  if (!Number.isFinite(t) || t <= 0) return tr("{s}s", { s: 0 });
  if (t < 60) return tr("{s}s", { s: num(t.toFixed(t < 10 ? 1 : 0)) });
  const m = Math.floor(t / 60);
  if (m < 60) return tr("{m}m {s}s", { m, s: String(Math.floor(t % 60)).padStart(2, "0") });
  return tr("{h}h {m}m", { h: Math.floor(m / 60), m: String(m % 60).padStart(2, "0") });
}

/** Parse "hh:mm:ss.mmm", "mm:ss", or plain seconds. */
export function parseTime(text: string): number | null {
  const parts = text.trim().split(":");
  if (!parts.length || parts.length > 3) return null;
  let total = 0;
  for (const p of parts) {
    if (!/^\d+([.,]\d+)?$/.test(p.trim())) return null;
    total = total * 60 + Number(p.replace(",", "."));
  }
  return Number.isFinite(total) ? total : null;
}

export function formatBytes(n: number): string {
  if (!n) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(units.length - 1, Math.floor(Math.log(n) / Math.log(1024)));
  return `${num((n / 1024 ** i).toFixed(i === 0 ? 0 : 1))} ${units[i]}`;
}

export function formatMs(ms: number): string {
  return ms < 1000 ? `${ms} ms` : `${num((ms / 1000).toFixed(1))} s`;
}

export const basename = (p: string) => p.split(/[\\/]/).pop() ?? p;
export const dirname = (p: string) => {
  const i = Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
  return i > 0 ? p.slice(0, i) : p;
};
export const extname = (p: string) => {
  const b = basename(p);
  const i = b.lastIndexOf(".");
  return i > 0 ? b.slice(i + 1).toLowerCase() : "";
};

/** Length of a merge list entry. */
export const clipLength = (m: MergeItem) => (m.range ? m.range.end - m.range.start : (m.info?.duration ?? 0));

export const formatFps = (fps: number | null) => (fps ? `${num(Number(fps.toFixed(3)))} fps` : "");

export function streamSummary(s: StreamTrack): string {
  const bits: string[] = [s.codec];
  if (s.kind === "video") {
    if (s.width && s.height) bits.push(`${s.width}×${s.height}`);
    if (s.fps) bits.push(formatFps(s.fps));
    if (s.pix_fmt) bits.push(s.pix_fmt);
  } else if (s.kind === "audio") {
    if (s.channel_layout) bits.push(s.channel_layout);
    else if (s.channels) bits.push(`${s.channels}ch`);
    if (s.sample_rate) bits.push(`${num((s.sample_rate / 1000).toFixed(1))} kHz`);
  }
  if (s.bit_rate) bits.push(`${Math.round(s.bit_rate / 1000)} kb/s`);
  return bits.join(" · ");
}

/**
 * Where ffmpeg has to seek to render the frame on screen at `t`. ffmpeg returns
 * the first frame at or after the seek time, the player the last one at or
 * before it, so aim half a frame ahead of the current one.
 */
export const frameSeek = (t: number, fps: number | null) => (fps ? Math.max(0, (Math.floor(t * fps + 0.01) - 0.5) / fps) : t);

export const mainVideo = (m: MediaInfo | null) => m?.streams.find((s) => s.kind === "video" && !s.attached_pic) ?? null;
export const mainAudio = (m: MediaInfo | null) => m?.streams.find((s) => s.kind === "audio") ?? null;
