// The sound after an export.

/** Two short soft notes. */
export function playSound() {
  const ctx = new AudioContext();
  [660, 880].forEach((frequency, i) => {
    const at = ctx.currentTime + i * 0.16;
    const tone = ctx.createOscillator();
    const volume = ctx.createGain();
    tone.frequency.value = frequency;
    volume.gain.setValueAtTime(0, at);
    volume.gain.linearRampToValueAtTime(0.2, at + 0.02);
    volume.gain.exponentialRampToValueAtTime(0.001, at + 0.35);
    tone.connect(volume).connect(ctx.destination);
    tone.start(at);
    tone.stop(at + 0.36);
  });
  setTimeout(() => ctx.close(), 1000);
}
