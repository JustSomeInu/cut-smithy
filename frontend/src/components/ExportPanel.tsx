import { useMemo } from "react";
import { Loader2, Scissors } from "lucide-react";
import { t, tb, tn } from "../lib/i18n";
import { useStore, exportSegments } from "../lib/store";
import { buildCutRequest, exportCut, hasSound } from "../lib/actions";
import * as ipc from "../lib/ipc";
import { CONTAINERS, OPEN_GOP, containerIssues, rotateIssues, type Issue } from "../lib/compat";
import { mainVideo } from "../lib/format";
import { cutsExactly } from "../lib/config";
import { onKeyframe } from "../lib/keyframes";
import { Chip } from "./ui/Chip";
import { Segmented } from "./ui/Segmented";
import { Section } from "./ui/Section";
import { CaptionOptions } from "./CaptionOptions";
import { AddToMerge } from "./AddToMerge";
import { OutputPicker } from "./OutputPicker";
import { CommandPreview } from "./CommandPreview";
import { IssueList } from "./Issues";

/** Warnings for the current cut: container compatibility and off-keyframe starts. */
export function useCutIssues(): { issues: Issue[]; blocking: boolean } {
  const media = useStore((s) => s.media);
  const keep = useStore((s) => s.keep);
  const container = useStore((s) => s.config.container);
  const keyframes = useStore((s) => s.keyframes);
  const openGop = useStore((s) => s.openGop);
  const segments = useStore((s) => s.segments);
  const activeId = useStore((s) => s.activeId);
  const config = useStore((s) => s.config);
  const verdicts = useStore((s) => s.verdicts);
  const rotate = useStore((s) => s.rotate);
  return useMemo(() => {
    if (!media) return { issues: [], blocking: true };
    const kept = media.streams.filter((s) => keep[s.index]);
    const issues = containerIssues(media.path, container, kept);
    if (kept.some((s) => s.kind === "video" && !s.attached_pic)) issues.push(...rotateIssues(media.path, container, rotate));
    if (!kept.length) issues.push({ level: "error", text: t("No streams selected") });
    const segs = exportSegments({ segments, activeId, config });
    if (!segs.length) issues.push({ level: "error", text: t("No enabled segments") });
    const fps = mainVideo(media)?.fps ?? null;
    const exact = cutsExactly(config);
    // Exact cuts only need a word when they are not possible.
    const reasons = exact ? segs.map((_, i) => verdicts?.[i]?.reason ?? null) : [];
    if (keyframes?.length && fps) {
      const off = segs.filter((s, i) => (!exact || reasons[i]) && !onKeyframe(keyframes, s.start, fps)).length;
      if (off && exact)
        issues.push({ level: "warn", text: t("Not cut on the exact frame: {reason}. The cut starts a little earlier, at the keyframe before.", { reason: tb(reasons.find((r) => r)!) }) });
      else if (off)
        issues.push({
          level: "warn",
          text: tn(off, "An In point is between keyframes, so the cut starts at the keyframe before. Turn on snapping or step with Shift+←/→.", "{n} In points are between keyframes, so the cuts start at the keyframes before. Turn on snapping or step with Shift+←/→."),
        });
    }
    if (openGop && (!exact || reasons.some((r) => r)) && config.mode === "advanced" && config.cut_mode === "merge" && segs.slice(1).some((s) => s.start > 0))
      issues.push({ level: "warn", text: `${t(OPEN_GOP)}: ${t("use Add to Merge")}` });
    return { issues, blocking: issues.some((i) => i.level === "error") };
  }, [media, keep, container, keyframes, segments, activeId, config, openGop, verdicts, rotate]);
}

export function ExportPanel() {
  const config = useStore((s) => s.config);
  const setConfig = useStore((s) => s.setConfig);
  const running = useStore((s) => s.running);
  const segments = useStore((s) => s.segments);
  const keep = useStore((s) => s.keep);
  const media = useStore((s) => s.media);
  const rotate = useStore((s) => s.rotate);
  const sound = useStore((s) => hasSound("cut", s));
  const { issues, blocking } = useCutIssues();
  const enabledCount = segments.filter((s) => s.enabled).length;

  return (
    <Section title={t("Export")}>
      <div className="flex flex-col gap-3">
        <div>
          <span className="field-label">{t("Container")}</span>
          <select className="select" value={config.container} onChange={(e) => setConfig({ container: e.target.value })} disabled={!!running}>
            {CONTAINERS.map((c) => (
              <option key={c.value} value={c.value}>
                {t(c.label)}
              </option>
            ))}
          </select>
        </div>
        <div>
          <span className="field-label">
            {t("Segments")}<span className="dim">{t("{n} turned on", { n: enabledCount })}</span>
          </span>
          <Segmented
            full
            label={t("Segment output")}
            value={config.cut_mode}
            disabled={!!running || enabledCount < 2}
            onChange={(cut_mode) => setConfig({ cut_mode })}
            options={[
              { value: "separate", label: t("Separate files") },
              { value: "merge", label: t("Merge into one") },
            ]}
          />
        </div>
        <div>
          <span className="field-label">{t("Output folder")}</span>
          <OutputPicker disabled={!!running} />
        </div>
        <div>
          <span className="field-label">{t("Cuts")}</span>
          <Segmented
            full
            label={t("Cut method")}
            value={config.cut_method}
            disabled={!!running}
            onChange={(cut_method) => setConfig({ cut_method })}
            options={[
              { value: "exact", label: t("Exact"), title: t("Cuts on the frame you picked. Only the few frames around each cut are encoded again; the rest is copied") },
              { value: "keyframes", label: t("Keyframes only"), title: t("Encodes nothing. Segments start at the keyframe at or before the In point") },
            ]}
          />
        </div>
        {config.cut_method === "keyframes" && <Chip checked={config.snap_keyframes} onChange={(snap_keyframes) => setConfig({ snap_keyframes })} title={t("Move In points to the keyframe at or before them, so stream-copied segments start cleanly")}>
          {t("Snap In points to keyframes")}
        </Chip>}
        <div>
          <span className="field-label">{t("Captions")}</span>
          <CaptionOptions sound={sound} disabled={!!running} />
        </div>
        <IssueList issues={issues} />
        <CommandPreview
          load={() => {
            const r = buildCutRequest();
            return r ? ipc.planCut(r) : null;
          }}
          deps={[media?.path, segments, keep, rotate, config.container, config.cut_mode, config.cut_method, config.output_dir, config.mode]}
        />
        <AddToMerge />
        <button className="btn primary lg" onClick={() => exportCut()} disabled={!!running || blocking}>
          {running === "cut" ? <Loader2 size={15} strokeWidth={1.5} className="spin" /> : <Scissors size={15} strokeWidth={1.5} />}
          {running === "cut" ? t("Exporting…") : t("Export")}
        </button>
      </div>
    </Section>
  );
}
