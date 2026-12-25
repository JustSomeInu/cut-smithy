// Turns detected scene changes, black sections and silence into segments.
// Pure functions: `snap` moves a time to where a stream copy can start (or
// returns it unchanged when snapping is off).

import type { TimeRange } from "./types";

type Snap = (t: number) => number;
const EPS = 0.001;

/** Points that divide `duration` into `parts` equal lengths. */
export function equalPoints(duration: number, parts: number): number[] {
  return Array.from({ length: Math.max(0, parts - 1) }, (_, i) => ((i + 1) * duration) / parts);
}

/** Split the whole file at `points`, skipping any that would leave a piece shorter than `minLength`. */
export function splitAt(points: number[], duration: number, minLength: number, snap: Snap): TimeRange[] {
  const min = Math.max(EPS, minLength);
  const out: TimeRange[] = [];
  let start = 0;
  for (const p of points.map(snap).sort((a, b) => a - b)) {
    if (p - start < min || duration - p < min) continue;
    out.push({ start, end: p });
    start = p;
  }
  out.push({ start, end: duration });
  return out;
}

/**
 * Keep what lies between the `gaps`. Pieces shorter than `minLength` are
 * dropped. When snapping pulls an In point back to or before the previous
 * piece, that gap holds no keyframe to resume from, so the two are joined
 * instead of repeating footage.
 */
export function keepBetween(gaps: TimeRange[], duration: number, minLength: number, snap: Snap): TimeRange[] {
  const pieces: TimeRange[] = [];
  let pos = 0;
  for (const g of [...gaps, { start: duration, end: duration }]) {
    if (g.start - pos >= Math.max(EPS, minLength)) pieces.push({ start: pos, end: g.start });
    pos = Math.max(pos, g.end);
  }
  const out: TimeRange[] = [];
  for (const p of pieces) {
    const start = snap(p.start);
    const prev = out[out.length - 1];
    if (prev && start <= prev.end + EPS) prev.end = p.end;
    else out.push({ start, end: p.end });
  }
  return out;
}
