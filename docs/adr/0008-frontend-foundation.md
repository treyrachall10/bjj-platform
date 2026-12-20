# ADR-0008: Frontend foundation

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), who approved decision D7 (frontend foundation) and D3 (configuration approach) of the M1 plan; see [ADR-0001](0001-m1-approved-decisions-index.md)

## Context

M1 slice M1-08 needs a frontend that runs in the three environments (`dev-local`, `dev-cloud`, `production`) and proves connectivity to the backend. `docs/ARCHITECTURE.md` section 10 names Next.js, TypeScript, and Tailwind CSS. The user has since approved the frontend code architecture (`AGENTS.md` "Frontend architecture (approved)", `docs/ARCHITECTURE.md` section 10.1): feature-based organization under the App Router, the smart/presentational component pattern, and a `shared/` directory for genuinely reusable code, with directories created only when needed. A state management library, the design system and UI component library, and the frontend authentication flow remain open, and the foundation must not decide them by accident.

## Decision

- Next.js (current stable, pinned exactly) with the App Router, TypeScript with `strict`, Tailwind CSS, and ESLint. npm is the package manager and `package-lock.json` is committed. Node.js 26 (the active LTS line when this was written) is pinned in `.nvmrc` and `engines`, with `engine-strict` in `.npmrc`.
- Tailwind is wired through the Turbopack loader documented by the pinned Next.js version, with no PostCSS configuration.
- Configuration is two public variables, `NEXT_PUBLIC_APP_ENV` and `NEXT_PUBLIC_API_BASE_URL`, validated in one place (`src/shared/utils/env.ts`). `next.config.ts` runs the validation so dev, build, and start fail fast with every problem listed. `dev-cloud` and `production` must use `https` and a DNS host name that is not local or an IP literal, which is the check that production does not point at dev-local hosts.
- Non-secret per-environment files live in `frontend/env/` (D3). A small script, `scripts/with-env.mjs`, loads one with Node's built-in `process.loadEnvFile` and then runs Next.js. Real environment variables win over the file. No dotenv dependency is added. Node's `--env-file` flag was tried first and rejected because Next.js re-spawns itself with the flag copied into `NODE_OPTIONS`, which Node refuses.
- `NEXT_PUBLIC_*` values are public by definition and are inlined at build time, so there is one build per environment.
- One page shows the environment badge, the API base URL, and two checks of `GET /api/v1/health/live` (the health contract in the M1 plan): one from the Next.js server and one from the browser, which exercises CORS. A small API client turns RFC 9457 problem responses and network failures into a friendly error state.
- Code layout follows section 10.1 and creates only what the page needs. Reusable presentational components (`StatusCard`, `EnvBadge`) are in `src/shared/components/`, the API client in `src/shared/api/`, and the environment helpers in `src/shared/utils/`. The root page (`src/app/page.tsx`) is the smart component by default: it reads the configuration and performs the server-side check, then passes plain props to the presentational components. No `_data-access`, domain, `hooks`, or other directories exist yet.
- The browser-side health check is the one independent smart container, in `src/app/_containers/browser-health-check.tsx`, because it belongs only to the root page. It is justified because it must run in the browser (an effect, state, and a re-check action) to exercise CORS between the browser and the API, which a server-side fetch cannot do. It reuses the shared API client and `StatusCard`.
- Out of scope and still open: a state management library, data-fetching libraries, the design system and UI component libraries, authentication, frontend telemetry, Vercel project setup, a Dockerfile, and frontend tests (M1-10 owns test tooling).

## Alternatives considered

- pnpm, the Pages Router, or JavaScript: rejected in D7.
- A dotenv package or `node --env-file`: rejected as above.
- Reading the variables only at runtime on the server and passing them to the client: it would hide the build-time inlining that Vercel and similar hosts apply to `NEXT_PUBLIC_*`, so the build-per-environment rule would be easy to forget.
- Putting all components in a flat `components/` directory: rejected in favor of the approved section 10.1 layout.
- Experimental Next.js options from the scaffold (`cacheComponents`, `partialPrefetching`): removed because they change data-fetching semantics before any decision on caching.

## Consequences

- The three environments differ only by configuration; the code is identical.
- Installs and builds require Node 26. Bumping the pin is a one-line change in `.nvmrc` and `engines`.
- The dev-cloud and production files hold placeholder `*.example` hosts until those environments exist.
- The backend must list the frontend origin in `BJJ_CORS_ALLOWED_ORIGINS`.
- The browser logs failed network requests to its console on its own, so an unreachable API shows a browser-generated "Failed to load resource" line even though the page handles the failure and throws no error.
