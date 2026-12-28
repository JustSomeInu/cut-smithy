import { useEffect, useRef, useState } from "react";
import { AudioLines, ChevronLeft, ChevronRight, Pause, Play, Plus, TriangleAlert } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { useCaptions } from "../lib/captionStore";
import { add, currentStyle, PLAIN_STYLE } from "../lib/captionActions";
import { cueAt, plainText } from "../lib/cues";
import { formatTime, mainVideo } from "../lib/format";
import { player } from "../lib/player";
import { usePlayback, type Sink } from "../lib/playback";
import type { CaptionStyle, MediaInfo } from "../lib/types";
import { FallbackFrame } from "./Player";

const ICON = { size: 15, strokeWidth: 1.5 } as const;
const SINK: Sink = { setTime: (t) => useCaptions.getState().setTime(t), setPlaying: (p) => useCaptions.getState().setPlaying(p) };

/** Letter size as a part of the shorter side; the same as in caption_editor.rs. */
const SIZES: Record<CaptionStyle["size"], number> = { small: 0.042, medium: 0.054, large: 0.07 };

/** The size of the picture on screen, which leaves bars at two sides of the stage. */
function usePicture(media: MediaInfo) {
  const stage = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const video = mainVideo(media);
  const ratio = (video?.display_width ?? 16) / (video?.display_height ?? 9);
  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const measure = () => {
      const w = Math.min(el.clientWidth, el.clientHeight * ratio);
      setSize({ w, h: w / ratio });
    };
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    measure();
    return () => watch.disconnect();
  }, [ratio]);
  return { stage, ...size };
}

/** The caption at the playhead, where and as large as it would be drawn. */
function Overlay({ w, h }: { w: number; h: number }) {
  const text = useCaptions((s) => s.cues[cueAt(s.cues, s.time)]?.text ?? "");
  const burn = useCaptions((s) => s.how === "burn");
  const config = useStore((s) => s.config);
  // Other captions look as the player wants; this shows them plainly.
  const style = burn ? currentStyle(config) : PLAIN_STYLE;
  const em = Math.min(w, h) * SIZES[style.size];
  const shown = plainText(text).trim();
  if (!shown || !em) return null;
  const edge = em * 0.075;
  const outline = [...Array(12).keys()].map((i) => `${(edge * Math.cos((i * Math.PI) / 6)).toFixed(2)}px ${(edge * Math.sin((i * Math.PI) / 6)).toFixed(2)}px 0 #000`).join(",");
  return (
    <div className="pointer-events-none absolute top-1/2 left-1/2 flex -translate-x-1/2 -translate-y-1/2 justify-center" style={{ width: w, height: h, padding: `${h * 0.05}px ${w * 0.05}px`, alignItems: style.top ? "flex-start" : "flex-end" }}>
      <span
        className="caption-preview"
        style={{ fontSize: em, ...(style.box ? { background: "rgb(0 0 0 / 0.75)", padding: em * 0.22, margin: em * -0.22 } : { textShadow: outline }) }}
      >
        {shown}
      </span>
    </div>
  );
}

function Fallback({ media }: { media: MediaInfo }) {
  return <FallbackFrame path={media.path} fps={mainVideo(media)?.fps ?? null} time={useCaptions((s) => s.time)} />;
}

function Readout({ duration }: { duration: number }) {
  const time = useCaptions((s) => s.time);
  return (
    <span className="flex items-baseline gap-2">
      <span className="timecode text-[15px] text-text">{formatTime(time)}</span>
      <span className="timecode text-[11px] text-dim">/ {formatTime(duration)}</span>
    </span>
  );
}

export function CaptionPlayer({ media }: { media: MediaInfo }) {
  const { videoRef, src, fallback, onMeta, onError } = usePlayback(media, SINK);
  const { stage, w, h } = usePicture(media);
  const playing = useCaptions((s) => s.playing);
  const editing = useCaptions((s) => s.editing);
  const running = useStore((s) => !!s.running);
  const hasVideo = !!mainVideo(media);
  const fps = mainVideo(media)?.fps ?? 25;
  const step = (n: number) => {
    player.pause();
    player.seek(Math.max(0, (Math.round(useCaptions.getState().time * fps) + n) / fps + 0.0005));
  };

  return (
    <div className="panel flex min-h-0 flex-1 flex-col overflow-hidden">
      <div ref={stage} className="relative min-h-0 flex-1 overflow-hidden bg-black">
        {!fallback && (
          <video
            key={media.path}
            ref={videoRef}
            src={src}
            className="absolute inset-0 h-full w-full object-contain"
            preload="auto"
            playsInline
            onLoadedMetadata={onMeta}
            onError={onError}
            onClick={() => player.toggle()}
          />
        )}
        {fallback && hasVideo && <Fallback media={media} />}
        {!hasVideo && (
          <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-2 text-dim">
            <AudioLines size={40} strokeWidth={1.2} />
            <span className="text-[11px] tracking-[0.14em] uppercase">{t("Audio only")}</span>
          </div>
        )}
        {editing && <Overlay w={w} h={h} />}
        {fallback && (
          <div className="absolute top-3 left-3 flex items-center gap-2 rounded-xs border border-line-strong bg-bg/90 px-2.5 py-1.5 text-[11px] text-muted">
            <TriangleAlert size={13} strokeWidth={1.5} className="text-warn" />
            {t("This video cannot be played here, but you can move through its pictures and edit the captions as usual.")}
          </div>
        )}
      </div>
      <div className="flex flex-none flex-wrap items-center gap-2 border-t border-line px-3 py-2">
        <button className="btn icon ghost" onClick={() => step(-1)} title={t("Previous frame (←)")}>
          <ChevronLeft {...ICON} />
        </button>
        <button className="btn icon primary" onClick={() => player.toggle()} disabled={fallback} title={t("Play / pause (Space)")}>
          {playing ? <Pause {...ICON} /> : <Play {...ICON} />}
        </button>
        <button className="btn icon ghost" onClick={() => step(1)} title={t("Next frame (→)")}>
          <ChevronRight {...ICON} />
        </button>
        <span className="mx-1 h-5 w-px bg-line" />
        <Readout duration={media.duration} />
        {editing && (
          <button className="btn ml-auto" onClick={add} disabled={running} title={t("Add an empty caption at the playhead")}>
            <Plus size={13} strokeWidth={1.5} /> {t("New caption")}
          </button>
        )}
      </div>
    </div>
  );
}
