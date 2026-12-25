import { Captions, Database, Film, Image, Music } from "lucide-react";
import { N, t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { streamSummary } from "../lib/format";
import type { StreamKind } from "../lib/types";
import { Section } from "./ui/Section";

const KIND_ICON: Record<StreamKind, typeof Film> = {
  video: Film,
  audio: Music,
  subtitle: Captions,
  data: Database,
  attachment: Database,
};

const KIND_NAME: Record<StreamKind, string> = {
  video: N("Video"),
  audio: N("Audio"),
  subtitle: N("Subtitles"),
  data: N("Data"),
  attachment: N("Attachment"),
};

export function StreamPanel({ disabled }: { disabled?: boolean }) {
  const media = useStore((s) => s.media);
  const keep = useStore((s) => s.keep);
  const setKeep = useStore((s) => s.setKeep);
  if (!media) return null;
  const kept = media.streams.filter((s) => keep[s.index]).length;

  return (
    <Section title={t("Streams")} note={t("{n} of {total} kept", { n: kept, total: media.streams.length })}>
      <div className="flex flex-col gap-1">
        {media.streams.map((s) => {
          const Icon = s.attached_pic ? Image : KIND_ICON[s.kind];
          const on = !!keep[s.index];
          return (
            <label
              key={s.index}
              className={`flex cursor-pointer items-start gap-2.5 rounded-xs border px-2.5 py-2 transition-colors ${on ? "border-line-strong" : "border-line text-muted"} hover:border-muted`}
            >
              <input type="checkbox" className="check mt-1" checked={on} disabled={disabled} onChange={(e) => setKeep(s.index, e.target.checked)} />
              <Icon size={14} strokeWidth={1.5} className={`mt-0.5 flex-none ${on ? "text-accent" : "text-dim"}`} />
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <span className="num text-[11px] text-dim">#{s.index}</span>
                  <span className="text-[12px] font-semibold">{t(s.attached_pic ? N("Cover art") : KIND_NAME[s.kind])}</span>
                  {s.language && <span className="badge">{s.language}</span>}
                  {s.is_default && <span className="badge dim">{t("default")}</span>}
                </div>
                <div className="num truncate text-[11px] text-muted" title={s.codec_long}>
                  {streamSummary(s)}
                </div>
                {s.title && <div className="truncate text-[11px] text-dim">{s.title}</div>}
              </div>
            </label>
          );
        })}
      </div>
    </Section>
  );
}
