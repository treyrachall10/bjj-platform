"use client";

import { useEffect, useState } from "react";
import { getHealthLive } from "@/shared/api/api-client";
import { StatusCard, type CheckState } from "@/shared/components/status-card";

export function BrowserHealthCheck({ apiBaseUrl }: { apiBaseUrl: string }) {
  const [state, setState] = useState<CheckState>({ kind: "checking" });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let cancelled = false;
    void getHealthLive(apiBaseUrl).then((result) => {
      if (!cancelled) {
        setState(result.ok ? { kind: "ok" } : { kind: "error", problem: result.problem });
      }
    });
    return () => {
      cancelled = true;
    };
  }, [apiBaseUrl, attempt]);

  const recheck = () => {
    setState({ kind: "checking" });
    setAttempt((n) => n + 1);
  };

  return (
    <StatusCard
      title="Browser check"
      description="This browser calls the API directly, which exercises CORS."
      state={state}
      action={
        <button
          type="button"
          onClick={recheck}
          disabled={state.kind === "checking"}
          className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-900 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:cursor-not-allowed disabled:opacity-60"
        >
          Check again
        </button>
      }
    />
  );
}
