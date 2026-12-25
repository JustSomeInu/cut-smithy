import { useEffect, useState } from "react";

interface Props {
  label: string;
  unit?: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (n: number) => void;
  disabled?: boolean;
}

/** Labelled number field: clamps on blur, and ↑/↓ change the value by `step`. */
export function NumberInput({ label, unit, value, min, max, step, onChange, disabled }: Props) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const apply = (n: number) => {
    const next = Number.isFinite(n) ? Number(Math.min(max, Math.max(min, n)).toFixed(3)) : value;
    setText(String(next));
    if (next !== value) onChange(next);
  };
  const parsed = () => (text.trim() ? Number(text.replace(",", ".")) : NaN);
  return (
    <label className="block">
      <span className="field-label">
        {label}
        {unit && <span className="dim">{unit}</span>}
      </span>
      <input
        className="input"
        inputMode="decimal"
        value={text}
        disabled={disabled}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => apply(parsed())}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            apply(parsed() + (e.key === "ArrowUp" ? step : -step));
          }
        }}
      />
    </label>
  );
}
