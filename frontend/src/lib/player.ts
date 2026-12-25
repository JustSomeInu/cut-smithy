// Imperative bridge to the mounted <video> element, so keyboard shortcuts,
// the timeline and segment lists can drive playback without prop drilling.

export interface PlayerApi {
  seek: (t: number) => void;
  toggle: () => void;
  pause: () => void;
}

let api: PlayerApi | null = null;

export const player = {
  register(a: PlayerApi | null) {
    api = a;
  },
  seek: (t: number) => api?.seek(t),
  toggle: () => api?.toggle(),
  pause: () => api?.pause(),
};
