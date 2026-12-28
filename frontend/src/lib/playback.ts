// A <video> element that follows the app: used by the players of both workspaces.

import { useEffect, useRef, useState } from "react";
import * as ipc from "./ipc";
import { player } from "./player";
import { mainVideo } from "./format";
import type { MediaInfo } from "./types";

/** Where the position goes. Must stay the same object. */
export interface Sink {
  setTime: (t: number) => void;
  setPlaying: (playing: boolean) => void;
}

export function usePlayback(media: MediaInfo | null, sink: Sink) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const path = media?.path ?? null;
  const duration = media?.duration ?? 0;
  const hasVideo = !!mainVideo(media);
  /** The webview cannot play this file; ffmpeg draws single frames instead. */
  const [fallback, setFallback] = useState(false);
  const [source, setSource] = useState<{ path: string; url: string } | null>(null);

  useEffect(() => {
    setFallback(false);
    if (!path) return;
    let current = true;
    ipc.mediaSrc(path).then(
      (url) => current && setSource({ path, url }),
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
        const c = Math.max(0, Math.min(t, duration));
        if (v && !fallback) v.currentTime = c;
        sink.setTime(c);
      },
      toggle: () => {
        if (!v || fallback) return;
        if (v.paused) v.play().catch(() => {});
        else v.pause();
      },
      pause: () => v?.pause(),
    });
    return () => player.register(null);
  }, [path, duration, fallback, sink]);

  // Follow playback frame by frame.
  useEffect(() => {
    const v = videoRef.current;
    if (!v) return;
    let raf = 0;
    const tick = () => {
      sink.setTime(v.currentTime);
      raf = requestAnimationFrame(tick);
    };
    const onPlay = () => {
      sink.setPlaying(true);
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(tick);
    };
    const onStop = () => {
      cancelAnimationFrame(raf);
      sink.setPlaying(false);
      sink.setTime(v.currentTime);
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
  }, [path, fallback, sink]);

  const onMeta = () => {
    const v = videoRef.current;
    // Audio decodes but video doesn't (e.g. an unsupported codec): use ffmpeg frames.
    if (v && hasVideo && v.videoWidth === 0) setFallback(true);
  };

  return { videoRef, src: source?.path === path ? source?.url : undefined, fallback, onMeta, onError: () => setFallback(true) };
}
