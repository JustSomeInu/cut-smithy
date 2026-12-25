import { t } from "../lib/i18n";
import { Download } from "lucide-react";

/** Full-window target shown while files are dragged over the app. */
export function DropOverlay({ visible, merge }: { visible: boolean; merge: boolean }) {
  if (!visible) return null;
  return (
    <div className="pointer-events-none fixed inset-0 z-40 flex items-center justify-center bg-bg/85">
      <div className="flex flex-col items-center gap-3 border border-dashed border-accent px-16 py-12 text-accent">
        <Download size={30} strokeWidth={1.5} />
        <span className="text-[12px] font-semibold tracking-[0.16em] uppercase">{merge ? t("Drop to add to the merge list") : t("Drop to open")}</span>
        <span className="num text-[11px] text-muted">{t("one file opens in the cutter · several go to Merge")}</span>
      </div>
    </div>
  );
}
