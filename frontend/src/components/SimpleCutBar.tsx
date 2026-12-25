import { Loader2, Scissors } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { exportCut, hasSound } from "../lib/actions";
import { CONTAINERS } from "../lib/compat";
import { formatTime } from "../lib/format";
import { player } from "../lib/player";
import { TimeInput } from "./ui/TimeInput";
import { CaptionOptions } from "./CaptionOptions";
import { AddToMerge } from "./AddToMerge";
import { OutputPicker } from "./OutputPicker";
import { IssueList } from "./Issues";
import { useCutIssues } from "./ExportPanel";

export function SimpleCutBar() {
  const seg = useStore((s) => s.segments.find((x) => x.id === s.activeId) ?? s.segments[0]);
  const config = useStore((s) => s.config);
  const setConfig = useStore((s) => s.setConfig);
  const running = useStore((s) => s.running);
  const sound = useStore((s) => hasSound("cut", s));
  const st = useStore.getState;
  const { issues, blocking } = useCutIssues();
  if (!seg) return null;

  return (
    <div className="panel flex flex-none flex-col gap-3 p-3">
      <div className="flex flex-wrap items-end gap-3">
        <div className="w-[150px]">
          <button className="field-label hover:text-accent" onClick={() => player.seek(seg.start)} title={t("Seek to In point")}>
            {t("In")}
          </button>
          <TimeInput value={seg.start} disabled={!!running} onCommit={(t) => t < seg.end && st().updateSegment(seg.id, { start: st().snap(t) })} />
        </div>
        <div className="w-[150px]">
          <button className="field-label hover:text-accent" onClick={() => player.seek(seg.end)} title={t("Seek to Out point")}>
            {t("Out")}
          </button>
          <TimeInput value={seg.end} disabled={!!running} onCommit={(t) => t > seg.start && st().updateSegment(seg.id, { end: t })} />
        </div>
        <div>
          <span className="field-label">{t("Length")}</span>
          <div className="timecode flex min-h-[30px] items-center text-[13px] text-accent">{formatTime(seg.end - seg.start)}</div>
        </div>
        <span className="mx-1 h-8 w-px self-center bg-line" />
        <div className="w-[180px]">
          <span className="field-label">{t("Format")}</span>
          <select className="select" value={config.container} onChange={(e) => setConfig({ container: e.target.value })} disabled={!!running}>
            {CONTAINERS.map((c) => (
              <option key={c.value} value={c.value}>
                {t(c.label)}
              </option>
            ))}
          </select>
        </div>
        <div className="min-w-[180px] flex-1">
          <span className="field-label">{t("Save to")}</span>
          <OutputPicker disabled={!!running} />
        </div>
      </div>
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <CaptionOptions sound={sound} disabled={!!running} />
        </div>
        <AddToMerge />
        <button className="btn primary lg" onClick={() => exportCut()} disabled={!!running || blocking} title={t("Export (Ctrl/⌘+E)")}>
          {running === "cut" ? <Loader2 size={15} strokeWidth={1.5} className="spin" /> : <Scissors size={15} strokeWidth={1.5} />}
          {running === "cut" ? t("Exporting…") : t("Export cut")}
        </button>
      </div>
      <IssueList issues={issues} />
    </div>
  );
}
