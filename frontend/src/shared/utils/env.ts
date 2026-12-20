export const APP_ENVS = ["dev-local", "dev-cloud", "production"] as const;

export type AppEnv = (typeof APP_ENVS)[number];

export interface AppConfig {
  appEnv: AppEnv;
  /** Origin of the backend API without a trailing slash. Versioned paths are appended by the API client. */
  apiBaseUrl: string;
}

export interface RawEnv {
  appEnv: string | undefined;
  apiBaseUrl: string | undefined;
}

const IPV4_LITERAL = /^\d{1,3}(\.\d{1,3}){3}$/;

/**
 * True for hosts that only make sense on a developer machine or private network. Any IP literal is
 * treated as local because deployed API hosts are DNS names; this also covers 127.0.0.0/8, RFC 1918
 * ranges, and IPv4-mapped IPv6 forms without maintaining range tables.
 */
function isLocalHost(hostname: string): boolean {
  const host = hostname.replace(/\.$/, "");
  return (
    IPV4_LITERAL.test(host) ||
    host.startsWith("[") ||
    host === "localhost" ||
    host === "host.docker.internal" ||
    host.endsWith(".localhost") ||
    host.endsWith(".local")
  );
}

function isAppEnv(value: string): value is AppEnv {
  return (APP_ENVS as readonly string[]).includes(value);
}

/**
 * Validates the public environment variables and collects every problem so one run reports them all.
 * NEXT_PUBLIC_* values are inlined into the browser bundle: they are public and must never be secret.
 */
export function parseEnv(raw: RawEnv): AppConfig {
  const errors: string[] = [];

  let appEnv: AppEnv | undefined;
  if (!raw.appEnv) {
    errors.push(`NEXT_PUBLIC_APP_ENV is required (one of: ${APP_ENVS.join(", ")}).`);
  } else if (isAppEnv(raw.appEnv)) {
    appEnv = raw.appEnv;
  } else {
    errors.push(`NEXT_PUBLIC_APP_ENV must be one of: ${APP_ENVS.join(", ")}.`);
  }

  let apiBaseUrl: string | undefined;
  if (!raw.apiBaseUrl) {
    errors.push("NEXT_PUBLIC_API_BASE_URL is required (for example http://localhost:8080).");
  } else {
    const url = URL.parse(raw.apiBaseUrl);
    if (!url) {
      errors.push("NEXT_PUBLIC_API_BASE_URL must be an absolute URL.");
    } else if (url.protocol !== "http:" && url.protocol !== "https:") {
      errors.push("NEXT_PUBLIC_API_BASE_URL must use http or https.");
    } else if (url.username || url.password) {
      errors.push("NEXT_PUBLIC_API_BASE_URL must not contain credentials; it is public.");
    } else if (url.pathname !== "/" || url.search || url.hash) {
      errors.push("NEXT_PUBLIC_API_BASE_URL must be an origin only, without a path, query or fragment.");
    } else {
      apiBaseUrl = url.origin;
      if (appEnv && appEnv !== "dev-local") {
        if (url.protocol !== "https:") {
          errors.push(`NEXT_PUBLIC_API_BASE_URL must use https when NEXT_PUBLIC_APP_ENV is ${appEnv}.`);
        }
        if (isLocalHost(url.hostname)) {
          errors.push(`NEXT_PUBLIC_API_BASE_URL must not point at a local host or IP address when NEXT_PUBLIC_APP_ENV is ${appEnv}.`);
        }
      }
    }
  }

  if (errors.length > 0 || !appEnv || !apiBaseUrl) {
    throw new Error(`Invalid frontend environment configuration:\n${errors.map((e) => `  - ${e}`).join("\n")}`);
  }
  return { appEnv, apiBaseUrl };
}

// Each NEXT_PUBLIC_* variable must be referenced literally so Next.js can inline it into the browser bundle.
export function loadEnv(): AppConfig {
  return parseEnv({
    appEnv: process.env.NEXT_PUBLIC_APP_ENV,
    apiBaseUrl: process.env.NEXT_PUBLIC_API_BASE_URL,
  });
}

export const config: AppConfig = loadEnv();
