import { useState } from "react";
import { Captions, FileText, Loader2, Replace, RotateCcw, Save } from "lucide-react";
import { t, tb, tn } from "../lib/i18n";
import { useStore } from "../lib/store";
import { useCaptions } from "../lib/captionStore";
import { createCaptions, effectiveHow, exportCaptions, isDirty, openCaptions, pickCaptionFile, pickCaptionVideo, replaceAll, shift } from "../lib/captionActions";
import { basename, mainAudio, mainVideo, parseTime } from "../lib/format";
import type { CaptionHow, CaptionStyle, MediaInfo } from "../lib/types";
import { CaptionList } from "./CaptionList";
import { ModelChoice, ModelQuestion, SpokenLanguage } from "./CaptionOptions";
import { CaptionPlayer } from "./CaptionPlayer";
import { CaptionStrip } from "./CaptionStrip";
import { DropZone } from "./EmptyState";
import { OutputPicker } from "./OutputPicker";
import { Chip } from "./ui/Chip";
import { Section } from "./ui/Section";
import { Segmented } from "./ui/Segmented";

const ICON = { size: 13, strokeWidth: 1.5 } as const;

/** Correct the captions of a finished video. */
export function CaptionView() {
  const media = useCaptions((s) => s.media);
  const loading = useCaptions((s) => s.loading);
  const editing = useCaptions((s) => s.editing);
  const cutting = useStore((s) => s.media);
  const [again, setAgain] = useState(false);

  if (!media)
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3 p-3">
        <DropZone title={t("Drop a video to edit its captions")} hint={t("or click to browse · its captions are opened with it")} onClick={pickCaptionVideo} loading={loading} />
        {cutting && (
          <button className="btn lg" onClick={() => openCaptions(cutting.path)} disabled={loading}>
            <span className="truncate normal-case">{t("Use the video from Cut: {name}", { name: cutting.name })}</span>
          </button>
        )}
      </div>
    );

  return (
    <div className="flex min-h-0 flex-1 gap-3 p-3">
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <CaptionPlayer media={media} />
        {editing && <CaptionStrip duration={media.duration} />}
      </div>
      <aside className="sections flex w-[380px] flex-none flex-col gap-3">
        {!editing || again ? <Start key={media.path} media={media} onBack={editing ? () => setAgain(false) : undefined} onDone={() => setAgain(false)} /> : <Edit media={media} onAgain={() => setAgain(true)} />}
      </aside>
    </div>
  );
}

function Start({ media, onBack, onDone }: { media: MediaInfo; onBack?: () => void; onDone: () => void }) {
  const running = useStore((s) => !!s.running);
  const speech = useStore((s) => s.speech);
  const asking = useStore((s) => !!s.speechAsk);
  const advanced = useStore((s) => s.config.mode === "advanced");
  const c = useStore((s) => s.config.captions);
  const setCaptions = useStore((s) => s.setCaptions);
  const sound = !!mainAudio(media);
  const off = running || !sound || !speech || !!speech.problem;
  const chosen = speech?.models.find((m) => m.id === c.model);
  /** The old list stays until there is a new one. */
  const then = async (work: () => Promise<unknown>) => {
    const before = useCaptions.getState().cues;
    await work();
    if (useCaptions.getState().cues !== before) onDone();
  };
  return (
    <Section title={t("Captions")} className="overflow-y-auto">
      <div className="flex flex-col gap-3">
        <p className="m-0 text-[12px] text-muted">{onBack ? t("New captions take the place of those that are open. A saved file stays as it is.") : t("No captions were found for this video. How should they begin?")}</p>
        <SpokenLanguage disabled={off} />
        {advanced && <ModelChoice disabled={off} forText />}
        {advanced && (
          <div>
            <Chip checked={c.translate} disabled={off || !chosen?.translates} onChange={(translate) => setCaptions({ translate })} title={chosen?.translates ? undefined : t("This speech model cannot translate")}>
              {t("Translate to English")}
            </Chip>
          </div>
        )}
        <ModelQuestion forText />
        <button className="btn primary lg" onClick={() => then(createCaptions)} disabled={off || asking} title={t("Turns the speech into subtitles. This happens on this computer; no sound leaves it")}>
          <Captions size={15} strokeWidth={1.5} /> {t("Create from speech")}
        </button>
        {!sound && <p className="m-0 text-[12px] text-warn">{t("There is no sound to turn into text")}</p>}
        {speech?.problem && <p className="m-0 text-[12px] text-warn">{tb(speech.problem)}</p>}
        <button className="btn" onClick={() => then(pickCaptionFile)} disabled={running}>
          <FileText {...ICON} /> {t("Open caption file…")}
        </button>
        {!onBack && (
          <button className="btn ghost" onClick={() => useCaptions.getState().start([], { language: c.language ?? "und", origin: null })} disabled={running}>
            {t("Write them by hand")}
          </button>
        )}
        {onBack && (
          <button className="btn ghost" onClick={onBack}>
            {t("Keep the captions that are there")}
          </button>
        )}
      </div>
    </Section>
  );
}

function Edit({ media, onAgain }: { media: MediaInfo; onAgain: () => void }) {
  const count = useCaptions((s) => s.cues.length);
  const dirty = useCaptions(isDirty);
  const running = useStore((s) => !!s.running);
  const advanced = useStore((s) => s.config.mode === "advanced");
  const [tools, setTools] = useState(false);
  return (
    <>
      <section className="panel flex min-h-0 flex-1 flex-col overflow-hidden">
        <div className="flex flex-none items-center gap-2 border-b border-line py-2 pr-2 pl-3">
          <span className="text-[12px] text-muted">{tn(count, "1 caption", "{n} captions")}</span>
          {dirty && <span className="badge warn">{t("not saved")}</span>}
          <span className="ml-auto" />
          {advanced && (
            <button className="btn icon ghost" onClick={() => setTools(!tools)} aria-pressed={tools} title={t("Change all captions: replace words, move all")} aria-label={t("Change all captions: replace words, move all")}>
              <Replace {...ICON} className={tools ? "text-accent" : ""} />
            </button>
          )}
          <button className="btn icon ghost" onClick={onAgain} disabled={running} title={t("Create the captions again or open another file")} aria-label={t("Create the captions again or open another file")}>
            <RotateCcw {...ICON} />
          </button>
        </div>
        {advanced && tools && <Tools disabled={running} />}
        <CaptionList />
      </section>
      <SavePanel media={media} />
    </>
  );
}

/** Changes to all captions at once. */
function Tools({ disabled }: { disabled: boolean }) {
  const [find, setFind] = useState("");
  const [by, setBy] = useState("");
  const [seconds, setSeconds] = useState("0.5");
  const amount = parseTime(seconds);
  return (
    <div className="flex flex-none flex-col gap-2 border-b border-line p-3">
      <form
        className="flex gap-1"
        onSubmit={(e) => {
          e.preventDefault();
          replaceAll(find, by);
        }}
      >
        <input className="input min-w-0" value={find} onChange={(e) => setFind(e.target.value)} placeholder={t("Find")} aria-label={t("Find")} spellCheck={false} />
        <input className="input min-w-0" value={by} onChange={(e) => setBy(e.target.value)} placeholder={t("Replace with")} aria-label={t("Replace with")} spellCheck={false} />
        <button className="btn flex-none !px-2.5" type="submit" disabled={disabled || !find.trim()} title={t("Replace in all captions, whether written large or small")}>
          {t("Replace")}
        </button>
      </form>
      <div className="flex items-center gap-1 text-[12px] text-muted">
        <span className="mr-auto">{t("Move all by seconds")}</span>
        <input className="input !w-[64px]" value={seconds} onChange={(e) => setSeconds(e.target.value)} aria-label={t("Move all by seconds")} />
        <button className="btn !px-2.5" disabled={disabled || !amount} onClick={() => shift(-amount!)}>
          {t("Earlier")}
        </button>
        <button className="btn !px-2.5" disabled={disabled || !amount} onClick={() => shift(amount!)}>
          {t("Later")}
        </button>
      </div>
    </div>
  );
}

function SavePanel({ media }: { media: MediaInfo }) {
  const running = useStore((s) => s.running);
  const advanced = useStore((s) => s.config.mode === "advanced");
  const style = useStore((s) => s.config.caption_style);
  const setConfig = useStore((s) => s.setConfig);
  const empty = useCaptions((s) => !s.cues.some((c) => c.text.trim()));
  const origin = useCaptions((s) => s.origin);
  const setHow = useCaptions((s) => s.setHow);
  const how = useCaptions((s) => effectiveHow(s.how, advanced, media));
  const setStyle = (patch: Partial<CaptionStyle>) => setConfig({ caption_style: { ...style, ...patch } });
  const target = origin?.kind === "file" && /\.srt$/i.test(origin.path) ? basename(origin.path) : null;
  const hint: Record<CaptionHow, string> = {
    file: target ? t("Saves the changes to {name}.", { name: target }) : t("Saves an .srt file next to the video. Most players and video sites can use it."),
    burn: t("Makes a new video in which the captions are always visible. The picture is encoded again, which takes a while."),
    track: t("Makes a copy of the video with captions that can be switched on and off. Nothing is encoded again."),
  };
  return (
    <section className="panel flex flex-none flex-col gap-3 p-3">
      <Segmented
        full
        label={t("How to save")}
        value={how}
        disabled={!!running || !mainVideo(media)}
        onChange={setHow}
        options={[
          { value: "file", label: t("Caption file") },
          { value: "burn", label: t("In the picture") },
          ...(advanced ? [{ value: "track" as const, label: t("Track") }] : []),
        ]}
      />
      <p className="m-0 text-[12px] text-muted">{hint[how]}</p>
      {how === "burn" && advanced && (
        <div className="flex flex-wrap gap-2">
          <Segmented
            label={t("Letter size")}
            value={style.size}
            disabled={!!running}
            onChange={(size) => setStyle({ size })}
            options={[
              { value: "small", label: "S", title: t("Small") },
              { value: "medium", label: "M", title: t("Medium") },
              { value: "large", label: "L", title: t("Large") },
            ]}
          />
          <Chip checked={style.top} disabled={!!running} onChange={(top) => setStyle({ top })}>
            {t("At the top")}
          </Chip>
          <Chip checked={style.box} disabled={!!running} onChange={(box) => setStyle({ box })} title={t("On a dark box and not with an outline")}>
            {t("Dark box")}
          </Chip>
        </div>
      )}
      {how !== "file" && <OutputPicker disabled={!!running} />}
      <button className="btn primary lg" onClick={exportCaptions} disabled={!!running || empty}>
        {running === "captions" ? <Loader2 size={15} strokeWidth={1.5} className="spin" /> : <Save size={15} strokeWidth={1.5} />}
        {how === "file" ? t("Save captions") : t("Save video")}
      </button>
    </section>
  );
}
