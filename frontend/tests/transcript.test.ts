import assert from "node:assert/strict";
import { test } from "node:test";
import { findWords, packTranscript, paragraphs, removeTime, removedWords, restoreTime, sentenceAt, spanTime, unpackTranscript, wordAt, type Transcript } from "../src/lib/transcript.ts";

// Ten words of 0.8 s, one per second, cut in the middle of each gap.
const text = "Hello there. This is, um, a test of cutting. Bye now";
const words = text.split(" ").map((w, i) => ({ text: ` ${w}`, start: i + 0.1, end: i + 0.9, cut: i }));
const t: Transcript = { language: "en", words, end: words.length };
const DURATION = 12;

type Seg = { id: string; start: number; end: number; enabled: boolean; label?: string };
const seg = (id: string, start: number, end: number, more: Partial<Seg> = {}): Seg => ({ id, start, end, enabled: true, ...more });
const whole = [seg("a", 0, DURATION, { label: "Intro" })];
const times = (s: Seg[]) => s.map((x) => [x.start, x.end]);
const off = (s: Seg[]) => removedWords(words, s).flatMap((r, i) => (r ? [i] : []));
const remove = (s: Seg[], from: number, to: number) => removeTime(s, spanTime(t, [from, to]));
const restore = (s: Seg[], from: number, to: number) => restoreTime(s, spanTime(t, [from, to]));

test("removing words cuts in the pauses around them", () => {
  assert.deepEqual(spanTime(t, [4, 4]), { start: 4, end: 5 });
  const cut = remove(whole, 4, 4);
  assert.deepEqual(times(cut), [[0, 4], [5, 12]]);
  assert.deepEqual(off(cut), [4]);
  assert.equal(cut[0].id, "a");
  assert.equal(cut[0].label, "Intro");
  assert.notEqual(cut[1].id, "a");
  assert.equal(cut[1].label, undefined);
  assert.deepEqual(times(whole), [[0, 12]], "the segments before are untouched, for undo");
});

test("the first and the last word", () => {
  assert.deepEqual(times(remove(whole, 0, 0)), [[1, 12]]);
  assert.deepEqual(times(remove(whole, 10, 10)), [[0, 10], [11, 12]]);
  assert.deepEqual(times(remove(whole, 0, 10)), [[11, 12]], "what follows the speech stays");
  assert.deepEqual(times(remove([seg("a", 0, 11)], 0, 10)), [], "nothing is left");
});

test("neighbouring removals meet without a rest in between", () => {
  const cut = remove(remove(whole, 3, 3), 4, 4);
  assert.deepEqual(times(cut), [[0, 3], [5, 12]]);
  assert.deepEqual(times(cut), times(remove(whole, 3, 4)));
  assert.deepEqual(times(remove(cut, 2, 5)), [[0, 2], [6, 12]], "over a gap that is there");
  assert.deepEqual(times(remove(cut, 3, 4)), times(cut), "again changes nothing");
});

test("all exported segments are cut, others stay", () => {
  const list = [seg("a", 0, 4.5), seg("b", 4.5, 6), seg("c", 3, 7, { enabled: false }), seg("d", 8, 9)];
  const cut = remove(list, 4, 5);
  assert.deepEqual(times(cut), [[0, 4], [3, 7], [8, 9]]);
  assert.equal(cut[1], list[2]);
  assert.equal(cut[2], list[3]);
  assert.deepEqual(off(cut), [4, 5, 6, 7, 9, 10], "a segment that is turned off keeps nothing");
});

test("slivers do not stay behind", () => {
  assert.deepEqual(times(remove([seg("a", 3.98, 8)], 4, 4)), [[5, 8]]);
  assert.deepEqual(times(remove([seg("a", 3, 5.02)], 4, 4)), [[3, 4]]);
});

test("restoring is the way back", () => {
  const cut = remove(whole, 3, 5);
  const back = restore(cut, 3, 5);
  assert.deepEqual(back, whole);
  assert.deepEqual(times(restore(cut, 4, 4)), [[0, 3], [4, 5], [6, 12]], "a word from the middle stands alone");
  assert.deepEqual(times(restore(cut, 3, 3)), [[0, 4], [6, 12]]);
  assert.deepEqual(times(restore(cut, 5, 5)), [[0, 3], [5, 12]]);
  assert.deepEqual(times(restore(restore(restore(cut, 4, 4), 3, 3), 5, 5)), [[0, 12]]);
  assert.deepEqual(restore(whole, 2, 6), whole, "nothing was missing");
});

test("restoring over several gaps, and where nothing is left", () => {
  const cut = remove(remove(remove(whole, 1, 1), 4, 5), 8, 8);
  assert.equal(cut.length, 4);
  assert.deepEqual(times(restore(cut, 0, 10)), [[0, 12]]);
  assert.deepEqual(times(restore([], 2, 3)), [[2, 4]]);
  assert.deepEqual(times(restore([seg("x", 0, 12, { enabled: false })], 2, 3)), [[0, 12], [2, 4]]);
});

test("segments in another order are not joined", () => {
  const list = [seg("late", 5, 12), seg("early", 0, 4)];
  const back = restore(list, 4, 4);
  assert.deepEqual(times(back), [[5, 12], [0, 5]]);
  assert.deepEqual(back.map((s) => s.id), ["late", "early"]);
});

test("random edits agree with a plain list of what is kept", () => {
  let seed = 7;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  for (let round = 0; round < 300; round++) {
    let segments: Seg[] = [...whole];
    const kept = words.map(() => true);
    for (let step = 0; step < 12; step++) {
      const from = random(words.length);
      const to = Math.min(words.length - 1, from + random(4));
      const add = random(3) === 0;
      segments = add ? restore(segments, from, to) : remove(segments, from, to);
      for (let i = from; i <= to; i++) kept[i] = add;
      assert.deepEqual(removedWords(words, segments).map((r) => !r), kept);
      for (const s of segments) assert.ok(s.end - s.start >= 0.05 && s.start >= 0 && s.end <= DURATION);
      const sorted = times(segments).sort((a, b) => a[0] - b[0]);
      assert.ok(sorted.every((s, i) => !i || s[0] > sorted[i - 1][1]), "no overlaps, no segments that only touch");
      assert.equal(new Set(segments.map((s) => s.id)).size, segments.length);
    }
  }
});

test("finding words", () => {
  assert.deepEqual(findWords(words, "UM"), [[4, 4]]);
  assert.deepEqual(findWords(words, " this   is um"), [[2, 4]]);
  assert.deepEqual(findWords(words, "is"), [[2, 2], [3, 3]], "parts of words too");
  assert.deepEqual(findWords(words, "now"), [[10, 10]]);
  assert.deepEqual(findWords(words, "?!"), []);
  assert.deepEqual(findWords(words, "missing"), []);
  assert.deepEqual(findWords([], "a"), []);
  const german = [{ text: " Größe,", start: 0, end: 1, cut: 0 }, { text: " Straßen", start: 1, end: 2, cut: 1 }];
  assert.deepEqual(findWords(german, "größe str"), [[0, 1]]);
  const chinese = [..."你好世界"].map((c, i) => ({ text: c, start: i, end: i + 1, cut: i }));
  assert.deepEqual(findWords(chinese, "好世"), [[1, 2]]);
});

test("sentences, paragraphs and the word that is spoken", () => {
  assert.deepEqual(sentenceAt(words, 4), [2, 8]);
  assert.deepEqual(sentenceAt(words, 0), [0, 1]);
  assert.deepEqual(sentenceAt(words, 10), [9, 10]);
  assert.equal(wordAt(words, 0), -1);
  assert.equal(wordAt(words, 3.95), 3);
  assert.equal(wordAt(words, 99), 10);
  assert.deepEqual(paragraphs([]), []);
  assert.deepEqual(paragraphs(words), [[0, 10]]);
  const long = Array.from({ length: 300 }, (_, i) => ({ text: i % 10 === 9 ? " end." : " word", start: i, end: i + 1, cut: i }));
  const parts = paragraphs(long);
  assert.equal(parts[0][1], 39);
  assert.ok(parts.every(([a, b], i) => b >= a && a === (i ? parts[i - 1][1] + 1 : 0)) && parts[parts.length - 1][1] === 299);
});

test("a transcript survives being stored", () => {
  assert.deepEqual(unpackTranscript(JSON.parse(JSON.stringify(packTranscript(t)))), t);
  assert.equal(packTranscript(t), packTranscript(t), "packed once");
  assert.deepEqual(unpackTranscript({ words: "1 2 0.5| a|b\nx\n3 1 0.2| c\n4 5| d\n5 6 7| ", end: "x" }), {
    language: "",
    words: [{ text: " a|b", start: 1, end: 2, cut: 0.5 }, { text: " c", start: 3, end: 3, cut: 0.5 }],
    end: 3,
  });
  for (const bad of [null, 1, {}, { words: "" }, { words: 3 }, []]) assert.equal(unpackTranscript(bad), null);
});
