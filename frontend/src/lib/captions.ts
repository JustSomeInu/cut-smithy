// Captions: which speech model to use, its download, and what an export is asked for.

import * as ipc from "./ipc";
import { useStore } from "./store";
import type { CaptionRequest, SpeechModel } from "./types";

const get = useStore.getState;

const model = (id: string): SpeechModel | undefined => get().speech?.models.find((m) => m.id === id);

export async function loadSpeech() {
  const info = await ipc.captionInfo();
  get().setSpeech(info);
  const { enabled, model: id } = get().config.captions;
  if (!info.models.some((m) => m.id === id)) get().setCaptions({ model: info.models[0].id });
  // On without its model, e.g. because the cache was emptied: ask again.
  else if (enabled && !info.problem && !model(id)?.installed) get().setSpeechAsk({ id, on: true, bytes: null });
}

function use(id: string, on: boolean) {
  const { captions } = get().config;
  get().setCaptions({ model: id, enabled: on || captions.enabled, translate: captions.translate && !!model(id)?.translates });
}

/** Uses a speech model, or asks first if it has to be downloaded. */
export function chooseModel(id: string, on: boolean, forText = false) {
  const { speechAsk, setSpeechAsk } = get();
  if (speechAsk?.bytes != null) return; // one at a time
  if (model(id)?.installed) {
    setSpeechAsk(null);
    use(id, on);
  } else setSpeechAsk({ id, on, bytes: null, forText });
}

/** Without its model the option goes off again. */
export function declineModel() {
  const { config, setSpeechAsk, setCaptions } = get();
  setSpeechAsk(null);
  if (config.captions.enabled && !model(config.captions.model)?.installed) setCaptions({ enabled: false });
}

export function turnOff() {
  if (get().speechAsk?.bytes == null) get().setSpeechAsk(null);
  get().setCaptions({ enabled: false });
}

export async function downloadModel() {
  const ask = get().speechAsk;
  if (!ask || ask.bytes != null) return;
  get().setSpeechAsk({ ...ask, bytes: 0 });
  const off = await ipc.onModelProgress((id, bytes) => id === ask.id && get().speechAsk && get().setSpeechAsk({ ...ask, bytes }));
  try {
    const done = await ipc.downloadModel(ask.id);
    get().setSpeech(await ipc.captionInfo());
    if (done) {
      get().setSpeechAsk(null);
      use(ask.id, ask.on);
    } else declineModel();
  } catch (e) {
    get().setSpeechAsk({ ...ask, bytes: null });
    get().notify(ipc.errorMessage(e), "error");
  } finally {
    off();
  }
}

/** What to ask of an export; Simple does not show, and so not use, the rest. */
export function captionRequest(): CaptionRequest | null {
  const { mode, captions } = get().config;
  if (!captions.enabled || !model(captions.model)?.installed) return null;
  const { language, model: id, translate, file, track } = captions;
  return mode === "advanced" ? { language, model: id, translate, file, track } : { language, model: id, translate: false, file: true, track: false };
}
