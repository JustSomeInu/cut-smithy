import { Captions, Combine, FilePlus2, Scissors, Settings, X } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { pickMedia, pickMergeFiles } from "../lib/actions";
import { closeCaptions, pickCaptionVideo } from "../lib/captionActions";
import { useCaptions } from "../lib/captionStore";
import { formatBytes, formatDuration } from "../lib/format";
import { LanguageSelect } from "./LanguageSelect";
import { UpdateNotice } from "./UpdateNotice";
import { ProjectBar } from "./ProjectBar";
import type { Mode, Tab } from "../lib/types";

const ICON = { size: 14, strokeWidth: 1.5 } as const;

export function Header({ loaded, onSettings }: { loaded: boolean; onSettings: () => void }) {
  const mode = useStore((s) => s.config.mode);
  const setConfig = useStore((s) => s.setConfig);
  const updateNotice = useStore((s) => s.config.update_notice);
  const language = useStore((s) => s.config.language);
  const tab = useStore((s) => s.tab);
  const setTab = useStore((s) => s.setTab);
  const cutting = useStore((s) => s.media);
  const captioned = useCaptions((s) => s.media);
  const media = tab === "cut" ? cutting : tab === "captions" ? captioned : null;
  const tools = useStore((s) => s.tools);
  const running = useStore((s) => s.running);
  const mergeCount = useStore((s) => s.mergeItems.length);
  const closeMedia = useStore((s) => s.closeMedia);
  const ready = !!tools?.ffmpeg && !!tools?.ffprobe;

  return (
    <header className="flex-none border-b border-line bg-bg">
      <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-4 border-b border-line px-4 py-2.5">
        <div className="flex items-center gap-2.5 font-mono">
          <span className="text-[18px] leading-none text-accent">▮</span>
          <span className="text-[15px] font-bold tracking-tight">
            cut<span className="text-dim">/</span>smithy
          </span>
        </div>
        <div className="mode-toggle" role="radiogroup" aria-label={t("Interface mode")}>
          {(["simple", "advanced"] as Mode[]).map((m) => (
            <button key={m} type="button" role="radio" aria-checked={mode === m} onClick={() => setConfig({ mode: m })}>
              {m === "simple" ? t("Simple") : t("Advanced")}
            </button>
          ))}
        </div>
        <div className="flex items-center justify-end gap-2">
          {tools && (!ready || mode === "advanced") && (
            <span className={`badge ${ready ? "" : "err"}`} title={ready ? `${tools.ffmpeg?.path}\n${tools.ffprobe?.path}` : t("ffmpeg not found")}>
              {ready ? `ffmpeg ${tools.ffmpeg?.version.split("-")[0]}` : t("ffmpeg missing")}
            </span>
          )}
          <UpdateNotice on={loaded && updateNotice} />
          <LanguageSelect value={language} onChange={(language) => setConfig({ language })} />
          <button className="btn icon ghost" onClick={onSettings} title={t("Settings")}>
            <Settings {...ICON} />
          </button>
        </div>
      </div>

      <div className="flex items-center gap-2 px-4 py-2">
        <div className="segmented" role="radiogroup" aria-label={t("Workspace")}>
          {(
            [
              ["cut", t("Cut"), Scissors],
              ["merge", t("Merge"), Combine],
              ["captions", t("Captions"), Captions],
            ] as [Tab, string, typeof Scissors][]
          ).map(([t, label, Icon]) => (
            <button key={t} type="button" role="radio" aria-checked={tab === t} onClick={() => setTab(t)} className="!flex items-center gap-1.5 !px-3">
              <Icon size={13} strokeWidth={1.5} /> {label}
              {t === "merge" && mergeCount > 0 && <span className="note">{mergeCount}</span>}
            </button>
          ))}
        </div>
        <span className="mx-1 h-5 w-px bg-line" />
        {tab !== "merge" ? (
          <button className="btn" onClick={tab === "cut" ? pickMedia : pickCaptionVideo} disabled={!!running || !ready} title={t("Open a file (Ctrl/⌘+O)")}>
            <FilePlus2 {...ICON} /> {t("Open")}
          </button>
        ) : (
          <button className="btn" onClick={pickMergeFiles} disabled={!!running || !ready}>
            <FilePlus2 {...ICON} /> {t("Add clips")}
          </button>
        )}
        {media && (
          <div className="flex min-w-0 items-center gap-2">
            <span className="truncate text-[12.5px] font-semibold" title={media.path}>
              {media.name}
            </span>
            <span className="badge">{media.format_name.split(",")[0]}</span>
            <span className="badge num">{formatDuration(media.duration)}</span>
            <span className="badge num">{formatBytes(media.size)}</span>
            <button className="btn icon ghost" onClick={tab === "cut" ? closeMedia : closeCaptions} disabled={!!running} title={t("Close file")}>
              <X {...ICON} />
            </button>
          </div>
        )}
        {tab !== "captions" && <ProjectBar disabled={!!running || !ready} />}
      </div>
    </header>
  );
}
