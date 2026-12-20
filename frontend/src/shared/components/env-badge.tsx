import type { AppEnv } from "@/shared/utils/env";

const ENV_STYLES: Record<AppEnv, string> = {
  "dev-local": "bg-sky-100 text-sky-900 ring-sky-300",
  "dev-cloud": "bg-amber-100 text-amber-900 ring-amber-300",
  production: "bg-emerald-100 text-emerald-900 ring-emerald-300",
};

export function EnvBadge({ appEnv }: { appEnv: AppEnv }) {
  return (
    <span className={`inline-flex rounded-full px-3 py-1 text-sm font-semibold ring-1 ring-inset ${ENV_STYLES[appEnv]}`}>
      {appEnv}
    </span>
  );
}
