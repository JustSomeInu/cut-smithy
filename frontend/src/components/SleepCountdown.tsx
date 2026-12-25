import { useEffect, useRef, useState } from "react";
import { t, tb } from "../lib/i18n";
import * as ipc from "../lib/ipc";
import { useStore } from "../lib/store";

/** Covers the app while the computer is about to sleep, with a way to stop it. */
export function SleepCountdown() {
  const [left, setLeft] = useState<number | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const open = left !== null;
  useEffect(() => {
    if (!ipc.isTauri()) return;
    const offs = [ipc.onSleep(setLeft), ipc.onSleepFailed((m) => useStore.getState().notify(tb(m), "error"))];
    return () => offs.forEach((off) => off.then((f) => f()));
  }, []);
  useEffect(() => {
    if (!open) return;
    button.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && ipc.cancelSleep();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-[60] flex items-center justify-center bg-bg/90">
      <div className="panel flex w-[420px] flex-col items-center gap-4 p-8 text-center" role="alertdialog" aria-label={t("Sleep")}>
        <h2 className="m-0 text-[15px] font-semibold">{t("The export is finished")}</h2>
        <p className="m-0 text-muted">
          {t("The computer goes to sleep in {n} s.", { n: left })}
        </p>
        <button ref={button} className="btn primary lg w-full" onClick={() => ipc.cancelSleep()}>
          {t("Cancel")}
        </button>
      </div>
    </div>
  );
}
