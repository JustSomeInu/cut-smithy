// Asks the backend which cuts can be exact, so that the exceptions are shown
// before the export.

import { useEffect, useState } from "react";
import * as ipc from "./ipc";
import { cutsExactly } from "./config";
import { exportSegments, useStore } from "./store";
import type { MergeItem, StreamKind, StreamTrack } from "./types";

const DELAY = 300;

const kindOf = (s: StreamTrack): StreamKind => (s.attached_pic ? "attachment" : s.kind);

/** Keeps `verdicts` up to date for the open video. */
export function useVerdicts() {
  const { media, keep, segments, activeId, config } = useStore();
  const setVerdicts = useStore((s) => s.setVerdicts);
  const ready = useStore((s) => !s.keyframesLoading && !!s.keyframes?.length);
  const wanted = JSON.stringify(
    ready && media && cutsExactly(config) && media.streams.some((s) => kindOf(s) === "video" && keep[s.index])
      ? {
          input: media.path,
          streams: media.streams.filter((s) => keep[s.index]).map((s) => s.index),
          kinds: media.streams.filter((s) => keep[s.index]).map(kindOf),
          segments: exportSegments({ segments, activeId, config }).map((s) => [s.start, s.end]),
          container: config.container,
        }
      : null,
  );
  useEffect(() => {
    setVerdicts(null);
    const request = JSON.parse(wanted);
    if (!request?.segments.length || !ipc.isTauri()) return;
    let current = true;
    const t = setTimeout(() => ipc.exactCheck(request).then((v) => current && setVerdicts(v)).catch(() => {}), DELAY);
    return () => {
      current = false;
      clearTimeout(t);
    };
  }, [wanted, setVerdicts]);
}

async function clipReason(m: MergeItem, container: string): Promise<string | null> {
  if (!m.info || !m.range) return null;
  const streams = m.info.streams.filter((s) => ["video", "audio"].includes(kindOf(s)));
  const [v] = await ipc.exactCheck({ input: m.path, streams: streams.map((s) => s.index), kinds: streams.map(kindOf), segments: [[m.range.start, m.range.end]], container });
  return v.reason;
}

/** For each clip in the merge list, why it cannot be cut exactly (`null` if it can). */
export function useClipReasons(items: MergeItem[], container: string, on: boolean): Record<string, string | null> {
  const [reasons, setReasons] = useState<Record<string, string | null>>({});
  const parts = on ? items.filter((m) => m.info && m.range) : [];
  const wanted = JSON.stringify([container, ...parts.map((m) => [m.id, m.range])]);
  useEffect(() => {
    let current = true;
    const known: Record<string, string | null> = {};
    const t = setTimeout(async () => {
      // One after the other: a new question cancels the one before.
      for (const m of parts) {
        if (!current) return;
        try {
          known[m.id] = await clipReason(m, container);
        } catch {
          continue;
        }
      }
      if (current) setReasons(known);
    }, DELAY);
    return () => {
      current = false;
      clearTimeout(t);
    };
    // `parts` follows from `wanted`.
  }, [wanted]);
  return reasons;
}
