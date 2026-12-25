import { RefreshCw } from "lucide-react";
import { formatFps } from "../lib/format";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { convertChoices, convertTarget, type Issue } from "../lib/compat";
import type { MediaInfo, MergeItem, Quality } from "../lib/types";
import { Segmented } from "./ui/Segmented";
import { IssueList } from "./Issues";

/** Choice between a lossless join and converting the clips to one format. */
export function MergeMethod({ disabled }: { disabled?: boolean }) {
  const method = useStore((s) => s.mergeMethod);
  const setMethod = useStore((s) => s.setMergeMethod);
  return (
    <Segmented
      full
      label={t("Join method")}
      value={method}
      disabled={disabled}
      onChange={setMethod}
      options={[
        { value: "copy", label: t("Lossless"), title: t("Copy the streams as they are; clips must match") },
        { value: "convert", label: t("Convert"), title: t("Re-encode every clip to H.264 and AAC with the same size and frame rate") },
      ]}
    />
  );
}

/** Size, frame rate and quality for converting. */
export function ConvertOptions({ clips, disabled }: { clips: (MergeItem & { info: MediaInfo })[]; disabled?: boolean }) {
  const convert = useStore((s) => s.mergeConvert);
  const set = useStore((s) => s.setMergeConvert);
  const video = useStore((s) => s.config.merge_streams.video);
  const { sizes, rates } = convertChoices(clips);
  const auto = convertTarget(clips, { ...convert, size: null, fps: null });
  const size = convert.size && `${convert.size.width}x${convert.size.height}`;
  if (!video) return null;
  return (
    <div className="grid grid-cols-3 gap-2">
      <div>
        <span className="field-label">{t("Size")}</span>
        <select
          className="select"
          aria-label={t("Size")}
          title={t("Clips of another shape get black bars")}
          value={size ?? ""}
          disabled={disabled}
          onChange={(e) => {
            const [width, height] = e.target.value.split("x").map(Number);
            set({ size: width && height ? { width, height } : null });
          }}
        >
          <option value="">{t("{size} (first clip)", { size: `${auto.width}×${auto.height}` })}</option>
          {(size && !sizes.includes(size) ? [size, ...sizes] : sizes).map((s) => (
            <option key={s} value={s}>
              {s.replace("x", "×")}
            </option>
          ))}
        </select>
      </div>
      <div>
        <span className="field-label">{t("Frame rate")}</span>
        <select className="select" aria-label={t("Frame rate")} value={convert.fps ?? ""} disabled={disabled} onChange={(e) => set({ fps: Number(e.target.value) || null })}>
          <option value="">{t("{size} (first clip)", { size: formatFps(auto.fps) })}</option>
          {(convert.fps && !rates.includes(convert.fps) ? [convert.fps, ...rates] : rates).map((r) => (
            <option key={r} value={r}>
              {formatFps(r)}
            </option>
          ))}
        </select>
      </div>
      <div>
        <span className="field-label">{t("Quality")}</span>
        <select className="select" aria-label={t("Quality")} value={convert.quality} disabled={disabled} onChange={(e) => set({ quality: e.target.value as Quality })}>
          <option value="high">{t("High")}</option>
          <option value="balanced">{t("Balanced")}</option>
          <option value="small">{t("Small file")}</option>
        </select>
      </div>
    </div>
  );
}

/** Compatibility result, with a way out when a lossless join is impossible. */
export function MergeCheck({ issues, ready, disabled }: { issues: Issue[]; ready: boolean; disabled?: boolean }) {
  const method = useStore((s) => s.mergeMethod);
  const setMethod = useStore((s) => s.setMergeMethod);
  const ok = method === "copy" ? t("The clips match and are joined without quality loss") : t("Every clip is converted to one format (H.264 and AAC)");
  return (
    <div className="flex flex-col items-start gap-2">
      <div className="max-h-[180px] w-full overflow-y-auto">
        <IssueList issues={issues} okText={ready ? ok : t("Add at least two clips")} />
      </div>
      {method === "copy" && ready && issues.length > 0 && (
        <button className="btn" onClick={() => setMethod("convert")} disabled={disabled}>
          <RefreshCw size={13} strokeWidth={1.5} /> {t("Convert to one format")}
        </button>
      )}
    </div>
  );
}
