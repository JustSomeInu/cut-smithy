// Keyframe lookups over a sorted list of times (binary search).

/** Index of the last keyframe <= t, or -1. */
function floorIndex(kf: number[], t: number): number {
  let lo = 0;
  let hi = kf.length - 1;
  let best = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (kf[mid] <= t + 1e-6) {
      best = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  return best;
}

export function prevKeyframe(kf: number[], t: number, strict = false): number | null {
  const i = floorIndex(kf, strict ? t - 1e-3 : t);
  return i >= 0 ? kf[i] : null;
}

export function nextKeyframe(kf: number[], t: number): number | null {
  const i = floorIndex(kf, t + 1e-3) + 1;
  return i < kf.length ? kf[i] : null;
}

/** Whether `t` sits on a keyframe (within half a frame). */
export function onKeyframe(kf: number[], t: number, fps: number | null): boolean {
  const tol = fps ? 0.5 / fps : 0.02;
  const p = prevKeyframe(kf, t + tol);
  return p !== null && Math.abs(p - t) <= tol;
}

/** Keyframe a stream copy from `t` starts at, for the backend; `null` when unknown. */
export const copyKey = (kf: number[] | null, t: number): number | null => (kf?.length ? prevKeyframe(kf, t) : null);

/** Stream copy begins at the keyframe at or before the cut start. */
export function effectiveStart(kf: number[], t: number): number {
  return prevKeyframe(kf, t) ?? 0;
}
