import { CircleAlert, CircleCheck, TriangleAlert } from "lucide-react";
import type { Issue } from "../lib/compat";

export function IssueList({ issues, okText }: { issues: Issue[]; okText?: string }) {
  if (!issues.length)
    return okText ? (
      <div className="flex items-center gap-2 text-[12px] text-ok">
        <CircleCheck size={13} strokeWidth={1.5} className="flex-none" /> {okText}
      </div>
    ) : null;
  return (
    <ul className="flex flex-col gap-1">
      {issues.map((it, i) => (
        <li key={i} className={`flex items-start gap-2 text-[12px] ${it.level === "error" ? "text-err" : "text-warn"}`}>
          {it.level === "error" ? <CircleAlert size={13} strokeWidth={1.5} className="mt-0.5 flex-none" /> : <TriangleAlert size={13} strokeWidth={1.5} className="mt-0.5 flex-none" />}
          <span>{it.text}</span>
        </li>
      ))}
    </ul>
  );
}
