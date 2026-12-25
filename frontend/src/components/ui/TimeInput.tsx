import { useEffect, useState } from "react";
import { formatTime, parseTime } from "../../lib/format";

interface Props {
  value: number;
  onCommit: (t: number) => void;
  className?: string;
  title?: string;
  disabled?: boolean;
}

/** Timecode field: shows hh:mm:ss.mmm, accepts that, mm:ss or seconds. */
export function TimeInput({ value, onCommit, className = "", title, disabled }: Props) {
  const [text, setText] = useState(formatTime(value));
  const [editing, setEditing] = useState(false);
  useEffect(() => {
    if (!editing) setText(formatTime(value));
  }, [value, editing]);
  const commit = () => {
    setEditing(false);
    const t = parseTime(text);
    if (t === null) setText(formatTime(value));
    else onCommit(t);
  };
  return (
    <input
      className={`input timecode ${className}`}
      value={text}
      title={title}
      disabled={disabled}
      spellCheck={false}
      onFocus={(e) => {
        setEditing(true);
        e.currentTarget.select();
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          setText(formatTime(value));
          setEditing(false);
          requestAnimationFrame(() => (e.target as HTMLInputElement).blur());
        }
      }}
    />
  );
}
