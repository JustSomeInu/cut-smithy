import { useEffect, useRef } from "react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";

/** The sound under the segments. Only the visible part is drawn, a bar per screen pixel. */
export function WaveformLane({ top, height, duration, pps, scrollLeft, width }: { top: number; height: number; duration: number; pps: number; scrollLeft: number; width: number }) {
  const wave = useStore((s) => s.waveform);
  const indexing = useStore((s) => s.keyframesLoading);
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = Math.max(1, Math.round(width * dpr));
    c.height = Math.round(height * dpr);
    const ctx = c.getContext("2d");
    if (!ctx || !wave) return;
    ctx.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--color-muted").trim() || "#7d8796";
    const { slots, rate } = wave;
    const slotAt = (x: number) => ((scrollLeft + x / dpr) / pps) * rate;
    const middle = c.height / 2;
    const room = c.height - 4 * dpr;
    for (let x = 0; x < c.width; x++) {
      const from = Math.floor(slotAt(x));
      if (from >= slots.length) break;
      const to = Math.min(slots.length, Math.max(from + 1, Math.floor(slotAt(x + 1))));
      let peak = 0;
      for (let i = from; i < to; i++) if (slots[i] > peak) peak = slots[i];
      if (!peak) continue;
      const h = Math.max(1, Math.round((peak / 255) * room));
      ctx.fillRect(x, Math.round(middle - h / 2), 1, h);
    }
  }, [wave, height, pps, scrollLeft, width]);

  const loading = !wave || wave.status === "loading";
  const done = wave?.done ?? 0;
  const note = wave?.status === "failed" ? t("Sound could not be read") : !loading || done * pps >= scrollLeft + width ? null : indexing ? t("Waiting for keyframes…") : t("Reading sound {n}%", { n: Math.min(99, Math.floor((done / duration) * 100)) });

  return (
    <>
      <div className="absolute inset-x-0 border-t border-line bg-bg" style={{ top, height }} />
      <canvas ref={ref} className="pointer-events-none absolute" style={{ left: scrollLeft, top, width, height }} />
      {loading && <div className="hatch pointer-events-none absolute right-0" style={{ top, height, left: done * pps }} />}
      {note && (
        <div className="pointer-events-none absolute flex items-center justify-end px-2" style={{ left: scrollLeft, top, width, height }}>
          <span className="head-note bg-bg px-1.5">{note}</span>
        </div>
      )}
    </>
  );
}
