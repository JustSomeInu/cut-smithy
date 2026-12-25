import { Download } from "lucide-react";
import { N, languageName, t, tb } from "../lib/i18n";
import { useStore } from "../lib/store";
import * as ipc from "../lib/ipc";
import { chooseModel, declineModel, downloadModel, turnOff } from "../lib/captions";
import type { SpeechModel } from "../lib/types";
import { Chip } from "./ui/Chip";

const MAIN: [string, string][] = [
  ["", N("Language: automatic")],
  ["de", N("German")],
  ["en", N("English")],
];

const MODELS: Record<string, string> = { small: N("Small"), medium: N("Medium"), large: N("Large (turbo)") };

const megabytes = (m: SpeechModel) => `${Math.round(m.size / 1e6)} MB`;

/** Captions for the next export. `sound`: whether the result will have any. */
export function CaptionOptions({ sound, disabled }: { sound: boolean; disabled?: boolean }) {
  const c = useStore((s) => s.config.captions);
  const advanced = useStore((s) => s.config.mode === "advanced");
  const setCaptions = useStore((s) => s.setCaptions);
  const speech = useStore((s) => s.speech);
  const ask = useStore((s) => s.speechAsk);
  if (!speech) return null;
  const name = new Map(speech.languages);
  const more = speech.languages.filter(([code]) => (advanced ? !MAIN.some(([m]) => m === code) : code === c.language && !MAIN.some(([m]) => m === code)));
  const chosen = speech.models.find((m) => m.id === c.model);
  const wanted = ask && speech.models.find((m) => m.id === ask.id);
  const off = disabled || !!speech.problem || !sound;
  const on = c.enabled && !off;
  const why = speech.problem ? tb(speech.problem) : (sound ? t("Turns the speech into subtitles. This happens on this computer; no sound leaves it") : t("There is no sound to turn into text"));

  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Chip checked={(c.enabled || !!ask?.on) && !speech.problem} disabled={off} title={why} onChange={(v) => (v ? chooseModel(c.model, true) : turnOff())}>
          {t("Create captions")}
        </Chip>
        {(c.enabled || advanced) && (
          <div className="w-[200px]">
            <select
              className="select"
              aria-label={t("Spoken language")}
              title={t("Language spoken in the video")}
              value={c.language ?? ""}
              disabled={!on}
              onChange={(e) => setCaptions({ language: e.target.value || null })}
            >
              {[...MAIN, ...more].map(([code]) => (
                <option key={code} value={code}>
                  {name.has(code) && !MAIN.some(([m]) => m === code) ? languageName(code, name.get(code)!) : t(MAIN.find(([m]) => m === code)?.[1] ?? code)}
                </option>
              ))}
            </select>
          </div>
        )}
        {!advanced && on && <span className="text-[11px] text-muted">{t("Saved as an .srt file next to the video")}</span>}
      </div>
      {ask && wanted && (
        <div className="flex flex-wrap items-center gap-2 text-[12px]" role="status">
          <span>
            {ask.bytes == null ? t("Needs a one-time download ({size}).", { size: megabytes(wanted) }) : t("Downloading the speech model… {n}%", { n: Math.floor((ask.bytes / wanted.size) * 100) })}
          </span>
          {ask.bytes == null && (
            <button className="btn" onClick={downloadModel}>
              <Download size={13} strokeWidth={1.5} /> {t("Download")}
            </button>
          )}
          <button className="btn ghost" onClick={() => (ask.bytes == null ? declineModel() : ipc.cancelModelDownload())}>
            {ask.bytes == null ? t("Not now") : t("Cancel")}
          </button>
        </div>
      )}
      {advanced && on && (
        <>
          <select className="select" aria-label={t("Speech model")} title={t("A larger model makes fewer mistakes and takes longer")} value={c.model} disabled={ask?.bytes != null} onChange={(e) => chooseModel(e.target.value, false)}>
            {speech.models.map((m) => (
              <option key={m.id} value={m.id}>
                {m.installed ? t("Model: {name}", { name: t(MODELS[m.id] ?? m.name) }) : t("Model: {name} (download of {size})", { name: t(MODELS[m.id] ?? m.name), size: megabytes(m) })}
              </option>
            ))}
          </select>
          <div className="flex flex-wrap gap-2">
            <Chip checked={c.file} onChange={(file) => setCaptions({ file, track: c.track || !file })}>
              {t(".srt file")}
            </Chip>
            <Chip checked={c.track} onChange={(track) => setCaptions({ track, file: c.file || !track })} title={t("MP4, MOV, MKV and WebM can hold it; other formats get an .srt file")}>
              {t("Track in the video")}
            </Chip>
            <Chip checked={c.translate} disabled={!chosen?.translates} onChange={(translate) => setCaptions({ translate })} title={chosen?.translates ? undefined : t("This speech model cannot translate")}>
              {t("Translate to English")}
            </Chip>
          </div>
        </>
      )}
    </div>
  );
}
