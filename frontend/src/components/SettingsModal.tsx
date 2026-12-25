import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Check, Download, FolderOpen, Loader2, RefreshCw, X } from "lucide-react";
import { N, t, tn } from "../lib/i18n";
import { useStore } from "../lib/store";
import * as ipc from "../lib/ipc";
import { ACCENT_PRESETS, normalizeHex } from "../lib/accent";
import { flushSession } from "../lib/session";
import { toolProgress } from "../lib/tools";
import type { ToolInfo } from "../lib/types";
import { Chip } from "./ui/Chip";
import { Segmented } from "./ui/Segmented";
import { OutputPicker } from "./OutputPicker";

const SHORTCUTS: [string, string][] = [
  [N("Space"), N("Play / pause")],
  ["I / O", N("Set In / Out point")],
  ["S", N("Split segment at playhead (Advanced)")],
  ["C", N("Save the current frame as PNG")],
  ["← / →", N("Previous / next frame")],
  ["⇧ ← / →", N("Previous / next keyframe")],
  ["⌥ ← / →", N("Back / forward 1 second")],
  [N("Home / End"), N("Jump to start / end")],
  [N("Del"), N("Delete selected segment (Advanced)")],
  [N("Ctrl/⌘ Z"), N("Undo segment or merge list edit (add ⇧ to redo)")],
  [N("Ctrl/⌘ O"), N("Open file")],
  [N("Ctrl/⌘ S"), N("Save project (add ⇧ to save as)")],
  [N("Ctrl/⌘ ⇧ O"), N("Open project")],
  [N("Ctrl/⌘ E"), N("Export / merge")],
];

/** Where a tool was found. */
const SOURCES: Record<string, string> = {
  custom: N("own folder"),
  downloaded: N("downloaded"),
  bundled: N("part of the app"),
  system: N("installed"),
};

/** Languages are named in themselves, so that they are found in any language. */
const SELF = { en: N("English"), de: "Deutsch" };

function ToolRow({ name, info }: { name: string; info: ToolInfo | null }) {
  return (
    <div className="flex items-start gap-3 rounded-xs border border-line px-3 py-2">
      <span className={`badge mt-0.5 ${info ? "ok" : "err"}`}>{info ? t("found") : t("missing")}</span>
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="num text-[12px] font-semibold">{name}</span>
          {info && <span className="num text-[11px] text-muted">{info.version}</span>}
          {info && <span className="badge dim">{t(SOURCES[info.source] ?? info.source)}</span>}
        </div>
        {info && <div className="num truncate text-[11px] text-dim" title={info.path}>{info.path}</div>}
      </div>
    </div>
  );
}

export function SettingsModal({ onClose }: { onClose: () => void }) {
  const config = useStore((s) => s.config);
  const setConfig = useStore((s) => s.setConfig);
  const tools = useStore((s) => s.tools);
  const setTools = useStore((s) => s.setTools);
  const notify = useStore((s) => s.notify);
  const [hex, setHex] = useState(config.accent);
  const [busy, setBusy] = useState<"scan" | "download" | null>(null);
  const [dl, setDl] = useState<string | null>(null);

  useEffect(() => setHex(config.accent), [config.accent]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const when = config.when_finished;
  const setWhen = (patch: Partial<typeof when>) => setConfig({ when_finished: { ...when, ...patch } });

  const setAccent = (value: string) => {
    const n = normalizeHex(value);
    if (n) setConfig({ accent: n });
  };

  const rescan = async (patch?: { ffmpeg_dir: string | null }) => {
    setBusy("scan");
    try {
      if (patch) {
        // The backend reads the custom folder from config.json: save before scanning.
        const next = { ...useStore.getState().config, ...patch };
        setConfig(patch);
        await ipc.putConfig(next);
      }
      setTools(await ipc.toolsStatus(true));
    } catch (e) {
      notify(ipc.errorMessage(e), "error");
    } finally {
      setBusy(null);
    }
  };

  const chooseFolder = async () => {
    const dir = await open({ title: t("Folder with ffmpeg"), directory: true, multiple: false, defaultPath: config.ffmpeg_dir ?? undefined });
    if (typeof dir === "string") await rescan({ ffmpeg_dir: dir });
  };

  const forget = async () => {
    try {
      await flushSession();
      const n = await ipc.clearSessions();
      notify(n ? tn(n, "Forgot the segments of 1 video", "Forgot the segments of {n} videos") : t("Nothing was remembered"), "ok");
    } catch (e) {
      notify(ipc.errorMessage(e), "error");
    }
  };

  const download = async () => {
    setBusy("download");
    const off = await ipc.onDownloadProgress((p) =>
      setDl(toolProgress(p)),
    );
    try {
      setTools(await ipc.downloadTools());
      notify(t("ffmpeg downloaded and ready."), "ok");
    } catch (e) {
      notify(ipc.errorMessage(e), "error");
    } finally {
      off();
      setBusy(null);
      setDl(null);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-bg/80" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="panel sections flex max-h-[88vh] w-[600px] flex-col" role="dialog" aria-label={t("Settings")}>
        <div className="flex items-center border-b border-line px-5 py-3">
          <h2 className="m-0 text-[12px] font-semibold tracking-[0.16em] uppercase">{t("Settings")}</h2>
          <button className="btn icon ghost ml-auto" onClick={onClose} aria-label={t("Close")}>
            <X size={14} strokeWidth={1.5} />
          </button>
        </div>
        <div className="flex flex-col gap-6 overflow-y-auto p-5">
          <section>
            <div className="panel-head">
              <span className="idx" />
              <h2>{t("Language")}</h2>
            </div>
            <Segmented
              label={t("Language")}
              value={config.language}
              onChange={(language) => setConfig({ language })}
              options={[
                { value: "auto", label: t("Automatic") },
                { value: "en", label: SELF.en },
                { value: "de", label: SELF.de },
              ]}
            />
            <div className="mt-2">
              <Chip checked={config.update_notice} onChange={(update_notice) => setConfig({ update_notice })} title={t("Asks GitHub once at each start. Nothing is installed.")}>
                {t("Tell me about new versions")}
              </Chip>
            </div>
          </section>

          <section>
            <div className="panel-head">
              <span className="idx" />
              <h2>{t("Accent color")}</h2>
            </div>
            <div className="flex flex-wrap items-center gap-2.5" role="radiogroup" aria-label={t("Accent presets")}>
              {ACCENT_PRESETS.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  role="radio"
                  aria-checked={config.accent === p.hex}
                  className="swatch"
                  style={{ background: p.hex }}
                  title={t(p.label)}
                  onClick={() => setAccent(p.hex)}
                >
                  {config.accent === p.hex && <Check size={14} strokeWidth={2.5} className="absolute inset-0 m-auto" style={{ color: "var(--accent-ink)" }} />}
                </button>
              ))}
              <span className="mx-1 h-6 w-px bg-line" />
              <label className="swatch overflow-hidden" title={t("Pick a custom color")} style={{ background: config.accent }}>
                <input type="color" className="absolute inset-0 cursor-pointer opacity-0" value={config.accent} onChange={(e) => setAccent(e.target.value)} />
              </label>
              <input
                className="input w-[110px]"
                value={hex}
                spellCheck={false}
                onChange={(e) => setHex(e.target.value)}
                onBlur={() => (normalizeHex(hex) ? setAccent(hex) : setHex(config.accent))}
                onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                aria-label={t("Custom accent hex")}
              />
            </div>
          </section>

          <section>
            <div className="panel-head">
              <span className="idx" />
              <h2>{t("Media engine")}</h2>
              {busy === "scan" && <Loader2 size={12} strokeWidth={1.5} className="spin text-accent" />}
            </div>
            <div className="flex flex-col gap-2">
              <ToolRow name="ffmpeg" info={tools?.ffmpeg ?? null} />
              <ToolRow name="ffprobe" info={tools?.ffprobe ?? null} />
              {config.ffmpeg_dir && (
                <button className="num cursor-pointer truncate text-left text-[11px] text-muted hover:text-text" onClick={chooseFolder} disabled={!!busy} title={config.ffmpeg_dir}>
                  {t("Custom folder: {dir}", { dir: config.ffmpeg_dir })}
                </button>
              )}
              {dl && <div className="num text-[11px] text-accent">{dl}</div>}
              <div className="flex flex-wrap gap-2">
                <button className="btn" onClick={chooseFolder} disabled={!!busy}>
                  <FolderOpen size={13} strokeWidth={1.5} /> {t("Choose folder…")}
                </button>
                {config.ffmpeg_dir && (
                  <button className="btn ghost" onClick={() => rescan({ ffmpeg_dir: null })} disabled={!!busy}>
                    {t("Use automatic detection")}
                  </button>
                )}
                <button className="btn ghost" onClick={() => rescan()} disabled={!!busy}>
                  <RefreshCw size={13} strokeWidth={1.5} /> {t("Re-scan")}
                </button>
                {tools?.download_supported && (
                  <button className="btn" onClick={download} disabled={!!busy} title={tools.managed_dir}>
                    {busy === "download" ? <Loader2 size={13} strokeWidth={1.5} className="spin" /> : <Download size={13} strokeWidth={1.5} />}
                    {tools.ffmpeg?.source === "downloaded" ? t("Update download") : t("Download ffmpeg")}
                  </button>
                )}
              </div>
              <p className="m-0 text-[11px] text-dim">{t("Lookup order: custom folder → downloaded → bundled with the app → PATH → common install locations.")}</p>
            </div>
          </section>

          <section>
            <div className="panel-head">
              <span className="idx" />
              <h2>{t("Defaults")}</h2>
            </div>
            <div className="flex flex-col gap-3">
              <div>
                <span className="field-label">{t("Output folder")}</span>
                <OutputPicker />
              </div>
              <Chip checked={config.waveform} onChange={(waveform) => setConfig({ waveform })}>
                {t("Show the audio waveform on the timeline")}
              </Chip>
              <div className="flex flex-wrap items-center gap-2">
                <Chip checked={config.restore_sessions} onChange={(restore_sessions) => setConfig({ restore_sessions })}>
                  {t("Restore segments when a video is reopened")}
                </Chip>
                <button className="btn ghost" onClick={forget} title={t("Forget the segments and waveforms of every video. Project files are not touched.")}>
                  {t("Clear remembered")}
                </button>
              </div>
            </div>
          </section>

          {config.mode === "advanced" && (
            <section>
              <div className="panel-head">
                <span className="idx" />
                <h2>{t("When finished")}</h2>
              </div>
              <div className="flex flex-wrap gap-2">
                <Chip checked={when.sound} onChange={(sound) => setWhen({ sound })}>
                  {t("Play a sound")}
                </Chip>
                <Chip checked={when.open_folder} onChange={(open_folder) => setWhen({ open_folder })}>
                  {t("Open the folder")}
                </Chip>
                <Chip checked={when.sleep} onChange={(sleep) => setWhen({ sleep })} title={t("After a countdown of 30 seconds, and only if nothing failed or was cancelled")}>
                  {t("Put the computer to sleep")}
                </Chip>
              </div>
            </section>
          )}

          <section>
            <div className="panel-head">
              <span className="idx" />
              <h2>{t("Keyboard")}</h2>
            </div>
            <dl className="m-0 grid grid-cols-[110px_1fr] gap-x-4 gap-y-1.5">
              {SHORTCUTS.map(([k, v]) => (
                <div key={k} className="contents">
                  <dt className="num text-[11px] text-text">{t(k)}</dt>
                  <dd className="m-0 text-[12px] text-muted">{t(v)}</dd>
                </div>
              ))}
            </dl>
          </section>
        </div>
      </div>
    </div>
  );
}
