import { memo, useEffect, useRef, useState } from "react";
import { ArrowDownToLine, Merge, Play, Scissors, Trash2 } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { useCaptions } from "../lib/captionStore";
import { endHere, go, join, remove, setText, setTimes, split, startHere } from "../lib/captionActions";
import { cueAt, plainText, type Cue } from "../lib/cues";
import { formatTime } from "../lib/format";
import { player } from "../lib/player";
import { TimeInput } from "./ui/TimeInput";

const ICON = { size: 13, strokeWidth: 1.5 } as const;

export function CaptionList() {
  const cues = useCaptions((s) => s.cues);
  const activeId = useCaptions((s) => s.activeId);
  const now = useCaptions((s) => s.cues[cueAt(s.cues, s.time)]?.id ?? null);
  const playing = useCaptions((s) => s.playing);
  const box = useRef<HTMLDivElement>(null);

  const show = (id: string | null) => id && box.current?.querySelector(`[data-id="${id}"]`)?.scrollIntoView({ block: "nearest" });
  useEffect(() => void show(activeId), [activeId]);
  useEffect(() => {
    if (playing) show(now);
  }, [now, playing]);

  return (
    <div ref={box} className="min-h-0 flex-1 overflow-y-auto" role="list" aria-label={t("Captions")}>
      {cues.map((c, i) =>
        c.id === activeId ? <Editor key={c.id} cue={c} last={i === cues.length - 1} /> : <Row key={c.id} cue={c} now={c.id === now} />,
      )}
      {!cues.length && <p className="m-0 p-4 text-[12px] text-muted">{t("There are no captions yet. Move to where someone speaks and press New caption.")}</p>}
    </div>
  );
}

const Row = memo(function Row({ cue, now }: { cue: Cue; now: boolean }) {
  const text = plainText(cue.text).trim();
  return (
    <div role="listitem" data-id={cue.id}>
      <button
        className={`flex w-full gap-3 border-b border-l-2 border-b-line px-3 py-2 text-left hover:bg-raised ${now ? "border-l-accent bg-raised" : "border-l-transparent"}`}
        onClick={() => {
          player.pause();
          useCaptions.getState().select(cue.id);
          player.seek(cue.start);
        }}
      >
        <span className="num flex-none pt-0.5 text-[11px] text-dim">{formatTime(cue.start, false).slice(0, -2)}</span>
        <span className={`min-w-0 flex-1 text-[13px] break-words whitespace-pre-line ${text ? "" : "text-dim"}`}>{text || t("empty")}</span>
      </button>
    </div>
  );
});

/** The selected caption: its text, times and what can be done with it. */
function Editor({ cue, last }: { cue: Cue; last: boolean }) {
  const running = useStore((s) => !!s.running);
  const field = useRef<HTMLTextAreaElement>(null);
  /** Where the text was clicked; only that tells where to split. */
  const [caret, setCaret] = useState<number | null>(null);
  useEffect(() => {
    const el = field.current;
    el?.focus({ preventScroll: true });
    el?.setSelectionRange(el.value.length, el.value.length);
  }, []);

  return (
    <div role="listitem" data-id={cue.id} className="flex flex-col gap-2 border-b border-l-2 border-b-line border-l-accent bg-raised p-3">
      <textarea
        ref={field}
        className="input min-h-[52px] resize-none !py-1.5 !font-sans !text-[13px] leading-5"
        rows={Math.max(2, cue.text.split("\n").length)}
        value={cue.text}
        disabled={running}
        lang=""
        aria-label={t("Text of the caption")}
        title={t("Ctrl/⌘+Enter goes to the next caption")}
        onChange={(e) => {
          setCaret(null);
          setText(cue.id, e.target.value);
        }}
        onClick={(e) => setCaret(e.currentTarget.selectionStart)}
        onKeyDown={(e) => {
          if (e.key === "Escape") e.currentTarget.blur();
          else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) go(e.shiftKey ? -1 : 1);
          else return;
          e.preventDefault();
        }}
      />
      <div className="grid grid-cols-2 gap-2">
        {(["start", "end"] as const).map((which) => (
          <div key={which}>
            <span className="field-label !mb-1">{which === "start" ? t("Start") : t("End")}</span>
            <div className="flex gap-1">
              <TimeInput value={cue[which]} disabled={running} onCommit={(time) => time !== cue[which] && setTimes(which, time)} />
              <button
                className="btn icon flex-none"
                disabled={running}
                onClick={which === "start" ? startHere : endHere}
                title={which === "start" ? t("Start at the playhead (I)") : t("End at the playhead (O)")}
                aria-label={which === "start" ? t("Start at the playhead (I)") : t("End at the playhead (O)")}
              >
                <ArrowDownToLine {...ICON} />
              </button>
            </div>
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-1">
        <button className="btn icon" onClick={() => (player.seek(cue.start), player.toggle())} title={t("Play from this caption")} aria-label={t("Play from this caption")}>
          <Play {...ICON} />
        </button>
        <button className="btn" disabled={running} onClick={() => split(caret)} title={t("Make two captions of it, where the text was clicked")}>
          <Scissors {...ICON} /> {t("Split")}
        </button>
        <button className="btn" disabled={running || last} onClick={join} title={t("Join it with the next caption")}>
          <Merge {...ICON} /> {t("Join")}
        </button>
        <button className="btn icon ghost ml-auto" disabled={running} onClick={remove} title={t("Delete this caption (Del)")} aria-label={t("Delete this caption (Del)")}>
          <Trash2 {...ICON} />
        </button>
      </div>
    </div>
  );
}
