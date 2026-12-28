import { useEffect, useRef, useState } from "react";
import { Captions, ChevronUp, FolderOpen, Send, X } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import * as ipc from "../lib/ipc";
import { openCaptions } from "../lib/captionActions";
import { basename, dirname } from "../lib/format";
import type { SendTarget } from "../lib/types";

/** What can be done with the files of the last export. */
export function ResultActions({ files, captions, onDismiss }: { files: string[]; captions: [string, string | null][]; onDismiss: () => void }) {
  const notify = useStore((s) => s.notify);
  const [targets, setTargets] = useState<SendTarget[]>([]);
  const [menu, setMenu] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let current = true;
    setTargets([]);
    ipc.sendTargets(files).then((found) => current && setTargets(found)).catch(() => {});
    return () => {
      current = false;
    };
  }, [files]);
  useEffect(() => {
    if (!menu) return;
    const close = (e: Event) => (e instanceof KeyboardEvent ? e.key === "Escape" : !box.current?.contains(e.target as Node)) && setMenu(false);
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", close);
    return () => (window.removeEventListener("pointerdown", close), window.removeEventListener("keydown", close));
  }, [menu]);

  const send = async (to: SendTarget) => {
    setMenu(false);
    try {
      await ipc.sendTo(to.id, files);
      notify(t("Sent to {name}", { name: to.name }), "ok");
    } catch (e) {
      notify(ipc.errorMessage(e), "error");
    }
  };

  return (
    <div className="ml-auto flex flex-none items-center gap-2">
      {captions.length === 1 && (
        <button className="btn" onClick={() => openCaptions(...captions[0])} title={t("Correct the text and timing of the captions")}>
          <Captions size={13} strokeWidth={1.5} /> {t("Edit captions")}
        </button>
      )}
      {captions.length > 1 && (
        <select className="select !w-[180px]" value="" onChange={(e) => openCaptions(...captions[Number(e.target.value)])} title={t("Correct the text and timing of the captions")} aria-label={t("Edit captions")}>
          <option value="" disabled>
            {t("Edit captions")}
          </option>
          {captions.map(([video], i) => (
            <option key={video} value={i}>
              {basename(video)}
            </option>
          ))}
        </select>
      )}
      <button className="btn" onClick={() => ipc.revealPath(files[0]).catch(() => ipc.openPath(dirname(files[0])))}>
        <FolderOpen size={13} strokeWidth={1.5} /> {t("Show in folder")}
      </button>
      {targets.length === 1 && (
        <button className="btn" onClick={() => send(targets[0])}>
          <Send size={13} strokeWidth={1.5} /> {t("Send to {name}", { name: targets[0].name })}
        </button>
      )}
      {targets.length > 1 && (
        <div className="relative" ref={box}>
          <button className="btn" onClick={() => setMenu((m) => !m)} aria-haspopup="menu" aria-expanded={menu}>
            <Send size={13} strokeWidth={1.5} /> {t("Send to…")} <ChevronUp size={13} strokeWidth={1.5} />
          </button>
          {menu && (
            <div className="panel absolute right-0 bottom-full mb-1 flex min-w-full flex-col p-1" role="menu">
              {targets.map((to) => (
                <button key={to.id} className="btn ghost justify-start" role="menuitem" onClick={() => send(to)}>
                  {to.name}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
      <button className="btn icon ghost" title={t("Dismiss")} aria-label={t("Dismiss")} onClick={onDismiss}>
        <X size={13} strokeWidth={1.5} />
      </button>
    </div>
  );
}
