// Texts in the user's language. The English text is the key, de.ts has the
// German ones, and what is missing there stays English. `cargo test` checks that
// every text used has an entry (src-tauri/src/language_tests.rs), so keys are
// written out: t("…"), tn(n, "…", "…"), or N("…") for a text translated later.
// "Text|note" tells apart what is one word in English only.

import { DE } from "./de";

export type Language = "auto" | "en" | "de";

const dictionary = new Map(Object.entries(DE));
let german = false;

declare global {
  interface Window {
    /** The language chosen in Smithy Hub for all apps, or "". Set by the backend. */
    SMITHY_LANGUAGE?: string;
  }
}

/** "auto" follows Smithy Hub, then the system. */
export function setLanguage(wanted: Language) {
  const system = window.SMITHY_LANGUAGE || navigator.languages?.[0] || navigator.language || "";
  german = wanted === "de" || (wanted === "auto" && /^de\b/i.test(system));
  document.documentElement.lang = german ? "de" : "en";
}

/** Marks a text that is passed to t() elsewhere. */
export const N = (text: string) => text;

type Values = Record<string, string | number | null | undefined>;

/** The text in the user's language, with {name} filled in from `values`. */
export function t(key: string, values: Values = {}): string {
  const text = (german && dictionary.get(key)) || key.replace(/\|\w+$/, "");
  return text.replace(/\{(\w+)\}/g, (all, name) => String(values[name] ?? all));
}

/** One of two texts by number, which is {n} in both. */
export const tn = (n: number, one: string, many: string, values?: Values) => t(n === 1 ? one : many, { n, ...values });

/** A number for display; German has a decimal comma. */
export const num = (n: number | string) => (german ? String(n).replace(".", ",") : String(n));

/** Name of a language by its code. */
export function languageName(code: string, english: string): string {
  if (!german) return english;
  try {
    return new Intl.DisplayNames("de", { type: "language", fallback: "none" }).of(code) ?? english;
  } catch {
    return english;
  }
}

// ---- messages from the backend, which speaks English only

const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** Parts of a message that are messages themselves. */
const NESTED = new Set(["reason"]);

const patterns = [...dictionary.keys()]
  .filter((key) => /\{\w+\}/.test(key) && key.replace(/\{\w+\}/g, "").length > 3)
  .sort((a, b) => b.replace(/\{\w+\}/g, "").length - a.replace(/\{\w+\}/g, "").length)
  .map((key) => ({
    key,
    names: [...key.matchAll(/\{(\w+)\}/g)].map((m) => m[1]),
    expression: new RegExp(`^${key.split(/\{\w+\}/).map(escaped).join("([^]+?)")}$`),
  }));

/** A message from the backend. What is not known stays as it is. */
export function tb(message: string): string {
  if (!german) return message;
  if (dictionary.has(message)) return t(message);
  for (const { key, names, expression } of patterns) {
    const m = expression.exec(message);
    if (m) return t(key, Object.fromEntries(names.map((name, i) => [name, NESTED.has(name) ? tb(m[i + 1]) : m[i + 1]])));
  }
  return message;
}

/** Several of them, one per line; some start with a file name. */
export const tbLines = (text: string) =>
  text
    .split("\n")
    .map((line) => {
      const done = tb(line);
      const [, file, rest] = (done === line && /^(.+?): (.+)$/.exec(line)) || [];
      return rest ? `${file}: ${tb(rest)}` : done;
    })
    .join("\n");
