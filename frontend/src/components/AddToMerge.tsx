import { ListPlus } from "lucide-react";
import { t } from "../lib/i18n";
import { exportSegments, useStore } from "../lib/store";
import { addSegmentsToMerge } from "../lib/actions";

/** Sends the segments that would be exported to the merge list instead. */
export function AddToMerge() {
  const count = useStore((s) => exportSegments(s).length);
  const running = useStore((s) => s.running);
  const indexing = useStore((s) => s.keyframesLoading);
  return (
    <button
      className="btn lg"
      onClick={addSegmentsToMerge}
      disabled={!!running || indexing || !count}
      title={indexing ? t("Keyframes are still being indexed") : t("Add to the merge list, to join with parts of other videos")}
    >
      <ListPlus size={15} strokeWidth={1.5} /> {t("Add to Merge")}
    </button>
  );
}
