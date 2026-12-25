import type { ReactNode } from "react";

/** Numbered sidebar panel (ytdlp-gui style headings). */
export function Section({ title, note, actions, children, className = "" }: { title: string; note?: ReactNode; actions?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={`panel p-4 ${className}`}>
      <div className="panel-head">
        <span className="idx" />
        <h2>{title}</h2>
        {note != null && <span className="head-note">{note}</span>}
        {actions && <div className="ml-auto flex items-center gap-1">{actions}</div>}
      </div>
      {children}
    </section>
  );
}
