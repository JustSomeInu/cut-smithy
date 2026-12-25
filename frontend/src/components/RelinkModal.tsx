import { useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-react";
import { t, tn } from "../lib/i18n";
import { useStore } from "../lib/store";
import { applyProject } from "../lib/projectActions";
import { basename, dirname } from "../lib/format";
import * as ipc from "../lib/ipc";

/** Asks where the files of a project are that were moved, renamed or deleted. */
export function RelinkModal() {
  const relink = useStore((s) => s.relink);
  const setRelink = useStore((s) => s.setRelink);
  const notify = useStore((s) => s.notify);

  useEffect(() => {
    if (!relink) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setRelink(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [relink, setRelink]);

  if (!relink) return null;
  const { path, loaded } = relink;
  const missing = loaded.sources.filter((s) => !s.found).length;

  const locate = async (index: number) => {
    const picked = await open({ multiple: false, directory: false, title: t("Locate {name}", { name: basename(loaded.sources[index].stored) }) });
    if (typeof picked !== "string") return;
    try {
      const sources = loaded.sources.map((s, i) => (i === index ? { ...s, found: picked } : s));
      const others = sources.filter((s) => !s.found);
      // Files that moved together are found together.
      const near = await ipc.findNear(picked, others.map((s) => s.stored));
      others.forEach((s, i) => (sources[sources.indexOf(s)] = { ...s, found: near[i] }));
      if (useStore.getState().relink === relink) setRelink({ path, loaded: { ...loaded, sources } });
    } catch (e) {
      notify(ipc.errorMessage(e), "error");
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-bg/80">
      <div className="panel flex max-h-[80vh] w-[600px] flex-col" role="dialog" aria-modal="true" aria-label={t("Missing files")}>
        <div className="flex items-center border-b border-line px-5 py-3">
          <h2 className="m-0 text-[12px] font-semibold tracking-[0.16em] uppercase">{t("Missing files")}</h2>
          <button className="btn icon ghost ml-auto" onClick={() => setRelink(null)} aria-label={t("Close")}>
            <X size={14} strokeWidth={1.5} />
          </button>
        </div>
        <div className="flex min-h-0 flex-col gap-3 p-5">
          <p className="m-0 text-[12px] text-muted">
            {missing
              ? tn(missing, "A file of {name} can no longer be found.", "{n} files of {name} can no longer be found. Locate one, and others in the same folder are found too.", { name: basename(path) })
              : t("All files of {name} were found.", { name: basename(path) })}
          </p>
          <ul className="m-0 flex min-h-0 list-none flex-col gap-2 overflow-y-auto p-0">
            {loaded.sources.map((s, i) => (
              <li key={s.stored} className="flex items-center gap-3 rounded-xs border border-line px-3 py-2">
                <span className={`badge ${s.found ? "ok" : "err"}`}>{s.found ? t("found") : t("missing")}</span>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[12px] font-semibold">{basename(s.found ?? s.stored)}</div>
                  <div className="num truncate text-[11px] text-dim" title={s.found ?? s.stored}>
                    {dirname(s.found ?? s.stored)}
                  </div>
                </div>
                {!s.found && (
                  <button className="btn" onClick={() => locate(i)}>
                    {t("Locate…")}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </div>
        <div className="flex justify-end gap-2 border-t border-line px-5 py-3">
          <button className="btn ghost" onClick={() => setRelink(null)}>
            {t("Cancel")}
          </button>
          <button className={`btn ${missing ? "" : "primary"}`} onClick={() => applyProject(path, loaded)}>
            {missing ? t("Open without them") : t("Open project")}
          </button>
        </div>
      </div>
    </div>
  );
}
