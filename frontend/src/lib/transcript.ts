// Cutting by text: which part of the video belongs to a word, and what removing or
// restoring words does to the segments. Pure functions, tested in frontend/tests.

import type { Segment, TimeRange } from "./types";

export interface Word {
  /** Includes the space before it, if there is one. */
  text: string;
  start: number;
  end: number;
  /** Where to cut between the word before and this one. */
  cut: number;
}

export interface Transcript {
  language: string;
  words: Word[];
  /** Where to cut after the last word. */
  end: number;
}

/** First and last word, both included. */
export type Span = readonly [number, number];

/** Shorter leftovers of a segment are nobody's intention. */
const LEAST = 0.05;

/** The part of the video that goes when these words are removed. */
export function spanTime(t: Transcript, [from, to]: Span): TimeRange {
  const start = t.words[from].cut;
  return { start, end: Math.max(start, to + 1 < t.words.length ? t.words[to + 1].cut : t.end) };
}

/** Take a part of the video out of every segment that is exported. */
export function removeTime(segments: Segment[], { start, end }: TimeRange): Segment[] {
  return segments.flatMap((s) => {
    if (!s.enabled || s.end <= start || s.start >= end) return [s];
    const left = { ...s, end: Math.min(s.end, start) };
    const right = { ...s, start: Math.max(s.start, end) };
    const parts = [left, right].filter((p) => p.end - p.start >= LEAST);
    // Only one of two parts can go on under the old id and name.
    return parts.map((p, i) => (i ? { id: crypto.randomUUID(), start: p.start, end: p.end, enabled: true } : p));
  });
}

/** Put a part of the video back in, where it is missing. */
export function restoreTime(segments: Segment[], { start, end }: TimeRange): Segment[] {
  let missing: TimeRange[] = [{ start, end }];
  for (const s of segments.filter((s) => s.enabled))
    missing = missing.flatMap((m) =>
      s.end <= m.start || s.start >= m.end
        ? [m]
        : [
            { start: m.start, end: s.start },
            { start: s.end, end: m.end },
          ].filter((p) => p.end - p.start > 0.001),
    );
  return missing.reduce(fill, segments);
}

/** Close a gap: by its neighbours if they reach it, otherwise by a new segment. */
function fill(segments: Segment[], gap: TimeRange): Segment[] {
  const near = (a: number, b: number) => Math.abs(a - b) < LEAST;
  const left = segments.findIndex((s) => s.enabled && near(s.end, gap.start));
  const right = segments.findIndex((s, i) => i !== left && s.enabled && near(s.start, gap.end));
  const next = [...segments];
  if (left >= 0) {
    // Segments that were put into another order stay apart.
    const join = right === left + 1;
    next[left] = { ...next[left], end: join ? next[right].end : gap.end };
    if (join) next.splice(right, 1);
  } else if (right >= 0) {
    next[right] = { ...next[right], start: gap.start };
  } else {
    const at = next.findIndex((s) => s.start > gap.start);
    next.splice(at < 0 ? next.length : at, 0, { id: crypto.randomUUID(), ...gap, enabled: true });
  }
  return next;
}

/** For each word, whether the export leaves it out. */
export function removedWords(words: Word[], segments: Segment[]): boolean[] {
  const kept = segments.filter((s) => s.enabled).map(({ start, end }) => ({ start, end }));
  kept.sort((a, b) => a.start - b.start);
  const parts: TimeRange[] = [];
  for (const k of kept) {
    const last = parts[parts.length - 1];
    if (last && k.start <= last.end) last.end = Math.max(last.end, k.end);
    else parts.push(k);
  }
  return words.map((w) => {
    const middle = (w.start + Math.max(w.start, w.end)) / 2;
    const p = parts[lastAtOrBefore(parts, middle)];
    return !p || middle >= p.end;
  });
}

/** Position of the last item that starts at or before `time`; -1 if none does. */
function lastAtOrBefore(items: { start: number }[], time: number): number {
  let lo = 0;
  let hi = items.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (items[mid].start <= time) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

/** The word that is spoken at `time`, or was last; -1 before the first. */
export const wordAt = (words: Word[], time: number) => lastAtOrBefore(words, time);

const ENDS = /[.!?…。！？]["'”“»«)]*$/;

/** The sentence around a word. */
export function sentenceAt(words: Word[], i: number): Span {
  let from = i;
  let to = i;
  while (from > 0 && !ENDS.test(words[from - 1].text)) from--;
  while (to < words.length - 1 && !ENDS.test(words[to].text)) to++;
  return [from, to];
}

/** Paragraphs for reading: they end at a pause, or after a while with a sentence. */
export function paragraphs(words: Word[]): Span[] {
  const PAUSE = 1.5;
  const out: Span[] = [];
  let from = 0;
  words.forEach((w, i) => {
    const next = words[i + 1];
    const long = i - from + 1;
    const ended = ENDS.test(w.text);
    if (!next || (ended && (long >= 40 || next.start - w.end >= PAUSE)) || (next.start - w.end >= PAUSE && long >= 8) || long >= 120) {
      out.push([from, i]);
      from = i + 1;
    }
  });
  return out;
}

const plain = (s: string) => s.toLocaleLowerCase().replace(/[^\p{L}\p{N}\s]/gu, "");

/** Where the words of `query` are spoken, whatever their case and punctuation. */
export function findWords(words: Word[], query: string): Span[] {
  const wanted = plain(query).trim().replace(/\s+/g, " ");
  if (!wanted) return [];
  let all = "";
  const starts: number[] = [];
  words.forEach((w) => {
    if (all && /^\s/.test(w.text)) all += " ";
    starts.push(all.length);
    all += plain(w.text).trim().replace(/\s+/g, " ");
  });
  const wordOf = (at: number) => {
    let i = starts.length - 1;
    while (i > 0 && starts[i] > at) i--;
    return i;
  };
  const out: Span[] = [];
  for (let at = all.indexOf(wanted); at >= 0; at = all.indexOf(wanted, at + wanted.length)) {
    const span: Span = [wordOf(at), wordOf(at + wanted.length - 1)];
    // Two hits in one word are one place.
    if (out[out.length - 1]?.[1] !== span[1]) out.push(span);
  }
  return out;
}

// ------------------------------------------------------------------ storing

/** As it is kept in sessions and projects: a line per word, which is small and quick to compare. */
export interface StoredTranscript {
  language: string;
  end: number;
  words: string;
}

const packed = new WeakMap<Transcript, StoredTranscript>();

export function packTranscript(t: Transcript): StoredTranscript {
  let p = packed.get(t);
  if (!p) {
    const n = (v: number) => String(Math.round(v * 100) / 100);
    p = { language: t.language, end: t.end, words: t.words.map((w) => `${n(w.start)} ${n(w.end)} ${n(w.cut)}|${w.text.replace(/\n/g, " ")}`).join("\n") };
    packed.set(t, p);
  }
  return p;
}

/** Stored data may be damaged: `null` unless there is something to show. */
export function unpackTranscript(raw: unknown): Transcript | null {
  if (!raw || typeof raw !== "object") return null;
  const { language, end, words } = raw as Record<string, unknown>;
  if (typeof words !== "string") return null;
  let cut = 0;
  const list = words.split("\n").flatMap((line): Word[] => {
    const at = line.indexOf("|");
    const [a, b, c, ...more] = line.slice(0, Math.max(0, at)).split(" ").map(Number);
    const text = line.slice(at + 1);
    if (more.length || ![a, b, c].every((v) => Number.isFinite(v) && v >= 0) || !text.trim()) return [];
    cut = Math.max(cut, c);
    return [{ text, start: a, end: Math.max(a, b), cut }];
  });
  if (!list.length) return null;
  const last = Math.max(cut, list[list.length - 1].end);
  return { language: typeof language === "string" ? language : "", words: list, end: typeof end === "number" && end >= cut ? end : last };
}
