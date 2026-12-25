import { useState } from "react";
import { Loader2, WandSparkles } from "lucide-react";
import { N, t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { autoSplit, type SplitMethod } from "../lib/actions";
import { snaps } from "../lib/config";
import { mainAudio, mainVideo } from "../lib/format";
import { NumberInput } from "./ui/NumberInput";
import { Segmented } from "./ui/Segmented";

const HINTS: Record<SplitMethod, string> = {
  scene: N("Splits wherever the picture changes abruptly. Lower the threshold to find more scenes."),
  black: N("Keeps what lies between black sections, such as ad breaks."),
  silence: N("Keeps what lies between silent sections."),
  equal: N("Divides the file into parts of the same length."),
};

/** Auto split settings, shown above the segment list. */
export function AutoSplit({ disabled }: { disabled?: boolean }) {
  const media = useStore((s) => s.media);
  const scanning = useStore((s) => s.running === "scan");
  const snapOn = useStore((s) => snaps(s.config));
  const indexing = useStore((s) => s.keyframesLoading);
  const hasVideo = !!mainVideo(media);
  const hasAudio = !!mainAudio(media);
  const [picked, setPicked] = useState<SplitMethod>("scene");
  const [threshold, setThreshold] = useState(30);
  const [minBlack, setMinBlack] = useState(0.5);
  const [level, setLevel] = useState(-35);
  const [minSilence, setMinSilence] = useState(1);
  const [minLength, setMinLength] = useState(1);
  const [parts, setParts] = useState(2);
  const available = { scene: hasVideo, black: hasVideo, silence: hasAudio, equal: true };
  const method = available[picked] ? picked : hasAudio ? "silence" : "equal";
  // Snapping needs the keyframe index.
  const waiting = snapOn && indexing;

  const run = () =>
    autoSplit({
      method,
      parts,
      minLength,
      detector:
        method === "scene"
          ? { kind: "scene", threshold: threshold / 100 }
          : method === "black"
            ? { kind: "black", min_duration: minBlack }
            : { kind: "silence", level_db: level, min_duration: minSilence },
    });

  return (
    <div className="mb-3 flex flex-col gap-3 rounded-xs border border-line-strong bg-bg p-3">
      <Segmented
        full
        label={t("Auto split method")}
        value={method}
        disabled={disabled}
        onChange={setPicked}
        options={[
          { value: "scene", label: t("Scenes"), disabled: !available.scene },
          { value: "black", label: t("Black"), disabled: !available.black },
          { value: "silence", label: t("Silence"), disabled: !available.silence },
          { value: "equal", label: t("Equal") },
        ]}
      />
      <div className="grid grid-cols-2 gap-2">
        {method === "scene" && <NumberInput label={t("Threshold")} unit="%" value={threshold} min={1} max={100} step={5} disabled={disabled} onChange={setThreshold} />}
        {method === "black" && <NumberInput label={t("Shortest black")} unit="s" value={minBlack} min={0.1} max={60} step={0.1} disabled={disabled} onChange={setMinBlack} />}
        {method === "silence" && (
          <>
            <NumberInput label={t("Quieter than")} unit="dB" value={level} min={-90} max={0} step={5} disabled={disabled} onChange={setLevel} />
            <NumberInput label={t("Shortest silence")} unit="s" value={minSilence} min={0.1} max={60} step={0.1} disabled={disabled} onChange={setMinSilence} />
          </>
        )}
        {method === "equal" ? (
          <NumberInput label={t("Parts")} value={parts} min={2} max={200} step={1} disabled={disabled} onChange={(n) => setParts(Math.round(n))} />
        ) : (
          <NumberInput label={t("Shortest segment")} unit="s" value={minLength} min={0} max={3600} step={0.5} disabled={disabled} onChange={setMinLength} />
        )}
      </div>
      <p className="m-0 text-[11px] text-dim">{t(HINTS[method])} {t("This replaces the current segments and can be undone.")}</p>
      <button className="btn" onClick={run} disabled={disabled || waiting}>
        {scanning ? <Loader2 size={13} strokeWidth={1.5} className="spin" /> : <WandSparkles size={13} strokeWidth={1.5} />}
        {scanning ? t("Scanning…") : waiting ? t("Indexing keyframes…") : method === "equal" ? t("Split") : t("Scan and split")}
      </button>
    </div>
  );
}
