import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { pickMedia } from "../lib/actions";
import { useVerdicts } from "../lib/exact";
import { Player } from "./Player";
import { Timeline } from "./Timeline";
import { SimpleCutBar } from "./SimpleCutBar";
import { SegmentList } from "./SegmentList";
import { StreamPanel } from "./StreamPanel";
import { ExportPanel } from "./ExportPanel";
import { DropZone } from "./EmptyState";

export function CutView() {
  const media = useStore((s) => s.media);
  const loading = useStore((s) => s.loadingMedia);
  const mode = useStore((s) => s.config.mode);
  const running = useStore((s) => s.running);

  useVerdicts();

  if (!media)
    return (
      <div className="flex min-h-0 flex-1 p-3">
        <DropZone title={t("Drop a video to cut")} hint={t("or click to browse · several files go to Merge")} onClick={pickMedia} loading={loading} />
      </div>
    );

  const simple = mode === "simple";
  return (
    <div className="flex min-h-0 flex-1 gap-3 p-3">
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <Player />
        <Timeline single={simple} />
        {simple && <SimpleCutBar />}
      </div>
      {!simple && (
        <aside className="sections flex w-[360px] flex-none flex-col gap-3 overflow-y-auto">
          <SegmentList disabled={!!running} />
          <StreamPanel disabled={!!running} />
          <ExportPanel />
        </aside>
      )}
    </div>
  );
}
