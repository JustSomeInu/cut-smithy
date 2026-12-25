import { FolderSymlink, RotateCcw } from "lucide-react";
import { t } from "../lib/i18n";
import { useStore } from "../lib/store";
import { pickOutputDir } from "../lib/actions";

/** Output folder selector; empty means "next to the source file". */
export function OutputPicker({ disabled, compact }: { disabled?: boolean; compact?: boolean }) {
  const dir = useStore((s) => s.config.output_dir);
  const setConfig = useStore((s) => s.setConfig);
  return (
    <div className="flex min-w-0 items-center gap-1.5">
      <button
        className={`input flex min-w-0 cursor-pointer items-center gap-2 text-left ${compact ? "max-w-[260px]" : ""}`}
        onClick={async () => {
          const d = await pickOutputDir(dir);
          if (d) setConfig({ output_dir: d });
        }}
        disabled={disabled}
        title={dir ?? t("Next to the source file")}
      >
        <FolderSymlink size={13} strokeWidth={1.5} className={`flex-none ${disabled ? "" : "text-muted"}`} />
        <span className={`truncate ${dir || disabled ? "" : "text-muted"}`} style={{ direction: "rtl" }}>
          <bdi>{dir ?? t("Next to source")}</bdi>
        </span>
      </button>
      {dir && (
        <button className="btn icon ghost" onClick={() => setConfig({ output_dir: null })} title={t("Save next to the source file")} disabled={disabled}>
          <RotateCcw size={13} strokeWidth={1.5} />
        </button>
      )}
    </div>
  );
}
