import { Download, FilePlus2, Loader2, Settings, Wrench } from "lucide-react";
import { useState } from "react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import * as ipc from "../lib/ipc";
import { toolProgress } from "../lib/tools";

export function DropZone({ title, hint, onClick, loading }: { title: string; hint: string; onClick: () => void; loading?: boolean }) {
  return (
    <button
      className="flex flex-1 cursor-pointer flex-col items-center justify-center gap-3 rounded-xs border border-dashed border-line-strong text-muted transition-colors hover:border-accent hover:text-text"
      onClick={onClick}
      disabled={loading}
    >
      {loading ? <Loader2 size={30} strokeWidth={1.3} className="spin text-accent" /> : <FilePlus2 size={30} strokeWidth={1.3} />}
      <span className="text-[12px] font-semibold tracking-[0.16em] uppercase">{title}</span>
      <span className="num text-[11px] text-dim">{hint}</span>
    </button>
  );
}

/** Shown instead of the workspace when ffmpeg/ffprobe are missing. */
export function SetupCard({ onSettings }: { onSettings: () => void }) {
  const tools = useStore((s) => s.tools);
  const setTools = useStore((s) => s.setTools);
  const notify = useStore((s) => s.notify);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<string | null>(null);

  const download = async () => {
    setBusy(true);
    const off = await ipc.onDownloadProgress((p) =>
      setProgress(toolProgress(p)),
    );
    try {
      setTools(await ipc.downloadTools());
      notify(t("ffmpeg is ready."), "ok");
    } catch (e) {
      notify(ipc.errorMessage(e), "error");
    } finally {
      off();
      setBusy(false);
      setProgress(null);
    }
  };

  const rescan = async () => {
    setBusy(true);
    try {
      setTools(await ipc.toolsStatus(true));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-1 items-center justify-center">
      <div className="panel flex w-[520px] flex-col gap-4 p-6">
        <div className="flex items-center gap-3">
          <Wrench size={20} strokeWidth={1.5} className="text-accent" />
          <h2 className="m-0 text-[14px] font-semibold">{t("ffmpeg is required")}</h2>
        </div>
        <p className="m-0 text-[12px] text-muted">
          {tools?.ffmpeg || tools?.ffprobe
            ? t("Cut Smithy needs two free tools to work with video, and {name} was not found on this computer.", { name: tools.ffmpeg ? "ffprobe" : "ffmpeg" })
            : t("Cut Smithy needs two free tools to work with video, ffmpeg and ffprobe, which were not found on this computer.")}
        </p>
        {tools?.download_supported && (
          <p className="m-0 text-[12px] text-muted">
            {t("The app can download them (about 80 to 150 MB). If you already have them, choose their folder.")}
          </p>
        )}
        {progress && <div className="num text-[11px] text-accent">{progress}</div>}
        <div className="flex flex-wrap gap-2">
          {tools?.download_supported && (
            <button className="btn primary" onClick={download} disabled={busy} title={tools.managed_dir}>
              {busy ? <Loader2 size={14} strokeWidth={1.5} className="spin" /> : <Download size={14} strokeWidth={1.5} />} {t("Download ffmpeg")}
            </button>
          )}
          <button className="btn" onClick={onSettings} disabled={busy}>
            <Settings size={14} strokeWidth={1.5} /> {t("Choose folder…")}
          </button>
          <button className="btn ghost" onClick={rescan} disabled={busy}>
            {t("Re-scan")}
          </button>
        </div>
      </div>
    </div>
  );
}
