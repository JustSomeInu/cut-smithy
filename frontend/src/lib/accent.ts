import { N } from "./i18n";
// Accent color system: one user-picked hex drives --accent-primary,
// --accent-hover, --accent-muted and --accent-ink (text on accent fills).

export interface AccentPreset {
  id: string;
  label: string;
  hex: string;
}

export const ACCENT_PRESETS: AccentPreset[] = [
  { id: "orange", label: N("Orange"), hex: "#ff9330" },
  { id: "amber", label: N("Amber"), hex: "#f59e0b" },
  { id: "emerald", label: N("Emerald"), hex: "#10b981" },
  { id: "cyan", label: N("Cyan"), hex: "#06b6d4" },
  { id: "sky", label: N("Sky"), hex: "#38bdf8" },
  { id: "violet", label: N("Violet"), hex: "#8b5cf6" },
  { id: "rose", label: N("Rose"), hex: "#f43f5e" },
];

export const DEFAULT_ACCENT = ACCENT_PRESETS[0].hex;
/** The orange of versions before 1.0, stored even if nobody chose it. */
const OLD_ORANGE = "#f97316";
const STORAGE_KEY = "cut-forge.accent";

export function normalizeHex(input: string): string | null {
  let h = input.trim().toLowerCase();
  if (!h.startsWith("#")) h = `#${h}`;
  if (/^#[0-9a-f]{3}$/.test(h)) h = `#${h[1]}${h[1]}${h[2]}${h[2]}${h[3]}${h[3]}`;
  if (h === OLD_ORANGE) return DEFAULT_ACCENT;
  return /^#[0-9a-f]{6}$/.test(h) ? h : null;
}

function rgb(hex: string): [number, number, number] {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

const toHex = (c: number[]) => `#${c.map((v) => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, "0")).join("")}`;

function luminance([r, g, b]: [number, number, number]): number {
  const lin = (v: number) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export function accentVars(hex: string): Record<string, string> {
  const c = rgb(hex);
  const hover = toHex(c.map((v) => v + (255 - v) * 0.25));
  const ink = luminance(c) > 0.35 ? "#0b0d10" : "#ffffff";
  return {
    "--accent-primary": hex,
    "--accent-hover": hover,
    "--accent-muted": `rgb(${c[0]} ${c[1]} ${c[2]} / 0.18)`,
    "--accent-ink": ink,
  };
}

/** Apply to :root and remember it for a flash-free next launch. */
export function applyAccent(input: string): string {
  const hex = normalizeHex(input) ?? DEFAULT_ACCENT;
  const root = document.documentElement.style;
  for (const [k, v] of Object.entries(accentVars(hex))) root.setProperty(k, v);
  try {
    localStorage.setItem(STORAGE_KEY, hex);
  } catch {
    /* storage unavailable */
  }
  return hex;
}

export function storedAccent(): string {
  try {
    return normalizeHex(localStorage.getItem(STORAGE_KEY) ?? "") ?? DEFAULT_ACCENT;
  } catch {
    return DEFAULT_ACCENT;
  }
}
