# ADR-0008: Frontend foundation

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), who approved decision D7 (frontend foundation) and D3 (configuration approach) of the M1 plan; see [ADR-0001](0001-m1-approved-decisions-index.md)

## Context

M1 slice M1-08 needs a frontend that runs in the three environments (`dev-local`, `dev-cloud`, `production`) and proves connectivity to the backend. `docs/ARCHITECTURE.md` section 10 names Next.js, TypeScript, and Tailwind CSS. Frontend component organization, server and client state, routing conventions, the design system, and authentication flows are deferred (`AGENTS.md` "Still open"). The foundation must not decide them by accident.

## Decision

- Next.js (current stable, pinned exactly) with the App Router, TypeScript with `strict`, Tailwind CSS, and ESLint. npm is the package manager and `package-lock.json` is committed. Node.js 26 (the active LTS line when this was written) is pinned in `.nvmrc` and `engines`, with `engine-strict` in `.npmrc`.
- Tailwind is wired through the Turbopack loader documented by the pinned Next.js version, with no PostCSS configuration.
- Configuration is two public variables, `NEXT_PUBLIC_APP_ENV` and `NEXT_PUBLIC_API_BASE_URL`, validated in one place (`src/config/env.ts`). `next.config.ts` runs the validation so dev, build, and start fail fast with every problem listed. `dev-cloud` and `production` must use `https` and a DNS host name that is not local or an IP literal, which is the check that production does not point at dev-local hosts.
- Non-secret per-environment files live in `frontend/env/` (D3). A small script, `scripts/with-env.mjs`, loads one with Node's built-in `process.loadEnvFile` and then runs Next.js. Real environment variables win over the file. No dotenv dependency is added. Node's `--env-file` flag was tried first and rejected because Next.js re-spawns itself with the flag copied into `NODE_OPTIONS`, which Node refuses.
- `NEXT_PUBLIC_*` values are public by definition and are inlined at build time, so there is one build per environment.
- One page shows the environment badge, the API base URL, and two checks of `GET /api/v1/health/live` (the health contract in the M1 plan): one from the Next.js server and one from the browser, which exercises CORS. A small API client turns RFC 9457 problem responses and network failures into a friendly error state.
- Out of scope and still open: state management, data-fetching libraries, UI component libraries, routing conventions, design system, authentication, frontend telemetry, Vercel project setup, a Dockerfile, and frontend tests (M1-10 owns test tooling).

## Alternatives considered

- pnpm, the Pages Router, or JavaScript: rejected in D7.
- A dotenv package or `node --env-file`: rejected as above.
- Reading the variables only at runtime on the server and passing them to the client: it would hide the build-time inlining that Vercel and similar hosts apply to `NEXT_PUBLIC_*`, so the build-per-environment rule would be easy to forget.
- Experimental Next.js options from the scaffold (`cacheComponents`, `partialPrefetching`): removed because they change data-fetching semantics before any decision on caching.

## Consequences

- The three environments differ only by configuration; the code is identical.
- Installs and builds require Node 26. Bumping the pin is a one-line change in `.nvmrc` and `engines`.
- The dev-cloud and production files hold placeholder `*.example` hosts until those environments exist.
- The backend must list the frontend origin in `BJJ_CORS_ALLOWED_ORIGINS`.
- The browser logs failed network requests to its console on its own, so an unreachable API shows a browser-generated "Failed to load resource" line even though the page handles the failure and throws no error.
