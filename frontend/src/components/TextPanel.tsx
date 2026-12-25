import { memo, useDeferredValue, useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { ArrowDown, ArrowUp, Captions, RotateCcw, Search, Strikethrough, Undo2 } from "lucide-react";
import { t, tn } from "../lib/i18n";
import { exportSegments, useStore } from "../lib/store";
import { makeTranscript, removeText, restoreText } from "../lib/actions";
import { player } from "../lib/player";
import { formatDuration, mainAudio } from "../lib/format";
import { findWords, paragraphs, removedWords, sentenceAt, wordAt, type Span, type Transcript, type Word } from "../lib/transcript";
import { ModelChoice, ModelQuestion, SpokenLanguage } from "./CaptionOptions";
import { Section } from "./ui/Section";

const ICON = { size: 13, strokeWidth: 1.5 } as const;
const NONE: Span = [-1, -2];

/** The speech of the video as text; removing words cuts them out. */
export function TextPanel({ disabled }: { disabled: boolean }) {
  const transcript = useStore((s) => s.transcript);
  const [again, setAgain] = useState(false);
  // A new transcript takes the place of the old one only when it is there.
  useEffect(() => setAgain(false), [transcript]);
  if (!transcript || again) return <Start disabled={disabled} onBack={transcript ? () => setAgain(false) : undefined} />;
  return <Text key={transcript.end} transcript={transcript} disabled={disabled} onAgain={() => setAgain(true)} />;
}

function Start({ disabled, onBack }: { disabled: boolean; onBack?: () => void }) {
  const sound = useStore((s) => !!mainAudio(s.media));
  const speech = useStore((s) => s.speech);
  const asking = useStore((s) => !!s.speechAsk);
  const off = disabled || !sound || !speech || !!speech.problem;
  return (
    <Section title={t("Cut by text")}>
      <div className="flex flex-col gap-3">
        <p className="m-0 text-[12px] text-muted">
          {t("Turns the speech of this video into text. Words you remove from the text are cut out of the video. This happens on this computer; no sound leaves it.")}
        </p>
        <SpokenLanguage disabled={off} />
        <ModelChoice disabled={off} forText />
        <ModelQuestion forText />
        <button className="btn primary lg" onClick={makeTranscript} disabled={off || asking}>
          <Captions size={15} strokeWidth={1.5} /> {t("Write down the speech")}
        </button>
        {onBack && (
          <button className="btn ghost" onClick={onBack}>
            {t("Keep the text that is there")}
          </button>
        )}
        {!sound && <p className="m-0 text-[12px] text-warn">{t("There is no sound to turn into text")}</p>}
      </div>
    </Section>
  );
}

const clip = ([a, b]: Span, [from, to]: Span): Span => (b < from || a > to ? NONE : [Math.max(a, from), Math.min(b, to)]);

function Text({ transcript, disabled, onAgain }: { transcript: Transcript; disabled: boolean; onAgain: () => void }) {
  const { words } = transcript;
  const segments = useStore((s) => s.segments);
  const now = useStore((s) => wordAt(words, s.time + 0.02));
  const playing = useStore((s) => s.playing);
  // Whoever cuts words out wants one video, not one per piece.
  const files = useStore((s) => (s.config.cut_mode === "separate" ? exportSegments(s).length : 1));
  const setConfig = useStore((s) => s.setConfig);
  const box = useRef<HTMLDivElement>(null);
  /** Where the selection began, and the word that moves. */
  const [marked, setMarked] = useState<{ from: number; to: number } | null>(null);
  const press = useRef<{ from: number; moved: boolean } | null>(null);
  const [query, setQuery] = useState("");
  const wanted = useDeferredValue(query);
  const [hit, setHit] = useState(0);

  const removed = useMemo(() => removedWords(words, segments), [words, segments]);
  const parts = useMemo(() => paragraphs(words), [words]);
  const hits = useMemo(() => findWords(words, wanted), [words, wanted]);
  const gone = useMemo(() => removed.filter((r) => r).length, [removed]);

  const span: Span | null = marked && [Math.min(marked.from, marked.to), Math.max(marked.from, marked.to)];
  const inside = span ? removed.slice(span[0], span[1] + 1) : [];
  const canRemove = !disabled && inside.some((r) => !r);
  const canRestore = !disabled && inside.some((r) => r);

  const show = (i: number, smooth = false) => box.current?.querySelector(`[data-i="${i}"]`)?.scrollIntoView({ block: "nearest", behavior: smooth ? "smooth" : "auto" });
  useEffect(() => {
    if (playing && now >= 0) show(now, true);
  }, [now, playing]);

  const goTo = (n: number) => {
    if (!hits.length) return;
    const i = (n + hits.length) % hits.length;
    setHit(i);
    setMarked({ from: hits[i][0], to: hits[i][1] });
    player.seek(words[hits[i][0]].start);
    show(hits[i][0]);
  };
  // The first place is shown while the search is typed.
  useEffect(() => {
    if (hits.length) goTo(0);
    else if (wanted) setMarked(null);
  }, [hits]);

  const wordFrom = (target: Element | null) => {
    const i = target?.closest("[data-i]")?.getAttribute("data-i");
    return i == null ? null : Number(i);
  };
  const down = (e: PointerEvent) => {
    const i = wordFrom(e.target as Element);
    if (e.button !== 0) return;
    if (i === null) {
      if (!(e.target as Element).closest("button")) setMarked(null);
      return;
    }
    if (e.shiftKey && marked) return setMarked({ from: marked.from, to: i });
    press.current = { from: i, moved: false };
    setMarked({ from: i, to: i });
  };
  const move = (e: PointerEvent) => {
    if (!press.current || !(e.buttons & 1)) return;
    const i = wordFrom(document.elementFromPoint(e.clientX, e.clientY));
    if (i === null || (i === press.current.from && !press.current.moved)) return;
    press.current.moved = true;
    setMarked({ from: press.current.from, to: i });
  };
  const up = () => {
    if (press.current && !press.current.moved) player.seek(words[press.current.from].start);
    press.current = null;
  };
  const whole = (e: { target: EventTarget }) => {
    const i = wordFrom(e.target as Element);
    if (i === null) return;
    const [from, to] = sentenceAt(words, i);
    setMarked({ from, to });
  };

  /** Keys that mean something else for the timeline end here. */
  const key = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const at = marked?.to ?? Math.max(0, now);
    const step = (to: number) => {
      const i = Math.max(0, Math.min(words.length - 1, to));
      setMarked({ from: e.shiftKey && marked ? marked.from : i, to: i });
      if (!e.shiftKey) player.seek(words[i].start);
      show(i);
    };
    if (e.key === "ArrowLeft") step(at - 1);
    else if (e.key === "ArrowRight") step(at + 1);
    else if (e.key === "Escape") setMarked(null);
    else if (e.key === "Delete" || e.key === "Backspace") {
      if (span && canRemove) removeText(span);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <section className="panel flex min-h-0 flex-1 flex-col">
      <div className="flex flex-none items-center gap-1 border-b border-line p-3">
        <label className="relative min-w-0 flex-1">
          <Search size={13} strokeWidth={1.5} className="absolute top-1/2 left-2.5 -translate-y-1/2 text-dim" />
          <input
            className="input !pl-7"
            type="text"
            value={query}
            placeholder={t("Find words")}
            aria-label={t("Find words")}
            spellCheck={false}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") goTo(hit + (e.shiftKey ? -1 : 1));
              if (e.key === "Escape") setQuery("");
            }}
          />
        </label>
        {wanted.trim() && <span className="num px-1 text-[11px] text-muted">{hits.length ? `${hit + 1}/${hits.length}` : t("not found")}</span>}
        <button className="btn icon ghost" title={t("Previous place (Shift+Enter)")} disabled={hits.length < 2} onClick={() => goTo(hit - 1)}>
          <ArrowUp {...ICON} />
        </button>
        <button className="btn icon ghost" title={t("Next place (Enter)")} disabled={hits.length < 2} onClick={() => goTo(hit + 1)}>
          <ArrowDown {...ICON} />
        </button>
        <button className="btn icon ghost" title={t("Write down the speech again, with another language or model")} disabled={disabled} onClick={onAgain}>
          <RotateCcw {...ICON} />
        </button>
      </div>
      <div
        ref={box}
        className="transcript min-h-0 flex-1 overflow-y-auto px-3 py-2"
        tabIndex={0}
        role="group"
        aria-label={t("Text of the video")}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onDoubleClick={whole}
        onKeyDown={key}
      >
        {parts.map((p) => {
          const [a, b] = span ? clip(span, p) : NONE;
          return (
            <Paragraph
              key={p[0]}
              words={words}
              from={p[0]}
              to={p[1]}
              now={now >= p[0] && now <= p[1] ? now : -1}
              markedFrom={a}
              markedTo={b}
              removed={removed.slice(p[0], p[1] + 1).map(Number).join("")}
            />
          );
        })}
      </div>
      {gone > 0 && files > 1 && (
        <div className="flex flex-none items-center gap-2 border-t border-line px-3 py-2 text-[12px] text-warn">
          {t("The export makes {n} files.", { n: files })}
          <button className="btn ml-auto" disabled={disabled} onClick={() => setConfig({ cut_mode: "merge" })}>
            {t("Merge into one")}
          </button>
        </div>
      )}
      <div className="flex flex-none flex-wrap items-center gap-2 border-t border-line p-3">
        <button className="btn" disabled={!canRemove} onClick={() => span && removeText(span)} title={t("Cut the selected words out of the video (Del)")}>
          <Strikethrough {...ICON} /> {t("Remove")}
        </button>
        <button className="btn" disabled={!canRestore} onClick={() => span && restoreText(span)} title={t("Put the selected words back into the video")}>
          <Undo2 {...ICON} /> {t("Restore")}
        </button>
        <span className="ml-auto text-[11px] text-muted">
          {gone ? tn(gone, "1 word removed", "{n} words removed") : span && span[1] > span[0] ? formatDuration(words[span[1]].end - words[span[0]].start) : t("Click a word or drag over several")}
        </span>
      </div>
    </section>
  );
}

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

/** Only drawn again when something about its own words changes. */
const Paragraph = memo(function Paragraph(p: { words: Word[]; from: number; to: number; now: number; markedFrom: number; markedTo: number; removed: string }) {
  const { words, from, to } = p;
  return (
    <div className="flex gap-2 py-1.5">
      <button className="num h-[22px] w-10 flex-none text-left text-[11px] text-dim hover:text-accent" title={t("Go to this place")} onClick={() => player.seek(words[from].start)}>
        {clock(words[from].start)}
      </button>
      <p className="m-0 min-w-0 flex-1">
        {words.slice(from, to + 1).map((w, k) => {
          const i = from + k;
          const cls = ["word", p.removed[k] === "1" && "off", i === p.now && "now", i >= p.markedFrom && i <= p.markedTo && "marked"].filter(Boolean).join(" ");
          return (
            <span key={i} data-i={i} className={cls}>
              {k ? w.text : w.text.trimStart()}
            </span>
          );
        })}
      </p>
    </div>
  );
});
