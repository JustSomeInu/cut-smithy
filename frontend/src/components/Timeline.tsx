import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AudioLines, Loader2, Maximize2, Redo2, TriangleAlert, Undo2, ZoomIn, ZoomOut } from "lucide-react";
import { num, t, tn } from "../lib/i18n";

import { snaps } from "../lib/config";
import { useInexact, useStore } from "../lib/store";
import { player } from "../lib/player";
import { formatTime, mainVideo } from "../lib/format";
import { onKeyframe, prevKeyframe } from "../lib/keyframes";
import { audioTracks, waveformTrack } from "../lib/waveform";
import type { Segment, StreamTrack } from "../lib/types";
import { WaveformLane } from "./WaveformLane";

const RULER = 22;
const LANE = 54;
const KEYS = 16;
const WAVE = 40;
const MIN_LEN = 0.05;
const MAX_ZOOM = 400;
const TICK_STEPS = [0.04, 0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];

type Drag = { kind: "scrub" } | { kind: "start" | "end"; id: string; gesture: string };

function Playhead({ pps, scroller }: { pps: number; scroller: React.RefObject<HTMLDivElement | null> }) {
  const time = useStore((s) => s.time);
  const playing = useStore((s) => s.playing);
  const x = time * pps;
  // Keep the playhead in view while playing.
  useEffect(() => {
    const el = scroller.current;
    if (!el || !playing) return;
    if (x < el.scrollLeft || x > el.scrollLeft + el.clientWidth - 24) el.scrollLeft = Math.max(0, x - 40);
  }, [x, playing, scroller]);
  return (
    <div className="pointer-events-none absolute top-0 bottom-0 z-20" style={{ left: x }}>
      <div className="absolute top-0 -left-[5px] h-0 w-0 border-x-[5px] border-t-[7px] border-x-transparent border-t-text" />
      <div className="absolute top-0 bottom-0 left-0 w-px bg-text" />
    </div>
  );
}

function KeyframeCanvas({ keyframes, top, pps, scrollLeft, width }: { keyframes: number[]; top: number; pps: number; scrollLeft: number; width: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = Math.max(1, Math.round(width * dpr));
    c.height = Math.round(KEYS * dpr);
    const ctx = c.getContext("2d");
    if (!ctx) return;
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, width, KEYS);
    const color = getComputedStyle(document.documentElement).getPropertyValue("--accent-primary").trim() || "#ff9330";
    ctx.fillStyle = color;
    const t0 = scrollLeft / pps;
    const t1 = (scrollLeft + width) / pps;
    // Binary search the first visible keyframe.
    let lo = 0;
    let hi = keyframes.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (keyframes[mid] < t0) lo = mid + 1;
      else hi = mid;
    }
    const dense = keyframes.length > 1 && (keyframes[keyframes.length - 1] / keyframes.length) * pps < 3;
    ctx.globalAlpha = dense ? 0.45 : 0.9;
    for (let i = lo; i < keyframes.length && keyframes[i] <= t1; i++) {
      const x = Math.round(keyframes[i] * pps - scrollLeft);
      ctx.fillRect(x, 3, 1, KEYS - 6);
      if (!dense) ctx.fillRect(x - 1, 3, 3, 2);
    }
  }, [keyframes, pps, scrollLeft, width]);
  return <canvas ref={ref} className="pointer-events-none absolute" style={{ left: scrollLeft, top, width, height: KEYS }} />;
}

const trackName = (s: StreamTrack) => [`#${s.index}`, s.language?.toUpperCase(), s.title].filter(Boolean).join(" ");

export function Timeline({ single = false }: { single?: boolean }) {
  const media = useStore((s) => s.media);
  const allSegments = useStore((s) => s.segments);
  const activeId = useStore((s) => s.activeId);
  const keyframes = useStore((s) => s.keyframes);
  const keyframesLoading = useStore((s) => s.keyframesLoading);
  const snapOn = useStore((s) => snaps(s.config));
  const running = useStore((s) => s.running);
  const waveOn = useStore((s) => s.config.waveform);
  const track = useStore((s) => waveformTrack(s.media, s.keep, s.waveTrack));
  const canUndo = useStore((s) => s.past.length > 0);
  const canRedo = useStore((s) => s.future.length > 0);
  const tracks = audioTracks(media);
  const showWave = waveOn && tracks.length > 0;
  // Simple mode cuts on any frame, so keyframes would only raise questions.
  const keysHeight = single ? 0 : KEYS;
  const keysTop = RULER + LANE + (showWave ? WAVE : 0);
  const inexact = useInexact();
  const duration = Math.max(media?.duration ?? 0, 0.001);
  const fps = mainVideo(media)?.fps ?? null;

  const scroller = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(800);
  const [zoom, setZoom] = useState(1);
  const [scrollLeft, setScrollLeft] = useState(0);
  const drag = useRef<Drag | null>(null);
  const pendingAnchor = useRef<{ t: number; px: number } | null>(null);

  const segments = useMemo(() => {
    if (!single) return allSegments;
    const seg = allSegments.find((s) => s.id === activeId) ?? allSegments[0];
    return seg ? [seg] : [];
  }, [single, allSegments, activeId]);

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  useEffect(() => setZoom(1), [media?.path]);

  const inner = width * zoom;
  const pps = inner / duration;

  // After a zoom, keep the anchored time under the same screen position.
  useLayoutEffect(() => {
    const a = pendingAnchor.current;
    const el = scroller.current;
    if (!a || !el) return;
    pendingAnchor.current = null;
    el.scrollLeft = Math.max(0, a.t * pps - a.px);
    setScrollLeft(el.scrollLeft);
  }, [pps]);

  const zoomTo = useCallback(
    (z: number, anchorPx?: number) => {
      const el = scroller.current;
      if (!el) return;
      const next = Math.min(MAX_ZOOM, Math.max(1, z));
      const px = anchorPx ?? Math.min(el.clientWidth, Math.max(0, useStore.getState().time * pps - el.scrollLeft));
      pendingAnchor.current = { t: (el.scrollLeft + px) / pps, px };
      setZoom(next);
    },
    [pps],
  );

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      e.preventDefault();
      const rect = el.getBoundingClientRect();
      zoomTo(zoom * Math.exp(-e.deltaY * 0.01), e.clientX - rect.left);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [zoom, zoomTo]);

  const ticks = useMemo(() => {
    const step = TICK_STEPS.find((s) => s * pps >= 90) ?? 3600;
    const t0 = Math.max(0, Math.floor(scrollLeft / pps / step) * step);
    const t1 = Math.min(duration, (scrollLeft + width) / pps + step);
    const out: number[] = [];
    for (let t = t0; t <= t1 && out.length < 400; t += step) out.push(t);
    return { step, out };
  }, [pps, scrollLeft, width, duration]);

  const timeAt = (clientX: number) => {
    const el = scroller.current;
    if (!el) return 0;
    const rect = el.getBoundingClientRect();
    return Math.max(0, Math.min(duration, (clientX - rect.left + el.scrollLeft) / pps));
  };

  const onPointerDown = (e: React.PointerEvent, d: Drag) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    drag.current = d;
    player.pause();
    if (d.kind !== "scrub") useStore.getState().selectSegment(d.id);
    onPointerMove(e);
  };

  const onPointerMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const t = timeAt(e.clientX);
    if (d.kind === "scrub") return player.seek(t);
    const st = useStore.getState();
    const seg = st.segments.find((s) => s.id === d.id);
    if (!seg) return;
    if (d.kind === "start") {
      let start = Math.min(t, seg.end - MIN_LEN);
      if (snapOn && keyframes?.length) start = prevKeyframe(keyframes, start) ?? start;
      st.updateSegment(seg.id, { start }, d.gesture);
      player.seek(start);
    } else {
      const end = Math.max(t, seg.start + MIN_LEN);
      st.updateSegment(seg.id, { end }, d.gesture);
      player.seek(end);
    }
  };

  const onPointerUp = () => {
    drag.current = null;
  };

  if (!media) return null;

  const renderSegment = (seg: Segment, i: number) => {
    const active = seg.id === activeId;
    const left = seg.start * pps;
    const w = Math.max(2, (seg.end - seg.start) * pps);
    const offKey = inexact.includes(seg.id) && !!keyframes?.length && fps !== null && !onKeyframe(keyframes, seg.start, fps);
    return (
      <div
        key={seg.id}
        className={`absolute rounded-xs border ${seg.enabled ? "" : "hatch opacity-60"} ${active ? "z-10 border-accent" : "border-line-strong"}`}
        style={{
          left,
          width: w,
          top: RULER + 6,
          height: LANE - 12,
          background: active ? "var(--accent-muted)" : "rgb(255 255 255 / 0.04)",
        }}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          e.stopPropagation();
          useStore.getState().selectSegment(seg.id);
          drag.current = { kind: "scrub" };
          (e.currentTarget as Element).setPointerCapture(e.pointerId);
          player.pause();
          player.seek(timeAt(e.clientX));
        }}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        title={`${!single && seg.label ? `${seg.label} · ` : ""}${formatTime(seg.start)} → ${formatTime(seg.end)}`}
      >
        <div className="pointer-events-none flex h-full items-center gap-1.5 overflow-hidden px-3 text-[11px] whitespace-nowrap">
          {!single && <span className={`num font-semibold ${active ? "text-accent" : "text-muted"}`}>{String(i + 1).padStart(2, "0")}</span>}
          {!single && seg.label && <span className="truncate text-text">{seg.label}</span>}
          {offKey && <TriangleAlert size={11} strokeWidth={1.8} className="flex-none text-warn" />}
          {w > 120 && <span className="num text-muted">{formatTime(seg.end - seg.start, false)}</span>}
        </div>
        {(["start", "end"] as const).map((edge) => (
          <div
            key={edge}
            className={`absolute top-[-4px] bottom-[-4px] w-[9px] cursor-ew-resize ${edge === "start" ? "-left-[5px]" : "-right-[5px]"}`}
            onPointerDown={(e) => onPointerDown(e, { kind: edge, id: seg.id, gesture: crypto.randomUUID() })}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            title={edge === "start" ? t("Drag In point") : t("Drag Out point")}
          >
            <div className={`mx-auto h-full w-[3px] rounded-[1px] ${active ? "bg-accent" : "bg-muted"}`} />
          </div>
        ))}
      </div>
    );
  };

  return (
    <div className="panel flex-none overflow-hidden">
      <div className="flex items-center gap-2 border-b border-line px-3 py-1.5">
        <span className="field-label mb-0 flex-none">{t("Timeline")}</span>
        {keyframesLoading ? (
          <span className="flex min-w-0 items-center gap-1.5 truncate text-[11px] text-muted">
            <Loader2 size={12} strokeWidth={1.5} className="spin text-accent" /> {single ? t("Reading the video…") : t("Indexing keyframes…")}
          </span>
        ) : !single && keyframes?.length ? (
          <span className="head-note min-w-0 truncate">{tn(keyframes.length, "1 keyframe", "{n} keyframes")}</span>
        ) : null}
        <div className="ml-auto flex flex-none items-center gap-1">
          {showWave && tracks.length > 1 && (
            <select className="select w-[120px]" value={track ?? ""} onChange={(e) => (useStore.getState().setWaveTrack(Number(e.target.value)), e.target.blur())} title={t("Audio track shown on the timeline")} aria-label={t("Waveform track")}>
              {tracks.map((s) => (
                <option key={s.index} value={s.index}>
                  {trackName(s)}
                </option>
              ))}
            </select>
          )}
          {tracks.length > 0 && (
            <button className="btn icon ghost" onClick={() => useStore.getState().setConfig({ waveform: !waveOn })} aria-pressed={waveOn} title={waveOn ? t("Hide the audio waveform") : t("Show the audio waveform")}>
              <AudioLines size={14} strokeWidth={1.5} className={waveOn ? "text-accent" : ""} />
            </button>
          )}
          <button className="btn icon ghost" onClick={() => useStore.getState().undo()} disabled={!canUndo || !!running} title={t("Undo segment edit (Ctrl/⌘+Z)")}>
            <Undo2 size={14} strokeWidth={1.5} />
          </button>
          <button className="btn icon ghost" onClick={() => useStore.getState().redo()} disabled={!canRedo || !!running} title={t("Redo segment edit (Ctrl/⌘+Shift+Z)")}>
            <Redo2 size={14} strokeWidth={1.5} />
          </button>
          <span className="mx-1 h-5 w-px bg-line" />
          <span className="num mr-1 text-[11px] text-dim">{num(zoom.toFixed(zoom < 10 ? 1 : 0))}×</span>
          <button className="btn icon ghost" onClick={() => zoomTo(zoom / 1.6)} disabled={zoom <= 1} title={t("Zoom out (Ctrl/⌘ + wheel)")}>
            <ZoomOut size={14} strokeWidth={1.5} />
          </button>
          <button className="btn icon ghost" onClick={() => zoomTo(zoom * 1.6)} disabled={zoom >= MAX_ZOOM} title={t("Zoom in (Ctrl/⌘ + wheel)")}>
            <ZoomIn size={14} strokeWidth={1.5} />
          </button>
          <button className="btn icon ghost" onClick={() => zoomTo(1)} disabled={zoom === 1} title={t("Fit")}>
            <Maximize2 size={13} strokeWidth={1.5} />
          </button>
        </div>
      </div>
      <div
        ref={scroller}
        className="relative overflow-x-auto overflow-y-hidden"
        onScroll={(e) => setScrollLeft(e.currentTarget.scrollLeft)}
      >
        <div
          className="relative cursor-text"
          style={{ width: inner, height: keysTop + keysHeight }}
          onPointerDown={(e) => onPointerDown(e, { kind: "scrub" })}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
        >
          {/* ruler */}
          <div className="absolute inset-x-0 top-0 border-b border-line" style={{ height: RULER }}>
            {ticks.out.map((t) => (
              <div key={t} className="absolute top-0 h-full border-l border-line-strong" style={{ left: t * pps }}>
                <span className="num absolute top-[4px] left-1 text-[11px] whitespace-nowrap text-dim">
                  {formatTime(t, duration >= 3600).replace(/\.000$/, "")}
                </span>
              </div>
            ))}
          </div>
          {/* lane background */}
          <div className="absolute inset-x-0 bg-bg" style={{ top: RULER, height: LANE }} />
          {segments.map(renderSegment)}
          {showWave && <WaveformLane top={RULER + LANE} height={WAVE} duration={duration} pps={pps} scrollLeft={scrollLeft} width={width} />}
          {/* keyframe lane */}
          {!single && <div className="absolute inset-x-0 border-t border-line" style={{ top: keysTop, height: KEYS }} />}
          {!single && keyframes && keyframes.length > 0 && <KeyframeCanvas keyframes={keyframes} top={keysTop} pps={pps} scrollLeft={scrollLeft} width={width} />}
          <Playhead pps={pps} scroller={scroller} />
        </div>
      </div>
    </div>
  );
}
