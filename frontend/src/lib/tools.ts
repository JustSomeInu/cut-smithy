import { formatBytes } from "./format";
import { t } from "./i18n";
import type { DownloadProgress } from "./types";

/** One line about the download of ffmpeg. */
export function toolProgress(p: DownloadProgress): string {
  if (p.stage === "done") return t("Done");
  if (p.stage === "extract") return t("Unpacking {name}…", { name: p.file });
  const size = formatBytes(p.received) + (p.total ? ` / ${formatBytes(p.total)}` : "");
  return t("Downloading {name}: {size}", { name: p.file, size });
}
