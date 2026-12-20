import type { ReactNode } from "react";
import type { ProblemDetails } from "@/shared/api/api-client";

export type CheckState = { kind: "checking" } | { kind: "ok" } | { kind: "error"; problem: ProblemDetails };

const STATE_STYLES = {
  checking: { label: "Checking", badge: "bg-slate-100 text-slate-800 ring-slate-300" },
  ok: { label: "OK", badge: "bg-emerald-100 text-emerald-900 ring-emerald-300" },
  error: { label: "Unavailable", badge: "bg-red-100 text-red-900 ring-red-300" },
} as const;

interface StatusCardProps {
  title: string;
  description: string;
  state: CheckState;
  action?: ReactNode;
}

export function StatusCard({ title, description, state, action }: StatusCardProps) {
  const style = STATE_STYLES[state.kind];
  return (
    <section className="rounded-lg border border-slate-200 bg-white p-4 shadow-sm sm:p-5">
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold text-slate-900">{title}</h2>
          <p className="mt-1 text-sm text-slate-600">{description}</p>
        </div>
        <span
          role="status"
          className={`shrink-0 rounded-full px-2.5 py-0.5 text-xs font-medium ring-1 ring-inset ${style.badge}`}
        >
          {style.label}
        </span>
      </div>
      {state.kind === "error" && (
        <div className="mt-4 rounded-md border border-red-200 bg-red-50 p-3 text-sm text-red-900">
          <p className="font-medium">{state.problem.title}</p>
          {state.problem.detail && <p className="mt-1">{state.problem.detail}</p>}
          {state.problem.status !== undefined && <p className="mt-1">HTTP status {state.problem.status}</p>}
          {state.problem.instance && <p className="mt-1 break-all">Reference {state.problem.instance}</p>}
        </div>
      )}
      {action && <div className="mt-4">{action}</div>}
    </section>
  );
}
