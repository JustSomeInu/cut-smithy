import { N, t, type Language } from "../lib/i18n";

/** Languages are named in themselves, so that everyone finds their own. */
const SELF = { en: N("English"), de: "Deutsch" };

export function LanguageSelect({ value, onChange }: { value: Language; onChange: (l: Language) => void }) {
  return (
    <select className="select !w-auto flex-none !font-sans" aria-label={t("Language of the app")} title={t("Language of the app")} value={value} onChange={(e) => onChange(e.target.value as Language)}>
      <option value="auto">{t("Automatic")}</option>
      <option value="en">{SELF.en}</option>
      <option value="de">{SELF.de}</option>
    </select>
  );
}
