// State of the Captions tab: the finished video that is open there and its captions.

import { create } from "zustand";
import type { CaptionHow, CaptionOrigin, MediaInfo } from "./types";
import type { Cue } from "./cues";

const MAX_HISTORY = 200;

interface Snapshot {
  cues: Cue[];
  activeId: string | null;
}

interface State extends Snapshot {
  media: MediaInfo | null;
  loading: boolean;
  /** Whether there is a list to edit, which may be empty; otherwise the user is asked how to begin. */
  editing: boolean;
  /** Two-letter code, or "und". */
  language: string;
  /** Where the captions came from; an .srt file is saved over. */
  origin: CaptionOrigin | null;
  /** The list as it was read or last written to a file. */
  saved: Cue[];
  how: CaptionHow;
  time: number;
  playing: boolean;
  past: Snapshot[];
  future: Snapshot[];
  gesture: string | null;
  setTime: (time: number) => void;
  setPlaying: (playing: boolean) => void;
  setLoading: (loading: boolean) => void;
  setHow: (how: CaptionHow) => void;
  select: (id: string | null) => void;
  open: (media: MediaInfo | null) => void;
  /** Begin with these captions. `saved` is what is in the file, if that is something else. */
  start: (cues: Cue[], from: { language: string; origin: CaptionOrigin | null; saved?: Cue[] }) => void;
  /** Take over a new list. Edits sharing a `gesture`, e.g. one drag, undo as a single step. */
  edit: (cues: Cue[], activeId?: string | null, gesture?: string) => void;
  markSaved: (cues: Cue[], origin: CaptionOrigin) => void;
  undo: () => void;
  redo: () => void;
}

const EMPTY = { cues: [], activeId: null, editing: false, language: "und", origin: null, saved: [], past: [], future: [], gesture: null };
const shot = ({ cues, activeId }: Snapshot): Snapshot => ({ cues, activeId });

export const useCaptions = create<State>()((set) => ({
  ...EMPTY,
  media: null,
  loading: false,
  how: "file",
  time: 0,
  playing: false,
  setTime: (time) => set({ time }),
  setPlaying: (playing) => set({ playing }),
  setLoading: (loading) => set({ loading }),
  setHow: (how) => set({ how }),
  select: (activeId) => set({ activeId, gesture: null }),
  open: (media) => set({ ...EMPTY, media, time: 0, playing: false }),
  start: (cues, { language, origin, saved }) => set({ ...EMPTY, cues, editing: true, language, origin, saved: saved ?? cues }),
  edit: (cues, activeId, gesture) =>
    set((s) => {
      if (cues === s.cues) return s;
      const next = { cues, activeId: activeId === undefined ? s.activeId : activeId };
      if (gesture && gesture === s.gesture) return next;
      return { ...next, past: [...s.past.slice(1 - MAX_HISTORY), shot(s)], future: [], gesture: gesture ?? null };
    }),
  markSaved: (saved, origin) => set({ saved, origin }),
  undo: () =>
    set((s) => {
      const prev = s.past.at(-1);
      return prev ? { ...prev, past: s.past.slice(0, -1), future: [...s.future, shot(s)], gesture: null } : s;
    }),
  redo: () =>
    set((s) => {
      const next = s.future.at(-1);
      return next ? { ...next, future: s.future.slice(0, -1), past: [...s.past, shot(s)], gesture: null } : s;
    }),
}));
