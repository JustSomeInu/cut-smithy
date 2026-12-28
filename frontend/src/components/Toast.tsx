import { useEffect } from "react";
import { X } from "lucide-react";
import { t } from "../lib/i18n";
import type { ToastData } from "../lib/store";

const EDGE = { ok: "var(--color-ok)", error: "var(--color-err)", info: "var(--color-warn)" };

/** `top`: over the video, where the bottom has buttons that are needed next. */
export function Toast({ toast, top, onClose }: { toast: ToastData | null; top?: boolean; onClose: () => void }) {
  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(onClose, toast.tone === "error" ? 9000 : 6000);
    return () => clearTimeout(t);
  }, [toast, onClose]);
  if (!toast) return null;
  return (
    <div
      role="status"
      className={`fixed ${top ? "top-[122px] left-6" : "right-5 bottom-14"} z-30 flex max-w-[min(480px,calc(100vw-40px))] items-start gap-3 rounded-xs border border-line-strong bg-panel py-3 pr-3 pl-3.5 font-mono text-[12px]`}
      style={{ borderLeft: `2px solid ${EDGE[toast.tone]}` }}
    >
      <span className="flex-1 break-words">{toast.message}</span>
      {toast.action && (
        <button className="btn self-center" onClick={toast.action.run}>
          {toast.action.label}
        </button>
      )}
      <button className="text-muted hover:text-text" onClick={onClose} aria-label={t("Dismiss")}>
        <X size={14} strokeWidth={1.5} />
      </button>
    </div>
  );
}
