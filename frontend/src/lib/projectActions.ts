// Saving and opening project files.

import { open, save } from "@tauri-apps/plugin-dialog";
import { t } from "./i18n";
import * as ipc from "./ipc";
import { useStore } from "./store";
import { loadMergeClips, openMedia } from "./actions";
import { parseProject, projectKey, readProject } from "./project";
import type { LoadedProject, MergeItem } from "./types";
import { basename, dirname, extname } from "./format";

const get = useStore.getState;
const EXT = "cutforge";
const filters = () => [{ name: t("Cut Smithy project"), extensions: [EXT] }];

export const isProject = (path: string) => extname(path) === EXT;

/** Last project of this run, suggested when a new one is saved. */
let lastPath: string | null = null;

function suggestedPath(): string | undefined {
  if (lastPath) return lastPath;
  const source = get().media?.path ?? get().mergeItems[0]?.path;
  return source && source.replace(/(\.[^./\\]*)?$/, `.${EXT}`);
}

/** Save to the open project file, or ask where. */
export async function saveProject(as = false) {
  const s = get();
  if (s.running || !(s.media || s.mergeItems.length)) return;
  const target = (!as && s.project?.path) || (await save({ title: t("Save project"), defaultPath: suggestedPath(), filters: filters() }));
  if (!target) return;
  try {
    const project = readProject(get());
    const path = await ipc.saveProject(target, project);
    lastPath = path;
    get().setProject({ path, saved: projectKey(project) });
    get().notify(t("Saved {name}", { name: basename(path) }), "ok", { label: t("Show"), run: () => ipc.revealPath(path).catch(() => ipc.openPath(dirname(path))) });
  } catch (e) {
    get().notify(ipc.errorMessage(e), "error");
  }
}

export async function pickProject() {
  const picked = await open({ title: t("Open project"), multiple: false, directory: false, filters: filters() });
  if (typeof picked === "string") await openProject(picked);
}

export async function openProject(path: string) {
  if (get().running) return;
  try {
    const loaded = await ipc.loadProject(path);
    if (loaded.sources.some((s) => !s.found)) get().setRelink({ path, loaded });
    else await applyProject(path, loaded);
  } catch (e) {
    get().notify(ipc.errorMessage(e), "error");
  }
}

/** Replace the workspace with a project. Files that were not found stay listed. */
export async function applyProject(path: string, loaded: LoadedProject) {
  if (get().running) return;
  get().setRelink(null);
  get().closeToast();
  get().closeMedia();
  const p = parseProject(loaded.data);
  const at = (i: number) => loaded.sources[i];
  const items = p.merge.clips.map(({ source, ...clip }): MergeItem => {
    const { found, stored } = at(source);
    return { id: crypto.randomUUID(), path: found ?? stored, info: null, ...(found ? {} : { error: t("File not found") }), ...clip };
  });
  get().setConfig({ mode: p.mode, snap_keyframes: p.snap_keyframes, cut_method: p.cut_method, ...(p.output_dir === undefined ? {} : { output_dir: p.output_dir }) });
  get().loadMerge(items, p.merge);
  const probing = loadMergeClips(items.filter((m) => !m.error));

  const video = p.cut && at(p.cut.source).found;
  const opened = !!video && (await openMedia(video, { cut: p.cut }));
  get().setTab(p.tab);
  await probing;

  lastPath = path;
  // Without its video, saving over the file would lose the segments in it.
  const complete = !p.cut || opened;
  get().setProject(complete ? { path, saved: projectKey(readProject(get())) } : null);
  if (!complete) get().notify(t("Opened {name} without the video that was being cut", { name: basename(path) }), "error");
  else if (get().toast?.tone !== "error") get().notify(t("Opened {name}", { name: basename(path) }), "ok");
}
