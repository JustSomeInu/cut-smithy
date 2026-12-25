import { useEffect, useRef, useState } from "react";
import {
  AudioLines,
  Camera,
  ChevronFirst,
  ChevronLast,
  ChevronLeft,
  ChevronRight,
  Loader2,
  Pause,
  Play,
  RotateCcw,
  RotateCw,
  Scissors,
  TriangleAlert,
  Volume2,
  VolumeX,
} from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { player } from "../lib/player";
import * as ipc from "../lib/ipc";
import { saveFrame } from "../lib/actions";
import { formatTime, frameSeek, mainVideo } from "../lib/format";
import { onKeyframe } from "../lib/keyframes";
import { markIn, markOut, splitAtPlayhead, stepFrames, stepKeyframe } from "../lib/transport";

const ICON = { size: 15, strokeWidth: 1.5 } as const;

/** A quarter turn swaps the sides the picture has to fit into. */
const turnedStyle = (degrees: number) => ({
  width: degrees % 180 ? "100cqh" : "100cqw",
  height: degrees % 180 ? "100cqw" : "100cqh",
  transform: `translate(-50%, -50%) rotate(${degrees}deg)`,
});

/** Frames rendered by ffmpeg for containers the webview cannot decode. */
function FallbackFrame({ path, fps }: { path: string; fps: number | null }) {
  const time = useStore((s) => s.time);
  const [src, setSrc] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const seq = useRef(0);
  useEffect(() => {
    const n = ++seq.current;
    const t = setTimeout(() => {
      setBusy(true);
      ipc
        .grabFrame(path, frameSeek(time, fps), 720)
        .then((url) => n === seq.current && setSrc(url))
        .catch(() => {})
        .finally(() => n === seq.current && setBusy(false));
    }, 90);
    return () => clearTimeout(t);
  }, [path, time, fps]);
  return (
    <>
      {src && <img src={src} alt="" className="absolute inset-0 h-full w-full object-contain" draggable={false} />}
      {busy && <Loader2 size={16} strokeWidth={1.5} className="spin absolute top-3 right-3 text-accent" />}
    </>
  );
}

function TimeReadout() {
  const time = useStore((s) => s.time);
  const media = useStore((s) => s.media);
  const keyframes = useStore((s) => s.keyframes);
  const v = mainVideo(media);
  const fps = v?.fps ?? null;
  const advanced = useStore((s) => s.config.mode === "advanced");
  const isKey = !!keyframes?.length && onKeyframe(keyframes, time, fps);
  return (
    <div className="flex items-baseline gap-2">
      <span className="timecode text-[15px] text-text">{formatTime(time)}</span>
      <span className="timecode text-[11px] text-dim">/ {formatTime(media?.duration ?? 0)}</span>
      {advanced && fps && <span className="timecode text-[11px] text-muted">f{Math.round(time * fps)}</span>}
      {advanced && v && <span className={`badge ${isKey ? "accent" : "dim"}`} title={t("Is the current frame a keyframe (clean stream-copy cut point)?")}>{isKey ? "KEY" : "NON-KEY"}</span>}
    </div>
  );
}

export function Player() {
  const media = useStore((s) => s.media);
  const playing = useStore((s) => s.playing);
  const mode = useStore((s) => s.config.mode);
  const videoRef = useRef<HTMLVideoElement>(null);
  const [fallback, setFallback] = useState(false);
  const [muted, setMuted] = useState(false);
  const path = media?.path ?? null;
  const hasVideo = !!mainVideo(media);
  const rotate = useStore((s) => s.rotate);
  const running = useStore((s) => s.running);
  const turn = (by: number) => useStore.getState().setRotate(rotate + by);

  const [src, setSrc] = useState<{ path: string; url: string } | null>(null);

  useEffect(() => {
    setFallback(false);
    if (!path) return;
    let current = true;
    ipc.mediaSrc(path).then(
      (url) => current && setSrc({ path, url }),
      () => current && setFallback(true),
    );
    return () => {
      current = false;
    };
  }, [path]);

  // Imperative API for the timeline and shortcuts.
  useEffect(() => {
    const v = videoRef.current;
    player.register({
      seek: (t) => {
        const d = useStore.getState().media?.duration ?? 0;
        const c = Math.max(0, Math.min(t, d));
        if (v && !fallback) v.currentTime = c;
        useStore.getState().setTime(c);
      },
      toggle: () => {
        if (!v || fallback) return;
        if (v.paused) v.play().catch(() => {});
        else v.pause();
      },
      pause: () => v?.pause(),
    });
    return () => player.register(null);
  }, [path, fallback]);

  // Follow playback frame by frame.
  useEffect(() => {
    const v = videoRef.current;
    if (!v) return;
    const st = useStore.getState;
    let raf = 0;
    const tick = () => {
      st().setTime(v.currentTime);
      raf = requestAnimationFrame(tick);
    };
    const onPlay = () => {
      st().setPlaying(true);
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(tick);
    };
    const onStop = () => {
      cancelAnimationFrame(raf);
      st().setPlaying(false);
      st().setTime(v.currentTime);
    };
    v.addEventListener("play", onPlay);
    v.addEventListener("pause", onStop);
    v.addEventListener("ended", onStop);
    return () => {
      cancelAnimationFrame(raf);
      v.removeEventListener("play", onPlay);
      v.removeEventListener("pause", onStop);
      v.removeEventListener("ended", onStop);
    };
  }, [path, fallback]);

  if (!media || !path) return null;

  const onMeta = () => {
    const v = videoRef.current;
    // Audio decodes but video doesn't (e.g. an unsupported codec): use ffmpeg frames.
    if (v && hasVideo && v.videoWidth === 0) setFallback(true);
  };

  return (
    <div className="panel flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="stage relative min-h-0 flex-1 overflow-hidden bg-black">
        <div className="turned" style={turnedStyle(rotate)}>
        {!fallback && (
          <video
            key={path}
            ref={videoRef}
            src={src?.path === path ? src.url : undefined}
            className="absolute inset-0 h-full w-full object-contain"
            preload="auto"
            muted={muted}
            playsInline
            onLoadedMetadata={onMeta}
            onError={() => setFallback(true)}
            onClick={() => player.toggle()}
          />
        )}
        {fallback && hasVideo && <FallbackFrame path={path} fps={mainVideo(media)?.fps ?? null} />}
        </div>
        {!hasVideo && (
          <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-2 text-dim">
            <AudioLines size={40} strokeWidth={1.2} />
            <span className="text-[11px] tracking-[0.14em] uppercase">{t("Audio only")}</span>
          </div>
        )}
        {fallback && (
          <div className="absolute bottom-3 left-3 flex items-center gap-2 rounded-xs border border-line-strong bg-bg/90 px-2.5 py-1.5 text-[11px] text-muted">
            <TriangleAlert size={13} strokeWidth={1.5} className="text-warn" />
            {t("This video cannot be played here, but you can move through its pictures and cut it as usual.")}
          </div>
        )}
      </div>

      <div className="flex flex-none flex-wrap items-center gap-2 border-t border-line px-3 py-2">
        <div className="flex items-center gap-1">
          {mode === "advanced" && (
            <button className="btn icon ghost" onClick={() => stepKeyframe(-1)} title={t("Previous keyframe (Shift+←)")}>
              <ChevronFirst {...ICON} />
            </button>
          )}
          <button className="btn icon ghost" onClick={() => stepFrames(-1)} title={t("Previous frame (←)")}>
            <ChevronLeft {...ICON} />
          </button>
          <button className="btn icon primary" onClick={() => player.toggle()} disabled={fallback} title={t("Play / pause (Space)")}>
            {playing ? <Pause {...ICON} /> : <Play {...ICON} />}
          </button>
          <button className="btn icon ghost" onClick={() => stepFrames(1)} title={t("Next frame (→)")}>
            <ChevronRight {...ICON} />
          </button>
          {mode === "advanced" && (
            <button className="btn icon ghost" onClick={() => stepKeyframe(1)} title={t("Next keyframe (Shift+→)")}>
              <ChevronLast {...ICON} />
            </button>
          )}
          <button className="btn icon ghost" onClick={() => setMuted((m) => !m)} title={muted ? t("Unmute") : t("Mute")}>
            {muted ? <VolumeX {...ICON} /> : <Volume2 {...ICON} />}
          </button>
          {hasVideo && (
            <button className="btn icon ghost" onClick={saveFrame} title={t("Save this frame as PNG (C)")}>
              <Camera {...ICON} />
            </button>
          )}
          {hasVideo && (
            <>
              <button className="btn icon ghost" onClick={() => turn(-90)} disabled={!!running} title={t("Rotate left, without quality loss")}>
                <RotateCcw {...ICON} />
              </button>
              <button className="btn icon ghost" onClick={() => turn(90)} disabled={!!running} title={t("Rotate right, without quality loss")}>
                <RotateCw {...ICON} />
              </button>
              {rotate !== 0 && (
                <button className="btn ghost" onClick={() => turn(-rotate)} disabled={!!running} title={t("Rotated. Click to undo")}>
                  {rotate}°
                </button>
              )}
            </>
          )}
        </div>
        <span className="mx-1 h-5 w-px bg-line" />
        <TimeReadout />
        <div className="ml-auto flex items-center gap-2">
          <button className="btn" onClick={markIn} title={t("Set In point at the playhead (I)")}>
            <span className="kbd">I</span> {t("Set In")}
          </button>
          <button className="btn" onClick={markOut} title={t("Set Out point at the playhead (O)")}>
            <span className="kbd">O</span> {t("Set Out")}
          </button>
          {mode === "advanced" && (
            <button className="btn" onClick={splitAtPlayhead} title={t("Split the segment at the playhead (S)")}>
              <Scissors {...ICON} /> {t("Split")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
