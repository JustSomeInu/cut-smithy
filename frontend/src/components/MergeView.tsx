import { useMemo, useState } from "react";
import { ArrowDown, ArrowUp, Combine, Eraser, FilePlus2, GripVertical, Loader2, Redo2, Scissors, Trash2, Undo2 } from "lucide-react";
import { t, tn } from "../lib/i18n";
import { useStore } from "../lib/store";
import { buildMergeRequest, exportMerge, hasSound, openMedia, pickMergeFiles } from "../lib/actions";
import * as ipc from "../lib/ipc";
import { cutsExactly } from "../lib/config";
import { useClipReasons } from "../lib/exact";
import { CONTAINERS, containerIssues, convertIssues, mergeIssues, rotateIssues, type Issue } from "../lib/compat";
import { clipLength, formatBytes, formatDuration, formatFps, formatTime, mainAudio, mainVideo, streamSummary } from "../lib/format";
import type { MediaInfo, MergeItem } from "../lib/types";
import { Chip } from "./ui/Chip";
import { Section } from "./ui/Section";
import { OutputPicker } from "./OutputPicker";
import { CommandPreview } from "./CommandPreview";
import { ConvertOptions, MergeCheck, MergeMethod } from "./MergeMethod";
import { CaptionOptions } from "./CaptionOptions";
import { DropZone } from "./EmptyState";

const ICON = { size: 13, strokeWidth: 1.5 } as const;

type ReadyClip = MergeItem & { info: MediaInfo };

function useMergeState() {
  const items = useStore((s) => s.mergeItems);
  const config = useStore((s) => s.config);
  const method = useStore((s) => s.mergeMethod);
  const exact = method === "copy" && config.merge_streams.video && cutsExactly(config);
  const reasons = useClipReasons(items, config.merge_container, exact);
  return useMemo(() => {
    const clips = items.filter((m): m is ReadyClip => !!m.info);
    const issues: Issue[] = [];
    if (method === "convert") {
      issues.push(...convertIssues(clips, config.merge_streams, config.merge_container));
    } else {
      issues.push(...mergeIssues(clips, config.merge_streams, exact ? reasons : undefined));
      const first = clips[0]?.info;
      if (first) {
        const kept = first.streams.filter(
          (s) => (s.kind === "video" && config.merge_streams.video) || (s.kind === "audio" && config.merge_streams.audio) || (s.kind === "subtitle" && config.merge_streams.subtitles),
        );
        issues.push(...containerIssues(first.path, config.merge_container, kept));
        if (config.merge_streams.video) issues.push(...rotateIssues(first.path, config.merge_container, clips[0].rotate));
      }
    }
    const failed = items.filter((m) => m.error).length;
    if (failed) issues.unshift({ level: "error", text: tn(failed, "1 file could not be read; remove it to continue", "{n} files could not be read; remove them to continue") });
    const probing = items.some((m) => !m.info && !m.error);
    const blocking = clips.length < 2 || probing || issues.some((i) => i.level === "error");
    const total = clips.reduce((n, m) => n + clipLength(m), 0);
    return { clips, issues, blocking, total };
  }, [items, config, method, exact, reasons]);
}

export function MergeView() {
  const items = useStore((s) => s.mergeItems);
  const mode = useStore((s) => s.config.mode);
  const config = useStore((s) => s.config);
  const setConfig = useStore((s) => s.setConfig);
  const running = useStore((s) => s.running);
  const st = useStore.getState;
  const { clips, issues, blocking, total } = useMergeState();
  const method = useStore((s) => s.mergeMethod);
  const convert = useStore((s) => s.mergeConvert);
  const past = useStore((s) => s.mergePast.length);
  const future = useStore((s) => s.mergeFuture.length);
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [dragOver, setDragOver] = useState<number | null>(null);
  const advanced = mode === "advanced";
  const busy = !!running;
  const sound = useStore((s) => hasSound("merge", s));

  if (!items.length)
    return (
      <div className="flex min-h-0 flex-1 p-3">
        <DropZone title={t("Drop clips to merge")} hint={t("or click to browse · add parts of a video with “Add to Merge” in Cut")} onClick={pickMergeFiles} />
      </div>
    );

  const mergeButton = (
    <button className="btn primary lg" onClick={() => exportMerge()} disabled={busy || blocking} title={t("Merge (Ctrl/⌘+E)")}>
      {running === "merge" ? <Loader2 size={15} strokeWidth={1.5} className="spin" /> : <Combine size={15} strokeWidth={1.5} />}
      {running === "merge" ? t("Merging…") : tn(clips.length, "Merge 1 clip", "Merge {n} clips")}
    </button>
  );

  return (
    <div className="flex min-h-0 flex-1 gap-3 p-3">
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <div className="panel flex min-h-0 flex-1 flex-col">
          <div className="flex items-center gap-2 border-b border-line px-3 py-2">
            <span className="field-label mb-0">{t("Merge list")}</span>
            <span className="head-note">
              {tn(items.length, "1 clip", "{n} clips")} · {formatDuration(total)}
            </span>
            <div className="ml-auto flex items-center gap-2">
              <button className="btn icon ghost" title={t("Undo (Ctrl/⌘+Z)")} onClick={() => st().undoMerge()} disabled={busy || !past}>
                <Undo2 {...ICON} />
              </button>
              <button className="btn icon ghost" title={t("Redo (Ctrl/⌘+Shift+Z)")} onClick={() => st().redoMerge()} disabled={busy || !future}>
                <Redo2 {...ICON} />
              </button>
              <button className="btn" onClick={pickMergeFiles} disabled={busy}>
                <FilePlus2 {...ICON} /> {t("Add")}
              </button>
              <button className="btn danger" onClick={() => st().clearMerge()} disabled={busy}>
                <Eraser {...ICON} /> {t("Clear")}
              </button>
            </div>
          </div>
          <ol className="m-0 flex min-h-0 flex-1 list-none flex-col overflow-y-auto p-0">
            {items.map((it, i) => {
              const v = mainVideo(it.info);
              const a = mainAudio(it.info);
              return (
                <li
                  key={it.id}
                  draggable={!busy}
                  onDragStart={(e) => {
                    setDragFrom(i);
                    e.dataTransfer.effectAllowed = "move";
                  }}
                  onDragOver={(e) => {
                    if (dragFrom === null) return;
                    e.preventDefault();
                    setDragOver(i);
                  }}
                  onDrop={(e) => {
                    e.preventDefault();
                    if (dragFrom !== null) st().moveMergeItem(dragFrom, i);
                    setDragFrom(null);
                    setDragOver(null);
                  }}
                  onDragEnd={() => {
                    setDragFrom(null);
                    setDragOver(null);
                  }}
                  className={`grid grid-cols-[18px_28px_minmax(0,1fr)_auto] items-center gap-2 border-b border-line px-3 py-2 transition-colors hover:bg-raised/50 ${dragOver === i && dragFrom !== i ? "bg-accent-muted" : ""} ${dragFrom === i ? "opacity-40" : ""}`}
                >
                  <GripVertical size={14} strokeWidth={1.5} className="cursor-grab text-dim" />
                  <span className="num text-[11px] text-accent">{String(i + 1).padStart(2, "0")}</span>
                  <div className="min-w-0">
                    <div className="truncate text-[12.5px] font-semibold" title={it.path}>
                      {it.info?.name ?? it.path.split(/[\\/]/).pop()}
                      {it.label && <span className="ml-2 font-normal text-accent">{it.label}</span>}
                    </div>
                    <div className="num truncate text-[11px] text-muted">
                      {it.range && (
                        <span className="text-text">
                          {formatTime(it.range.start)} → {formatTime(it.range.end)}
                          {"  ·  "}
                        </span>
                      )}
                      {it.error ? (
                        <span className="text-err">{it.error}</span>
                      ) : !it.info ? (
                        t("Reading…")
                      ) : (
                        [...(advanced ? [v && streamSummary(v), a && streamSummary(a)] : [v?.width && `${v.width}×${v.height}`, v && formatFps(v.fps)]), !!it.rotate && t("rotated by {n}°", { n: it.rotate }), formatDuration(clipLength(it)), !it.range && formatBytes(it.info.size)].filter(Boolean).join("  ·  ")
                      )}
                    </div>
                  </div>
                  <div className="flex items-center">
                    <button className="btn icon ghost" title={t("Open in the cutter")} disabled={busy || !it.info} onClick={() => openMedia(it.path)}>
                      <Scissors {...ICON} />
                    </button>
                    <button className="btn icon ghost" title={t("Move up")} disabled={busy || i === 0} onClick={() => st().moveMergeItem(i, i - 1)}>
                      <ArrowUp {...ICON} />
                    </button>
                    <button className="btn icon ghost" title={t("Move down")} disabled={busy || i === items.length - 1} onClick={() => st().moveMergeItem(i, i + 1)}>
                      <ArrowDown {...ICON} />
                    </button>
                    <button className="btn icon ghost danger" title={t("Remove")} disabled={busy} onClick={() => st().removeMergeItem(it.id)}>
                      <Trash2 {...ICON} />
                    </button>
                  </div>
                </li>
              );
            })}
          </ol>
        </div>

        {!advanced && (
          <div className="panel flex flex-none flex-col gap-3 p-3">
            <div className="flex flex-wrap items-end gap-3">
              <div className="w-[190px]">
                <span className="field-label">{t("Method")}</span>
                <MergeMethod disabled={busy} />
              </div>
              <div className="w-[190px]">
                <span className="field-label">{t("Format")}</span>
                <select className="select" value={config.merge_container} onChange={(e) => setConfig({ merge_container: e.target.value })} disabled={busy}>
                  {CONTAINERS.map((c) => (
                    <option key={c.value} value={c.value}>
                      {c.value ? t(c.label) : t("Same as first clip")}
                    </option>
                  ))}
                </select>
              </div>
              <div className="min-w-[200px] flex-1">
                <span className="field-label">{t("Save to")}</span>
                <OutputPicker disabled={busy} />
              </div>
            </div>
            {method === "convert" && <ConvertOptions clips={clips} disabled={busy} />}
            <div className="flex items-center gap-3">
              <div className="min-w-0 flex-1">
                <CaptionOptions sound={sound} disabled={busy} />
              </div>
              {mergeButton}
            </div>
            <MergeCheck issues={issues} ready={clips.length >= 2} disabled={busy} />
          </div>
        )}
      </div>

      {advanced && (
        <aside className="sections flex w-[360px] flex-none flex-col gap-3 overflow-y-auto">
          <Section title={t("Compatibility")}>
            <div className="flex flex-col gap-3">
              <MergeMethod disabled={busy} />
              {method === "convert" && <ConvertOptions clips={clips} disabled={busy} />}
              <MergeCheck issues={issues} ready={clips.length >= 2} disabled={busy} />
            </div>
          </Section>
          <Section title={t("Output")}>
            <div className="flex flex-col gap-3">
              <div>
                <span className="field-label">{t("Keep streams")}</span>
                <div className="flex flex-wrap gap-2">
                  {(["video", "audio", "subtitles"] as const).map((k) => (
                    <Chip key={k} checked={config.merge_streams[k]} disabled={busy} onChange={(v) => setConfig({ merge_streams: { ...config.merge_streams, [k]: v } })}>
                      {k === "video" ? t("Video") : k === "audio" ? t("Audio") : t("Subtitles")}
                    </Chip>
                  ))}
                </div>
              </div>
              <div>
                <span className="field-label">{t("Container")}</span>
                <select className="select" value={config.merge_container} onChange={(e) => setConfig({ merge_container: e.target.value })} disabled={busy}>
                  {CONTAINERS.map((c) => (
                    <option key={c.value} value={c.value}>
                      {c.value ? t(c.label) : t("Same as first clip")}
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <span className="field-label">{t("Output folder")}</span>
                <OutputPicker disabled={busy} />
              </div>
              <div>
                <span className="field-label">{t("Captions")}</span>
                <CaptionOptions sound={sound} disabled={busy} />
              </div>
              <CommandPreview
                load={() => {
                  const m = buildMergeRequest();
                  return m ? ipc.planMerge(m) : null;
                }}
                deps={[items, config.merge_streams, config.merge_container, config.output_dir, config.cut_method, method, convert]}
              />
              {mergeButton}
            </div>
          </Section>
        </aside>
      )}
    </div>
  );
}

