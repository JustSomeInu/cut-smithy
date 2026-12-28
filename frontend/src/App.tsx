import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";

import { setLanguage } from "./lib/i18n";
import * as ipc from "./lib/ipc";
import { useStore } from "./lib/store";
import { mergeConfig } from "./lib/config";
import { applyAccent } from "./lib/accent";
import { player } from "./lib/player";
import { exportCut, exportMerge, handleDrop, pickMedia, saveFrame, takeOpened } from "./lib/actions";
import { loadSpeech } from "./lib/captions";
import { captionKey, exportCaptions, pickCaptionVideo, saveCaptionFile, watchCaptions } from "./lib/captionActions";
import { useCaptions } from "./lib/captionStore";
import { playSound } from "./lib/finish";
import { pickProject, saveProject } from "./lib/projectActions";
import { settingsToStore, watchSession } from "./lib/session";
import { watchWaveform } from "./lib/waveform";
import { markIn, markOut, seek, splitAtPlayhead, stepFrames, stepKeyframe, stepSeconds } from "./lib/transport";

import { Header } from "./components/Header";
import { CutView } from "./components/CutView";
import { CaptionView } from "./components/CaptionView";
import { MergeView } from "./components/MergeView";
import { StatusBar } from "./components/StatusBar";
import { SettingsModal } from "./components/SettingsModal";
import { SetupCard } from "./components/EmptyState";
import { RelinkModal } from "./components/RelinkModal";
import { DropOverlay } from "./components/DropOverlay";
import { SleepCountdown } from "./components/SleepCountdown";
import { Toast } from "./components/Toast";

const isTyping = (t: EventTarget | null) =>
  t instanceof HTMLElement && (t.isContentEditable || ["INPUT", "SELECT", "TEXTAREA"].includes(t.tagName));

/** Checkboxes and selects keep focus after a click but have no text of their own to undo. */
const isTextField = (t: EventTarget | null) => isTyping(t) && !(t instanceof HTMLSelectElement) && !(t instanceof HTMLInputElement && t.type === "checkbox");

export default function App() {
  const config = useStore((s) => s.config);
  // Before anything is drawn; a change of the settings draws everything again.
  setLanguage(config.language);
  const tools = useStore((s) => s.tools);
  const tab = useStore((s) => s.tab);
  const toast = useStore((s) => s.toast);
  const closeToast = useStore((s) => s.closeToast);
  const [loaded, setLoaded] = useState(false);
  const [settings, setSettings] = useState(false);
  const [dragging, setDragging] = useState(false);

  // ------------------------------------------------------------ config
  useEffect(() => {
    if (!ipc.isTauri()) {
      setLoaded(true);
      return;
    }
    const st = useStore.getState();
    ipc.getConfig()
      .then((stored) => st.replaceConfig(mergeConfig(stored)))
      .catch(() => {})
      .then(loadSpeech)
      .catch(() => {})
      .finally(() => setLoaded(true));
    ipc.toolsStatus().then(st.setTools).catch((e) => st.notify(ipc.errorMessage(e), "error"));
    const offs = [ipc.onJobProgress((p) => useStore.getState().setProgress(p)), ipc.onFinishSound(playSound)];
    return () => offs.forEach((off) => off.then((f) => f()));
  }, []);

  useEffect(() => {
    applyAccent(config.accent);
  }, [config.accent]);

  useEffect(() => {
    if (!loaded || !ipc.isTauri()) return;
    const t = setTimeout(() => ipc.putConfig(settingsToStore(config)).catch((e) => useStore.getState().notify(ipc.errorMessage(e), "error")), 400);
    return () => clearTimeout(t);
  }, [config, loaded]);

  useEffect(() => (ipc.isTauri() ? watchSession() : undefined), []);
  useEffect(() => (ipc.isTauri() ? watchWaveform() : undefined), []);
  useEffect(() => (ipc.isTauri() ? watchCaptions() : undefined), []);

  // ------------------------------------------------------- drag & drop
  const ready = !!tools?.ffmpeg && !!tools?.ffprobe;
  const readyRef = useRef(ready);
  readyRef.current = ready;
  useEffect(() => {
    if (!ipc.isTauri()) return;
    const off = getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      const st = useStore.getState();
      const ok = readyRef.current && !st.running && !st.relink;
      if (p.type === "enter" || p.type === "over") setDragging(ok);
      else if (p.type === "leave") setDragging(false);
      else if (p.type === "drop") {
        setDragging(false);
        if (ok) handleDrop(p.paths);
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  // Files opened with the app wait in the backend until they can be used.
  useEffect(() => {
    if (!loaded || !ready || !ipc.isTauri()) return;
    takeOpened();
    const off = ipc.onOpened(takeOpened);
    return () => {
      off.then((f) => f());
    };
  }, [loaded, ready]);

  // -------------------------------------------------------- shortcuts
  const onKey = useCallback(
    (e: KeyboardEvent) => {
      const st = useStore.getState();
      if (settings || st.relink) return;
      const mod = e.metaKey || e.ctrlKey;
      const key = e.key.toLowerCase();
      if (mod && (key === "z" || key === "y") && !isTextField(e.target)) {
        e.preventDefault();
        const redo = key === "y" || e.shiftKey;
        if (st.running) return;
        if (st.tab === "captions") {
          const { undo, redo: again } = useCaptions.getState();
          (redo ? again : undo)();
        } else if (st.tab === "merge") (redo ? st.redoMerge : st.undoMerge)();
        else if (st.media) (redo ? st.redo : st.undo)();
        return;
      }
      if (mod && key === "s") {
        e.preventDefault();
        if (e.repeat) return;
        // A name that is being typed is part of the project once the field is left.
        if (isTextField(e.target)) (e.target as HTMLElement).blur();
        if (st.tab === "captions") saveCaptionFile();
        else saveProject(e.shiftKey);
        return;
      }
      if (isTyping(e.target)) return;
      if (mod && e.key.toLowerCase() === "o") {
        e.preventDefault();
        if (!st.running) (e.shiftKey ? pickProject : st.tab === "captions" ? pickCaptionVideo : pickMedia)();
        return;
      }
      if (mod && e.key.toLowerCase() === "e") {
        e.preventDefault();
        if (!st.running) (st.tab === "cut" ? exportCut() : st.tab === "merge" ? exportMerge() : exportCaptions());
        return;
      }
      if (st.tab === "captions" && captionKey(e)) return e.preventDefault();
      if (mod || st.tab !== "cut" || !st.media) return;
      const advanced = st.config.mode === "advanced";
      const handled = (() => {
        switch (e.key) {
          case " ":
            player.toggle();
            return true;
          case "i":
          case "I":
            markIn();
            return true;
          case "o":
          case "O":
            markOut();
            return true;
          case "c":
          case "C":
            saveFrame();
            return true;
          case "s":
          case "S":
            if (advanced) splitAtPlayhead();
            return advanced;
          case "ArrowLeft":
            if (e.shiftKey) stepKeyframe(-1);
            else if (e.altKey) stepSeconds(-1);
            else stepFrames(-1);
            return true;
          case "ArrowRight":
            if (e.shiftKey) stepKeyframe(1);
            else if (e.altKey) stepSeconds(1);
            else stepFrames(1);
            return true;
          case "Home":
            seek(0);
            return true;
          case "End":
            seek(st.media?.duration ?? 0);
            return true;
          case "Delete":
          case "Backspace":
            if (advanced && st.activeId && !st.running) st.removeSegment(st.activeId);
            return advanced;
          default:
            return false;
        }
      })();
      if (handled) e.preventDefault();
    },
    [settings],
  );

  useEffect(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onKey]);

  // A clicked checkbox would keep the focus and swallow the shortcuts. One that
  // is toggled from the keyboard keeps it, so Space can toggle it again.
  useEffect(() => {
    let pointer = false;
    const onPointer = () => (pointer = true);
    const onAnyKey = () => (pointer = false);
    const onChange = (e: Event) => {
      if (pointer && e.target instanceof HTMLInputElement && e.target.type === "checkbox") e.target.blur();
    };
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("keydown", onAnyKey, true);
    window.addEventListener("change", onChange);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("keydown", onAnyKey, true);
      window.removeEventListener("change", onChange);
    };
  }, []);

  return (
    <div className="flex h-full flex-col">
      <Header loaded={loaded} onSettings={() => setSettings(true)} />
      <main className="flex min-h-0 flex-1 flex-col">
        {tools && !ready ? <SetupCard onSettings={() => setSettings(true)} /> : tab === "cut" ? <CutView /> : tab === "merge" ? <MergeView /> : <CaptionView />}
      </main>
      <StatusBar />
      {settings && <SettingsModal onClose={() => setSettings(false)} />}
      <RelinkModal />
      <DropOverlay visible={dragging} tab={tab} />
      <SleepCountdown />
      <Toast toast={toast} top={tab === "captions"} onClose={closeToast} />
    </div>
  );
}
