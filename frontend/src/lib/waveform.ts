// Keeps the waveform of the open file up to date: which track to show, when to
// ask the backend for it, and when to stop.

import * as ipc from "./ipc";
import { useStore } from "./store";
import type { MediaInfo, WaveformChunk } from "./types";

const get = useStore.getState;

export const audioTracks = (m: MediaInfo | null) => m?.streams.filter((s) => s.kind === "audio") ?? [];

/** The track to show: the one picked, else the first that is kept, else the first (it is still what plays). */
export function waveformTrack(media: MediaInfo | null, keep: Record<number, boolean>, picked: number | null): number | null {
  const tracks = audioTracks(media);
  const track = tracks.find((s) => s.index === picked) ?? tracks.find((s) => keep[s.index]) ?? tracks[0];
  return track?.index ?? null;
}

const decode = (data: string) => Uint8Array.from(atob(data), (c) => c.charCodeAt(0));

// Starts high, so numbers stay unique if the page is reloaded.
let last = Date.now();
let current: { id: number; media: MediaInfo; stream: number } | null = null;

function onChunk(c: WaveformChunk) {
  const w = get().waveform;
  if (c.id !== current?.id || w?.status !== "loading") return;
  // The bytes are changed in place; the new object tells the timeline to redraw.
  const slots = w.slots.length === c.slots ? w.slots : new Uint8Array(c.slots);
  slots.set(decode(c.data), c.offset);
  get().setWaveform({ ...w, rate: c.rate, slots, done: c.done });
}

function start(media: MediaInfo, stream: number) {
  const id = ++last;
  current = { id, media, stream };
  get().setWaveform({ status: "loading", rate: 1, slots: new Uint8Array(0), done: 0 });
  const track = media.streams.find((s) => s.index === stream);
  ipc
    .scanWaveform({
      id,
      path: media.path,
      stream,
      start_time: media.start_time,
      duration: media.duration,
      channels: track?.channels ?? null,
      sample_rate: track?.sample_rate ?? null,
    })
    .then((r) => current?.id === id && get().setWaveform({ status: "ready", rate: r.rate, slots: decode(r.data), done: media.duration }))
    .catch(() => current?.id === id && get().setWaveform({ status: "failed", rate: 1, slots: new Uint8Array(0), done: 0 }));
}

function update() {
  const s = get();
  // Keyframes come first: both scans read the whole file, and cutting needs them more.
  const stream = s.config.waveform && !s.keyframesLoading ? waveformTrack(s.media, s.keep, s.waveTrack) : null;
  if (current && s.media === current.media && stream === current.stream) return;
  if (current) {
    ipc.cancelWaveform(current.id).catch(() => {});
    current = null;
    s.setWaveform(null);
  }
  if (s.media && stream !== null) start(s.media, stream);
}

/** Start following the store. Returns a function that stops it. */
export function watchWaveform(): () => void {
  const off = ipc.onWaveformChunk(onChunk);
  const stop = useStore.subscribe((s, p) => {
    if (s.media !== p.media || s.keep !== p.keep || s.waveTrack !== p.waveTrack || s.keyframesLoading !== p.keyframesLoading || s.config.waveform !== p.config.waveform) update();
  });
  return () => {
    stop();
    off.then((f) => f());
  };
}
