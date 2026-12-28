import assert from "node:assert/strict";
import { test } from "node:test";
import { addCue, cueAt, joinNext, moveCue, parseCues, plainText, replaceText, setEnd, setStart, shiftAll, splitCue, twoLines, type Cue } from "../src/lib/cues.ts";

const cue = (start: number, end: number, text = "text"): Cue => ({ id: `${start}`, start, end, text });
const list = () => [cue(1, 2, "one"), cue(2.5, 4, "two words"), cue(4, 6, "three")];
const times = (cues: Cue[]) => cues.map((c) => [c.start, c.end]);

test("finds the caption at a time", () => {
  assert.deepEqual([0.5, 1, 1.99, 2, 3, 4, 6].map((t) => cueAt(list(), t)), [-1, 0, 0, -1, 1, 2, -1]);
  assert.equal(cueAt([cue(0, 10), cue(2, 3)], 5), 0);
});

test("moving an edge pushes the neighbour and never turns a caption around", () => {
  assert.deepEqual(times(setStart(list(), 1, 1.6)), [[1, 1.6], [1.6, 4], [4, 6]]);
  assert.deepEqual(times(setStart(list(), 1, 0)), [[1, 1.2], [1.2, 4], [4, 6]]);
  assert.deepEqual(times(setStart(list(), 1, 9)), [[1, 2], [3.8, 4], [4, 6]]);
  assert.deepEqual(times(setEnd(list(), 1, 5, 10)), [[1, 2], [2.5, 5], [5, 6]]);
  assert.deepEqual(times(setEnd(list(), 1, 99, 10)), [[1, 2], [2.5, 5.8], [5.8, 6]]);
  assert.deepEqual(times(setEnd(list(), 2, 99, 10)), [[1, 2], [2.5, 4], [4, 10]]);
  assert.deepEqual(times(setEnd(list(), 0, 0, 10))[0], [1, 1.2]);
  assert.deepEqual(times(setStart(list(), 0, -3))[0], [0, 2]);
});

test("a caption moves up to its neighbours", () => {
  assert.deepEqual(times(moveCue(list(), 1, 2.2, 10))[1], [2.2, 3.7]);
  assert.deepEqual(times(moveCue(list(), 1, 0, 10))[1], [2, 3.5]);
  assert.deepEqual(times(moveCue(list(), 1, 8, 10))[1], [2.5, 4]);
  assert.deepEqual(times(moveCue(list(), 2, 20, 10))[2], [8, 10]);
});

test("splits at the click, at the time, or in the middle", () => {
  const one = [cue(0, 4, "one two three four")];
  const parts = (time: number | null, caret: number | null) => splitCue(one, 0, time, caret).map((c) => [c.start, c.end, c.text]);
  assert.deepEqual(parts(1, 13), [[0, 1, "one two three"], [1, 4, "four"]]);
  assert.deepEqual(parts(1, null), [[0, 1, "one"], [1, 4, "two three four"]]);
  assert.deepEqual(parts(null, null), [[0, 1.556, "one two"], [1.556, 4, "three four"]]);
  assert.deepEqual(parts(9, 0), parts(null, null), "a click at the edge and a time elsewhere count for nothing");
  const word = [cue(0, 4, "word")];
  assert.equal(splitCue(word, 0, 2, null), word);
  const ids = splitCue(one, 0, 1, null).map((c) => c.id);
  assert.notEqual(ids[0], ids[1]);
});

test("joins with the next one", () => {
  const joined = joinNext(list(), 0);
  assert.deepEqual([joined.length, joined[0].start, joined[0].end, joined[0].text], [2, 1, 4, "one two words"]);
  const last = list();
  assert.equal(joinNext(last, 2), last);
  assert.equal(twoLines("This caption is far too long to be read on just one line"), "This caption is far too long\nto be read on just one line");
});

test("adds where there is room", () => {
  assert.deepEqual(times(addCue(list(), 2, 10)!.cues)[1], [2, 2.5]);
  assert.deepEqual(times(addCue(list(), 7, 10)!.cues)[3], [7, 9]);
  assert.equal(addCue(list(), 1.5, 10), null);
  assert.equal(addCue(list(), 2.4, 10), null, "too short");
});

test("shifts all, but not before the start", () => {
  assert.deepEqual(times(shiftAll(list(), 0.5))[0], [1.5, 2.5]);
  assert.deepEqual(times(shiftAll(list(), -3)), [[0, 1], [1.5, 3], [3, 5]]);
});

test("replaces a word everywhere", () => {
  const cues = [cue(0, 1, "Hallo herr\nMeyer (alt)"), cue(1, 2, "HERR MEYER und $1")];
  const done = replaceText(cues, "Herr Meyer", "Frau $& Maier");
  assert.equal(done.count, 2);
  assert.deepEqual(done.cues.map((c) => c.text), ["Hallo Frau $& Maier (alt)", "Frau $& Maier und $1"]);
  assert.equal(replaceText(cues, "(alt)", "").count, 1);
  assert.equal(replaceText(cues, " ", "x").cues, cues);
});

test("checks what it reads and hides tags", () => {
  assert.equal(plainText("<i>a</i> <font color=red>b</font> 1 < 2 {\\an8}c <v Anna>d"), "a b 1 < 2 c d");
  assert.deepEqual(times(parseCues([{ start: 3, end: 4, text: "b" }, { start: 0, end: 1, text: "a" }, { start: 2, end: 1, text: "" }, null, { start: "0" }])), [[0, 1], [3, 4]]);
  assert.deepEqual(parseCues("x"), []);
});
