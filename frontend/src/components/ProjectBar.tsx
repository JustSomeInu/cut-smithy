import { useMemo } from "react";
import { FolderOpen, Save } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { pickProject, saveProject } from "../lib/projectActions";
import { projectKey, readProject } from "../lib/project";
import { basename } from "../lib/format";

/** Open and save project files; shows which one is open and whether it has unsaved changes. */
export function ProjectBar({ disabled }: { disabled: boolean }) {
  const project = useStore((s) => s.project);
  const media = useStore((s) => s.media);
  const segments = useStore((s) => s.segments);
  const keep = useStore((s) => s.keep);
  const rotate = useStore((s) => s.rotate);
  const transcript = useStore((s) => s.transcript);
  const config = useStore((s) => s.config);
  const mergeItems = useStore((s) => s.mergeItems);
  const mergeMethod = useStore((s) => s.mergeMethod);
  const mergeConvert = useStore((s) => s.mergeConvert);
  const dirty = useMemo(
    () => !!project && project.saved !== projectKey(readProject({ tab: "cut", media, segments, activeId: null, keep, rotate, transcript, config, mergeItems, mergeMethod, mergeConvert })),
    [project, media, segments, keep, rotate, transcript, config, mergeItems, mergeMethod, mergeConvert],
  );
  const empty = !media && !mergeItems.length;

  return (
    <div className="ml-auto flex flex-none items-center gap-2 pl-2">
      {project && (
        <span className="flex items-center gap-1.5 font-mono text-[11px] text-muted" title={project.path + (dirty ? `\n${t("Unsaved changes")}` : "")}>
          <span className="max-w-[150px] truncate">{basename(project.path)}</span>
          {dirty && <span className="h-1.5 w-1.5 flex-none bg-accent" role="img" aria-label={t("Unsaved changes")} />}
        </span>
      )}
      <button className="btn icon ghost" onClick={pickProject} disabled={disabled} title={t("Open a project (Ctrl/⌘+Shift+O)")} aria-label={t("Open project")}>
        <FolderOpen size={14} strokeWidth={1.5} />
      </button>
      <button className="btn icon ghost" onClick={() => saveProject()} disabled={disabled || empty} title={t("Save project (Ctrl/⌘+S, add Shift to save as)")} aria-label={t("Save project")}>
        <Save size={14} strokeWidth={1.5} />
      </button>
    </div>
  );
}
