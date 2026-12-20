import { BrowserHealthCheck } from "@/app/_containers/browser-health-check";
import { EnvBadge } from "@/shared/components/env-badge";
import { StatusCard } from "@/shared/components/status-card";
import { config } from "@/shared/utils/env";
import { getHealthLive } from "@/shared/api/api-client";

// The server-side check must run per request, not at build time.
export const dynamic = "force-dynamic";

export default async function Home() {
  const serverHealth = await getHealthLive(config.apiBaseUrl);

  return (
    <main className="mx-auto flex w-full max-w-3xl flex-1 flex-col gap-6 px-4 py-8 sm:px-6 sm:py-12">
      <header className="flex flex-col gap-3">
        <h1 className="text-2xl font-bold tracking-tight sm:text-3xl">BJJ Platform</h1>
        <dl className="grid grid-cols-1 gap-x-6 gap-y-2 text-sm sm:grid-cols-[max-content_1fr] sm:items-center">
          <dt className="font-medium text-slate-600">Environment</dt>
          <dd>
            <EnvBadge appEnv={config.appEnv} />
          </dd>
          <dt className="font-medium text-slate-600">API base URL</dt>
          <dd className="break-all font-mono text-slate-900">{config.apiBaseUrl}</dd>
        </dl>
      </header>
      <StatusCard
        title="Server check"
        description="The Next.js server calls the API when this page is rendered."
        state={serverHealth.ok ? { kind: "ok" } : { kind: "error", problem: serverHealth.problem }}
      />
      <BrowserHealthCheck apiBaseUrl={config.apiBaseUrl} />
    </main>
  );
}
