import { useEffect, useState } from "react";
import { Check, Copy, TerminalSquare } from "lucide-react";
import { t, tb } from "../lib/i18n";

import { copyText } from "../lib/clipboard";
import * as ipc from "../lib/ipc";
import type { Plan } from "../lib/types";

/** Live preview of the exact ffmpeg commands an export will run. */
export function CommandPreview({ load, deps }: { load: () => Promise<Plan> | null; deps: unknown[] }) {
  const [plan, setPlan] = useState<Plan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      const p = load();
      if (!p) {
        setPlan(null);
        setError(null);
        return;
      }
      p.then((r) => live && (setPlan(r), setError(null))).catch((e) => live && (setPlan(null), setError(ipc.errorMessage(e))));
    }, 200);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, deps);

  const copy = async () => {
    if (!plan) return;
    await copyText(plan.commands.join("\n"));
    setCopied(true);
    setTimeout(() => setCopied(false), 1200);
  };

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <TerminalSquare size={13} strokeWidth={1.5} className="text-muted" />
        <span className="field-label mb-0">{plan && plan.commands.length > 1 ? t("ffmpeg commands ({n})", { n: plan.commands.length }) : t("ffmpeg command")}</span>
        <button className="btn icon ghost ml-auto" onClick={copy} disabled={!plan} title={t("Copy to clipboard")}>
          {copied ? <Check size={13} strokeWidth={1.5} className="text-ok" /> : <Copy size={13} strokeWidth={1.5} />}
        </button>
      </div>
      <div className="max-h-[220px] overflow-y-auto rounded-xs border border-line bg-bg p-2.5">
        {error && <p className="code text-err">{error}</p>}
        {!error && !plan && <p className="code text-dim">…</p>}
        {plan?.commands.map((c, i) => (
          <div key={i} className={i ? "mt-2 border-t border-line pt-2" : ""}>
            {plan.commands.length > 1 && <div className="mb-1 text-[11px] tracking-[0.12em] text-dim uppercase">{tb(plan.steps[i]?.label ?? "")}</div>}
            <p className="code">{c}</p>
          </div>
        ))}
      </div>
      {plan && (
        <div className="flex flex-col gap-0.5">
          {plan.outputs.map((o) => (
            <span key={o} className="num truncate text-[11px] text-accent" title={o}>
              → {o}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
