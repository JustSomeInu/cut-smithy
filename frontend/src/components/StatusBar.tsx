import { useEffect, useState } from "react";
import { ChevronDown, ChevronUp, Copy, Square, X } from "lucide-react";
import { t, tb, tbLines, tn } from "../lib/i18n";
import type { ApiError } from "../lib/types";
import { useStore } from "../lib/store";
import { cancelExport, copyReport, prepareReport } from "../lib/actions";
import { copyText } from "../lib/clipboard";
import { basename, formatMs } from "../lib/format";
import { useCaptions } from "../lib/captionStore";
import { ResultActions } from "./ResultActions";

/** Bottom bar: job progress, cancel, and the collapsible ffmpeg log drawer. */
export function StatusBar() {
  const running = useStore((s) => s.running);
  const progress = useStore((s) => s.progress);
  const lastError = useStore((s) => s.lastError);
  const setError = useStore((s) => s.setError);
  const result = useStore((s) => s.result);
  const setResult = useStore((s) => s.setResult);
  const [copied, setCopied] = useState<ApiError | null>(null);
  const [open, setOpen] = useState(false);
  const tab = useStore((s) => s.tab);
  const editing = useStore((s) => !!s.media);
  const captioning = useCaptions((s) => s.editing);
  const advanced = useStore((s) => s.config.mode === "advanced");
  const pct = Math.round((progress?.fraction ?? 0) * 100);
  const isWarning = lastError?.code === "warnings";
  /** Details the app wrote itself, and not ffmpeg. */
  const own = isWarning || lastError?.code === "captions";
  // A failure explains itself; warnings wait until they are asked for.
  useEffect(() => {
    setOpen(!!lastError && !isWarning);
    if (lastError && !isWarning) prepareReport(lastError);
  }, [lastError, isWarning]);
  const dismiss = () => {
    setError(null);
    setResult(null);
    setOpen(false);
  };

  return (
    <footer className="flex-none border-t border-line bg-panel">
      {lastError && open && (
        <div className="max-h-[30vh] overflow-y-auto border-b border-line bg-bg px-4 py-3">
          <div className="mb-2 flex items-center gap-2">
            <span className={`badge ${isWarning ? "warn" : "err"}`}>{isWarning ? t("warnings") : t("failed")}</span>
            <span className="text-[12px] font-semibold">{tb(lastError.message)}</span>
            {!isWarning && (
              <button className="btn ml-auto" onClick={async () => setCopied((await copyReport(lastError)) ? lastError : null)} title={t("For asking for help. Leaves out file names, passwords and your home folder")}>
                <Copy size={13} strokeWidth={1.5} /> {copied === lastError ? t("Copied") : t("Copy error report")}
              </button>
            )}
            <button className={`btn icon ghost ${isWarning ? "ml-auto" : ""}`} title={t("Copy log")} onClick={() => copyText(`${lastError.message}\n\n${lastError.details ?? ""}`)}>
              <Copy size={13} strokeWidth={1.5} />
            </button>
          </div>
          <pre className="code m-0 text-muted">{(own ? tbLines(lastError.details ?? "") : lastError.details) || t("There are no details.")}</pre>
        </div>
      )}
      <div className="flex h-10 items-center gap-3 px-4">
        {running ? (
          <>
            <span className="text-[11px] font-semibold tracking-[0.12em] text-muted uppercase">{progress?.captions || running === "captions" ? t("Captions") : running === "scan" ? t("Scanning") : running === "listen" ? (tab === "captions" ? t("Captions") : t("Cut by text")) : running === "cut" ? t("Exporting") : t("Merging")}</span>
            <span className="truncate text-[12px]">
              {progress ? (progress.captions ? progress.label : tb(progress.label)) : t("Starting…")}
              {progress && progress.steps > 1 && <span className="num ml-2 text-dim">{progress.captions ? t("file {n} of {total}", { n: progress.step, total: progress.steps }) : t("step {n} of {total}", { n: progress.step, total: progress.steps })}</span>}
            </span>
            <div className="track w-[220px] flex-none">
              <div className="fill" style={{ width: `${pct}%` }} />
            </div>
            <span className="num text-[12px] text-accent">{pct}%</span>
            {progress?.speed && <span className="num text-[11px] text-dim">{progress.speed}</span>}
            <button className="btn danger ml-auto" onClick={cancelExport}>
              <Square size={11} strokeWidth={2} /> {t("Cancel")}
            </button>
          </>
        ) : lastError ? (
          <>
            <button className="flex min-w-0 items-center gap-2 text-left" onClick={() => setOpen((o) => !o)}>
              <span className={`badge ${isWarning ? "warn" : "err"}`}>{isWarning ? t("log") : t("failed")}</span>
              <span className="truncate text-[12px] text-muted">{tb(lastError.message)}</span>
              {open ? <ChevronDown size={14} strokeWidth={1.5} /> : <ChevronUp size={14} strokeWidth={1.5} />}
            </button>
            {result ? (
              <ResultActions files={result.files} captions={result.captions} onDismiss={dismiss} />
            ) : (
              <button className="btn icon ghost ml-auto" title={t("Dismiss")} aria-label={t("Dismiss")} onClick={dismiss}>
                <X size={13} strokeWidth={1.5} />
              </button>
            )}
          </>
        ) : result ? (
          <>
            <span className="badge ok">{t("saved")}</span>
            <span className="truncate text-[12px]" title={result.files.join("\n")}>
              {result.files.length === 1 ? basename(result.files[0]) : tn(result.files.length, "1 file", "{n} files")}
              <span className="num ml-2 text-dim">{formatMs(result.ms)}</span>
            </span>
            <ResultActions files={result.files} captions={result.captions} onDismiss={dismiss} />
          </>
        ) : tab === "cut" && editing ? (
          <span className="num text-[11px] text-dim">
            <span className="kbd">{t("Space")}</span> {t("play")} · <span className="kbd">I</span>/<span className="kbd">O</span> {t("in/out")}
            {advanced && (
              <>
                {" · "}
                <span className="kbd">S</span> {t("split")}
              </>
            )}
            {" · "}
            <span className="kbd">←</span>/<span className="kbd">→</span> {t("frame")}
            {advanced && (
              <>
                {" · "}
                <span className="kbd">⇧</span>+<span className="kbd">←</span>/<span className="kbd">→</span> {t("keyframe")}
              </>
            )}
          </span>
        ) : tab === "captions" && captioning ? (
          <span className="num text-[11px] text-dim">
            <span className="kbd">{t("Space")}</span> {t("play")} · <span className="kbd">I</span>/<span className="kbd">O</span> {t("start/end at the playhead")} · <span className="kbd">↑</span>/<span className="kbd">↓</span> {t("other caption")}
          </span>
        ) : null}
      </div>
    </footer>
  );
}
