// Correcting captions: what an edit does to the list. Pure functions, tested in
// frontend/tests. The list is always sorted by start.

export interface Cue {
  id: string;
  /** Seconds. */
  start: number;
  end: number;
  text: string;
}

/** Shorter captions cannot be read or grabbed. */
export const SHORTEST = 0.2;
const NEW_LENGTH = 2;

const uid = () => crypto.randomUUID();
const round = (t: number) => Math.round(t * 1000) / 1000;
const sorted = (cues: Cue[]) => [...cues].sort((a, b) => a.start - b.start);

/** The caption that is shown at `t`, or -1. */
export function cueAt(cues: Cue[], t: number): number {
  let lo = 0;
  let hi = cues.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (cues[mid].start <= t) lo = mid + 1;
    else hi = mid;
  }
  // Of captions that overlap, an earlier one can still be on.
  for (let i = lo - 1; i >= 0 && i >= lo - 4; i--) if (t < cues[i].end) return i;
  return -1;
}

const replace = (cues: Cue[], i: number, patch: Partial<Cue>) => cues.map((c, k) => (k === i ? { ...c, ...patch } : c));

/** Moves the start. A caption before it that would overlap ends earlier. */
export function setStart(cues: Cue[], i: number, t: number): Cue[] {
  const before = cues[i - 1];
  const least = before ? before.start + SHORTEST : 0;
  const start = round(Math.min(Math.max(t, least), cues[i].end - SHORTEST));
  if (start < least) return cues;
  const next = replace(cues, i, { start });
  // One that overlapped already was meant to.
  return before && before.end > start && before.end <= cues[i].start ? replace(next, i - 1, { end: start }) : next;
}

/** Moves the end. A caption after it that would overlap starts later. */
export function setEnd(cues: Cue[], i: number, t: number, duration: number): Cue[] {
  const after = cues[i + 1];
  const most = after ? after.end - SHORTEST : duration;
  const end = round(Math.max(Math.min(t, most), cues[i].start + SHORTEST));
  if (end > Math.max(most, cues[i].end)) return cues;
  const next = replace(cues, i, { end });
  return after && after.start < end && after.start >= cues[i].end ? replace(next, i + 1, { start: end }) : next;
}

/** Moves a caption as a whole, up to its neighbours. */
export function moveCue(cues: Cue[], i: number, start: number, duration: number): Cue[] {
  const c = cues[i];
  const length = c.end - c.start;
  const from = Math.min(cues[i - 1]?.end ?? 0, c.start);
  const to = Math.max(cues[i + 1]?.start ?? duration, c.end);
  const at = round(Math.max(from, Math.min(start, to - length)));
  return replace(cues, i, { start: at, end: round(at + length) });
}

/** The place between two words that is nearest to `at`; `null` in a single word. */
function gap(text: string, at: number): number | null {
  let best: number | null = null;
  for (const m of text.matchAll(/\s+/g)) if (m.index > 0 && m.index + m[0].length < text.length && (best === null || Math.abs(m.index - at) < Math.abs(best - at))) best = m.index;
  return best;
}

/**
 * Makes two captions of one. `caret` is where the text was clicked; otherwise the
 * words are shared out by time. `time` is used if it lies within the caption.
 * Returns the same list if there is nothing to split.
 */
export function splitCue(cues: Cue[], i: number, time: number | null, caret: number | null): Cue[] {
  const { start, end, text } = cues[i];
  if (end - start < 2 * SHORTEST) return cues;
  const inside = time !== null && time >= start + SHORTEST && time <= end - SHORTEST ? time : null;
  const wanted = caret !== null && text.slice(0, caret).trim() && text.slice(caret).trim() ? caret : null;
  const place = wanted ?? gap(text, inside === null ? text.length / 2 : (text.length * (inside - start)) / (end - start));
  if (place === null) return cues;
  const share = start + ((end - start) * place) / text.length;
  const at = round(inside ?? Math.min(Math.max(share, start + SHORTEST), end - SHORTEST));
  const next = [...cues];
  next.splice(i, 1, { ...cues[i], end: at, text: text.slice(0, place).trim() }, { id: uid(), start: at, end, text: text.slice(place).trim() });
  return next;
}

/** Joins a caption with the one after it. */
export function joinNext(cues: Cue[], i: number): Cue[] {
  const [a, b] = [cues[i], cues[i + 1]];
  if (!a || !b) return cues;
  const next = [...cues];
  next.splice(i, 2, { ...a, end: Math.max(a.end, b.end), text: twoLines(`${a.text} ${b.text}`) });
  return next;
}

/** Breaks a text again, into two lines of about the same length. */
export function twoLines(text: string): string {
  const flat = text.replace(/\s+/g, " ").trim();
  if (flat.length <= 42) return flat;
  const place = gap(flat, flat.length / 2);
  return place === null ? flat : `${flat.slice(0, place)}\n${flat.slice(place + 1)}`;
}

/** An empty caption at `t`, as long as there is room. `null` if another one is there. */
export function addCue(cues: Cue[], t: number, duration: number): { cues: Cue[]; id: string } | null {
  const start = round(Math.max(0, Math.min(t, duration - SHORTEST)));
  if (cueAt(cues, start) >= 0) return null;
  const after = cues.find((c) => c.start > start);
  const end = round(Math.min(start + NEW_LENGTH, after?.start ?? duration));
  if (end - start < SHORTEST) return null;
  const id = uid();
  return { cues: sorted([...cues, { id, start, end, text: "" }]), id };
}

/** Moves all captions. What would end before the video begins stops at its start. */
export function shiftAll(cues: Cue[], by: number): Cue[] {
  const first = cues[0]?.start ?? 0;
  const real = Math.max(by, -first);
  return cues.map((c) => ({ ...c, start: round(c.start + real), end: round(c.end + real) }));
}

/** Replaces a text in all captions, whatever its case. Returns how often it was found. */
export function replaceText(cues: Cue[], find: string, by: string): { cues: Cue[]; count: number } {
  const wanted = find.trim();
  if (!wanted) return { cues, count: 0 };
  // A line break in a caption is as good as a space.
  const pattern = new RegExp(wanted.split(/\s+/).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("\\s+"), "giu");
  let count = 0;
  const next = cues.map((c) => {
    const text = c.text.replace(pattern, () => (count++, by));
    return text === c.text ? c : { ...c, text };
  });
  return { cues: count ? next : cues, count };
}

/** What a player shows: without the tags some .srt files have. */
export const plainText = (text: string) => text.replace(/<\/?(?:i|b|u|s|font|c|v)(?:[ .=][^<>]*)?>|\{\\[^}]*\}/gi, "");

/** Stored or received captions, checked field by field. */
export function parseCues(raw: unknown): Cue[] {
  if (!Array.isArray(raw)) return [];
  const time = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v) && v >= 0;
  return sorted(
    raw.flatMap((c): Cue[] => (c && typeof c === "object" && time(c.start) && time(c.end) && c.end > c.start && typeof c.text === "string" ? [{ id: uid(), start: round(c.start), end: round(c.end), text: c.text }] : [])),
  );
}

export const withoutIds = (cues: Cue[]) => cues.map(({ start, end, text }) => ({ start, end, text }));
