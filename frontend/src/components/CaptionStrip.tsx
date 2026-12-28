import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Redo2, Undo2, ZoomIn, ZoomOut } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { useCaptions } from "../lib/captionStore";
import { moveCue, plainText, setEnd, setStart } from "../lib/cues";
import { formatTime } from "../lib/format";
import { player } from "../lib/player";

const RULER = 22;
const LANE = 46;
/** Pixels for a second. */
const ZOOMS = [12, 30, 60, 120, 240];
const TICKS = [10, 5, 2, 1, 0.5];

type Drag = { kind: "scrub" } | { kind: "start" | "end" | "move"; id: string; grab: number; gesture: string; moved: boolean };

/** The captions on a timeline, to move them and their edges with the mouse. */
export function CaptionStrip({ duration }: { duration: number }) {
  const cues = useCaptions((s) => s.cues);
  const activeId = useCaptions((s) => s.activeId);
  const time = useCaptions((s) => s.time);
  const playing = useCaptions((s) => s.playing);
  const canUndo = useCaptions((s) => s.past.length > 0);
  const canRedo = useCaptions((s) => s.future.length > 0);
  const running = useStore((s) => !!s.running);
  const scroller = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState(2);
  const [view, setView] = useState({ left: 0, width: 800 });
  const drag = useRef<Drag | null>(null);
  const pps = ZOOMS[zoom];
  const x = time * pps;

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const measure = () => setView({ left: el.scrollLeft, width: el.clientWidth });
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    measure();
    return () => watch.disconnect();
  }, []);

  // The playhead stays in view, except while something is dragged.
  useEffect(() => {
    const el = scroller.current;
    if (!el || drag.current) return;
    if (x < el.scrollLeft + 24 || x > el.scrollLeft + el.clientWidth - 24) el.scrollLeft = Math.max(0, x - (playing ? 60 : el.clientWidth / 3));
  }, [x, playing]);

  const timeAt = (clientX: number) => {
    const el = scroller.current;
    if (!el) return 0;
    return Math.max(0, Math.min(duration, (clientX - el.getBoundingClientRect().left + el.scrollLeft) / pps));
  };

  const down = (e: React.PointerEvent, d: Drag) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    player.pause();
    if (d.kind === "scrub") player.seek(timeAt(e.clientX));
    else useCaptions.getState().select(d.id);
    if (d.kind === "scrub" || !running) drag.current = d;
  };
  const move = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const at = timeAt(e.clientX);
    if (d.kind === "scrub") return player.seek(at);
    const { cues, edit } = useCaptions.getState();
    const i = cues.findIndex((c) => c.id === d.id);
    if (i < 0) return;
    const wanted = at - d.grab;
    const old = d.kind === "end" ? cues[i].end : cues[i].start;
    // A click is not a move.
    if (!d.moved && Math.abs(wanted - old) * pps < 3) return;
    d.moved = true;
    const next = d.kind === "start" ? setStart(cues, i, wanted) : d.kind === "end" ? setEnd(cues, i, wanted, duration) : moveCue(cues, i, wanted, duration);
    edit(next, d.id, d.gesture);
    player.seek(d.kind === "end" ? next[i].end - 0.01 : next[i].start);
  };
  const up = (e: React.PointerEvent) => {
    const d = drag.current;
    drag.current = null;
    if (d && d.kind === "move" && !d.moved) player.seek(timeAt(e.clientX));
  };
  const handlers = { onPointerMove: move, onPointerUp: up, onPointerCancel: up };

  const from = (view.left - 200) / pps;
  const to = (view.left + view.width + 200) / pps;
  const step = TICKS[zoom];
  const ticks: number[] = [];
  for (let k = Math.max(0, Math.floor(from / step)); k * step <= Math.min(to, duration); k++) ticks.push(k * step);

  return (
    <div className="panel flex-none overflow-hidden">
      <div className="flex items-center gap-1 border-b border-line px-3 py-1.5">
        <span className="field-label mb-0">{t("Timing")}</span>
        <span className="head-note ml-2 truncate">{t("Drag a caption or its edges")}</span>
        <button className="btn icon ghost ml-auto" onClick={() => useCaptions.getState().undo()} disabled={!canUndo || running} title={t("Undo (Ctrl/⌘+Z)")}>
          <Undo2 size={14} strokeWidth={1.5} />
        </button>
        <button className="btn icon ghost" onClick={() => useCaptions.getState().redo()} disabled={!canRedo || running} title={t("Redo (Ctrl/⌘+Shift+Z)")}>
          <Redo2 size={14} strokeWidth={1.5} />
        </button>
        <span className="mx-1 h-5 w-px bg-line" />
        <button className="btn icon ghost" onClick={() => setZoom(zoom - 1)} disabled={zoom === 0} title={t("Zoom out")}>
          <ZoomOut size={14} strokeWidth={1.5} />
        </button>
        <button className="btn icon ghost" onClick={() => setZoom(zoom + 1)} disabled={zoom === ZOOMS.length - 1} title={t("Zoom in")}>
          <ZoomIn size={14} strokeWidth={1.5} />
        </button>
      </div>
      <div ref={scroller} className="relative overflow-x-auto overflow-y-hidden" onScroll={(e) => setView({ left: e.currentTarget.scrollLeft, width: e.currentTarget.clientWidth })}>
        <div className="relative cursor-text bg-bg" style={{ width: Math.max(duration * pps, view.width), height: RULER + LANE }} onPointerDown={(e) => down(e, { kind: "scrub" })} {...handlers}>
          <div className="absolute inset-x-0 top-0 border-b border-line bg-panel" style={{ height: RULER }}>
            {ticks.map((s) => (
              <div key={s} className="absolute top-0 h-full border-l border-line-strong" style={{ left: s * pps }}>
                <span className="num absolute top-[4px] left-1 text-[11px] whitespace-nowrap text-dim">{formatTime(s, duration >= 3600).replace(/\.000$/, "").replace(/(\.\d)00$/, "$1")}</span>
              </div>
            ))}
          </div>
          {cues.map((c) => {
            if (c.end < from || c.start > to) return null;
            const active = c.id === activeId;
            const press = (kind: "start" | "end" | "move") => (e: React.PointerEvent) =>
              down(e, { kind, id: c.id, grab: timeAt(e.clientX) - (kind === "end" ? c.end : c.start), gesture: crypto.randomUUID(), moved: false });
            return (
              <div
                key={c.id}
                className={`absolute cursor-grab overflow-hidden rounded-xs border ${active ? "z-10 border-accent" : "border-line-strong"}`}
                style={{ left: c.start * pps, width: Math.max(4, (c.end - c.start) * pps), top: RULER + 5, height: LANE - 10, background: active ? "var(--accent-muted)" : "var(--color-raised)" }}
                onPointerDown={press("move")}
                {...handlers}
                title={plainText(c.text)}
              >
                <div className="pointer-events-none line-clamp-2 px-2 text-[11px] leading-[17px] text-text">{plainText(c.text)}</div>
                <div className={`absolute inset-y-0 left-0 w-[7px] cursor-ew-resize ${active ? "border-l-[3px] border-accent" : ""}`} onPointerDown={press("start")} {...handlers} />
                <div className={`absolute inset-y-0 right-0 w-[7px] cursor-ew-resize ${active ? "border-r-[3px] border-accent" : ""}`} onPointerDown={press("end")} {...handlers} />
              </div>
            );
          })}
          <div className="pointer-events-none absolute inset-y-0 z-20 w-px bg-text" style={{ left: x }} />
        </div>
      </div>
    </div>
  );
}
