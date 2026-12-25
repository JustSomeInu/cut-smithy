import { useState } from "react";
import { ArrowDown, ArrowUp, Plus, RotateCcw, Trash2, TriangleAlert, WandSparkles } from "lucide-react";
import { num, t } from "../lib/i18n";
import { useInexact, useStore } from "../lib/store";
import { player } from "../lib/player";
import { formatDuration, mainVideo } from "../lib/format";
import { effectiveStart, onKeyframe } from "../lib/keyframes";
import { AutoSplit } from "./AutoSplit";
import { LabelInput } from "./ui/LabelInput";
import { TimeInput } from "./ui/TimeInput";
import { Section } from "./ui/Section";

const ICON = { size: 13, strokeWidth: 1.5 } as const;

export function SegmentList({ disabled }: { disabled?: boolean }) {
  const segments = useStore((s) => s.segments);
  const activeId = useStore((s) => s.activeId);
  const keyframes = useStore((s) => s.keyframes);
  const media = useStore((s) => s.media);
  const [autoSplit, setAutoSplit] = useState(false);
  const inexact = useInexact();
  const st = useStore.getState;
  const fps = mainVideo(media)?.fps ?? null;
  const enabled = segments.filter((s) => s.enabled);
  const total = enabled.reduce((n, s) => n + (s.end - s.start), 0);

  return (
    <Section
      title={t("Segments")}
      note={`${enabled.length}/${segments.length} · ${formatDuration(total)}`}
      actions={
        <>
          <button
            className={`btn icon ghost ${autoSplit ? "!text-accent" : ""}`}
            title={t("Auto split: scenes, black sections, silence or equal parts")}
            aria-expanded={autoSplit}
            onClick={() => setAutoSplit((v) => !v)}
          >
            <WandSparkles {...ICON} />
          </button>
          <button className="btn icon ghost" title={t("Add a segment at the playhead")} disabled={disabled} onClick={() => st().addSegment(st().time)}>
            <Plus {...ICON} />
          </button>
          <button className="btn icon ghost" title={t("Reset to one full-length segment")} disabled={disabled} onClick={() => st().resetSegments()}>
            <RotateCcw {...ICON} />
          </button>
        </>
      }
    >
      {autoSplit && <AutoSplit disabled={disabled} />}
      <div className="flex flex-col gap-1.5">
        {segments.map((seg, i) => {
          const active = seg.id === activeId;
          const offKey = inexact.includes(seg.id) && !!keyframes?.length && fps !== null && !onKeyframe(keyframes, seg.start, fps);
          const lead = offKey && keyframes ? seg.start - effectiveStart(keyframes, seg.start) : 0;
          return (
            <div
              key={seg.id}
              className={`flex flex-col gap-1.5 rounded-xs border p-2 ${active ? "border-accent bg-accent-muted" : "border-line-strong"} ${seg.enabled ? "" : "opacity-70"}`}
              onClick={() => st().selectSegment(seg.id)}
            >
              <div className="flex items-center gap-2">
                <label className="chip" onClick={(e) => e.stopPropagation()} title={t("Include in export")}>
                  <input type="checkbox" checked={seg.enabled} disabled={disabled} onChange={(e) => st().updateSegment(seg.id, { enabled: e.target.checked })} />
                  <span className="!min-h-[22px] !px-2 num">{String(i + 1).padStart(2, "0")}</span>
                </label>
                <span className="num text-[11px] text-muted">{formatDuration(seg.end - seg.start)}</span>
                {offKey && (
                  <span className="badge warn" title={t("Starts between keyframes: the cut includes {s} s more, from the keyframe before", { s: num(lead.toFixed(2)) })}>
                    <TriangleAlert size={10} strokeWidth={2} /> +{num(lead.toFixed(2))}s
                  </span>
                )}
                <div className="ml-auto flex items-center" onClick={(e) => e.stopPropagation()}>
                  <button className="btn icon ghost !h-6 !min-h-6 !w-6" disabled={disabled || i === 0} title={t("Move up (export order)")} onClick={() => st().moveSegment(seg.id, -1)}>
                    <ArrowUp {...ICON} />
                  </button>
                  <button className="btn icon ghost !h-6 !min-h-6 !w-6" disabled={disabled || i === segments.length - 1} title={t("Move down (export order)")} onClick={() => st().moveSegment(seg.id, 1)}>
                    <ArrowDown {...ICON} />
                  </button>
                  <button className="btn icon ghost danger !h-6 !min-h-6 !w-6" disabled={disabled} title={t("Delete segment (Del)")} onClick={() => st().removeSegment(seg.id)}>
                    <Trash2 {...ICON} />
                  </button>
                </div>
              </div>
              <div onClick={(e) => e.stopPropagation()}>
                <LabelInput value={seg.label ?? ""} disabled={disabled} onCommit={(label) => st().updateSegment(seg.id, { label: label || undefined })} />
              </div>
              <div className="grid grid-cols-2 gap-1.5" onClick={(e) => e.stopPropagation()}>
                <div className="flex items-center gap-1">
                  <button className="text-[11px] font-semibold text-dim hover:text-accent" title={t("Seek to In point")} onClick={() => player.seek(seg.start)}>
                    {t("IN")}
                  </button>
                  <TimeInput value={seg.start} disabled={disabled} onCommit={(t) => t < seg.end && st().updateSegment(seg.id, { start: st().snap(t) })} />
                </div>
                <div className="flex items-center gap-1">
                  <button className="text-[11px] font-semibold text-dim hover:text-accent" title={t("Seek to Out point")} onClick={() => player.seek(seg.end)}>
                    {t("OUT")}
                  </button>
                  <TimeInput value={seg.end} disabled={disabled} onCommit={(t) => t > seg.start && st().updateSegment(seg.id, { end: t })} />
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </Section>
  );
}
