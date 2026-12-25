import { t } from "../../lib/i18n";
import { useEffect, useState } from "react";

interface Props {
  value: string;
  onCommit: (label: string) => void;
  disabled?: boolean;
}

/** Segment name field: commits on Enter or blur, so one rename is one undo step. */
export function LabelInput({ value, onCommit, disabled }: Props) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const commit = () => {
    const label = text.trim();
    setText(label);
    if (label !== value) onCommit(label);
  };
  return (
    <input
      className="input !min-h-[26px]"
      value={text}
      placeholder={t("Name")}
      aria-label={t("Segment name")}
      title={t("Optional name, added to the file name when segments are exported as separate files")}
      maxLength={100}
      disabled={disabled}
      spellCheck={false}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") setText(value);
      }}
    />
  );
}
