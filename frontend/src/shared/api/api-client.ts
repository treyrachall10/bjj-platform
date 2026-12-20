/** RFC 9457 Problem Details as returned by the backend (`application/problem+json`). */
export interface ProblemDetails {
  type?: string;
  title: string;
  status?: number;
  detail?: string;
  instance?: string;
}

export type HealthResult = { ok: true } | { ok: false; problem: ProblemDetails };

const REQUEST_TIMEOUT_MS = 5000;

const UNREACHABLE: ProblemDetails = {
  title: "The API is unreachable",
  detail: "The request did not complete. The API may be stopped, or the browser may have blocked it (for example by CORS).",
};

function isProblemDetails(value: unknown): value is ProblemDetails {
  return typeof value === "object" && value !== null && typeof (value as { title?: unknown }).title === "string";
}

async function toProblem(response: Response): Promise<ProblemDetails> {
  const isProblemJson = response.headers.get("content-type")?.includes("application/problem+json");
  if (isProblemJson) {
    const body: unknown = await response.json().catch(() => undefined);
    if (isProblemDetails(body)) {
      return body;
    }
  }
  return { title: "Unexpected API response", status: response.status };
}

export async function getHealthLive(apiBaseUrl: string): Promise<HealthResult> {
  try {
    const response = await fetch(`${apiBaseUrl}/api/v1/health/live`, {
      headers: { Accept: "application/json" },
      cache: "no-store",
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    });
    if (!response.ok) {
      return { ok: false, problem: await toProblem(response) };
    }
    const body: unknown = await response.json().catch(() => undefined);
    if (typeof body === "object" && body !== null && (body as { status?: unknown }).status === "ok") {
      return { ok: true };
    }
    return { ok: false, problem: { title: "Unexpected API response", status: response.status } };
  } catch {
    return { ok: false, problem: UNREACHABLE };
  }
}
