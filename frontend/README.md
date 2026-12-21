# Frontend

Next.js (App Router), TypeScript, and Tailwind CSS. This is the M1 foundation: one page that shows the active environment, the API base URL, and whether the backend answers `GET /api/v1/health/live` from both the Next.js server and the browser. A state management library, UI component libraries, a design system, authentication, and telemetry are deliberately not included (still open). See [ADR-0008](../docs/adr/0008-frontend-foundation.md).

## Code layout

Follows the approved frontend architecture in `AGENTS.md` and `docs/ARCHITECTURE.md` section 10.1 (feature-based under the App Router; directories are created only when needed).

| Path | Contents |
| --- | --- |
| `src/app/page.tsx` | Root page, the smart component: reads the config, does the server-side check, passes props down |
| `src/app/_containers/` | Smart container private to the root page: `browser-health-check.tsx` (runs in the browser on purpose, to exercise CORS) |
| `src/shared/components/` | Reusable presentational components (`status-card`, `env-badge`) |
| `src/shared/api/` | API client (`getHealthLive`, problem+json handling) |
| `src/shared/utils/` | Environment validation (`env.ts`, also used by `next.config.ts`) |

## Prerequisites

Node.js 26 (the active LTS line; `.nvmrc` and `engines` pin it) and npm. `.npmrc` sets `engine-strict`, so installs fail on other Node majors.

```bash
nvm use
npm ci
```

## Environments

Each environment has a committed, non-secret file in `env/`. Every `NEXT_PUBLIC_*` value is inlined into the browser bundle, so it is public and must never hold a secret.

| Environment | File | `NEXT_PUBLIC_API_BASE_URL` in the file |
| --- | --- | --- |
| `dev-local` | `env/dev-local.env` | `http://localhost:8080` |
| `dev-cloud` | `env/dev-cloud.env` | placeholder (`*.example`), replace when the environment exists |
| `production` | `env/production.env` | placeholder (`*.example`), replace when the environment exists |

Variables already set in the real environment take precedence over the file, so a platform can inject its own values.

`next.config.ts` validates both variables whenever Next.js starts or builds and fails with every problem listed. `dev-cloud` and `production` must use `https` and must not point at a local host or an IP address.

`NEXT_PUBLIC_*` values are fixed at build time. Build once per environment and start that build with the same environment.

## Commands

| Command | Purpose |
| --- | --- |
| `npm run dev:local`, `npm run dev:cloud` | Development server on http://localhost:3000 with the chosen environment |
| `npm run build:local`, `build:cloud`, `build:production` | Production build for that environment |
| `npm run start:local`, `start:cloud`, `start:production` | Serve the build made for that environment |
| `npm run build`, `npm start` | Same, using only variables already in the environment (for hosting platforms) |
| `npm run lint` | ESLint |
| `npm run typecheck` | Generates Next.js route types and runs `tsc --noEmit` (independent of the environment values) |
| `npm test` | Vitest unit tests |
| `npm run test:e2e` | Playwright smoke test against the dev-local server |

The backend must list the frontend origin (for example `http://localhost:3000`) in `BJJ_CORS_ALLOWED_ORIGINS` for the browser check to succeed.
