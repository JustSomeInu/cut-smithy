import { N } from "./i18n";

/** Copy text. The older way works where the webview refuses the newer one. */
export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    document.body.append(area);
    area.select();
    const done = document.execCommand("copy");
    area.remove();
    if (!done) throw new Error(N("The text could not be copied"));
  }
}
