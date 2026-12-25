// Playback / editing commands shared by buttons and keyboard shortcuts.

import { player } from "./player";
import { useStore } from "./store";
import { mainVideo } from "./format";
import { nextKeyframe, prevKeyframe } from "./keyframes";

const get = useStore.getState;

export const fpsOf = () => mainVideo(get().media)?.fps ?? 25;

export function seek(t: number) {
  player.seek(t);
}

export function stepFrames(n: number) {
  player.pause();
  const fps = fpsOf();
  const frame = Math.round(get().time * fps) + n;
  // A hair past the frame boundary so the decoder lands on that frame.
  seek(Math.max(0, frame / fps + 0.0005));
}

export function stepSeconds(n: number) {
  seek(get().time + n);
}

export function stepKeyframe(dir: -1 | 1) {
  const { keyframes, time } = get();
  if (!keyframes?.length) return stepFrames(dir);
  player.pause();
  const t = dir < 0 ? prevKeyframe(keyframes, time, true) : nextKeyframe(keyframes, time);
  if (t !== null) seek(t);
}

export function markIn() {
  const err = get().setIn(get().time);
  if (err) get().notify(err);
}

export function markOut() {
  const err = get().setOut(get().time);
  if (err) get().notify(err);
}

export function splitAtPlayhead() {
  const err = get().split(get().time);
  if (err) get().notify(err);
}
