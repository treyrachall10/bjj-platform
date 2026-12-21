# ADR-0009: Environment configuration conventions and secrets hygiene

- Status: Accepted
- Date: 2026-12-21
- Approved by: Project owner (repository owner), who approved decision D3 of the M1 plan (see [ADR-0001](0001-m1-approved-decisions-index.md)) and slice M1-09

## Context

`AGENTS.md` requires environment-specific configuration without duplicating application code, three environments (`dev-local`, `dev-cloud`, `production`), and secrets kept out of source control. Decision D3, approved in ADR-0001, chooses plain environment variables and a typed config struct, committed non-secret per-environment files, and secrets from untracked local files or platform environment variables. A configuration crate and a cloud secrets provider are approved as *not chosen* for M1: this slice must not pick them. M1-05 recorded that the default database `sslmode=prefer` can fall back to plaintext, so cloud URLs need an explicit stricter mode.

## Decision

- Configuration stays plain environment variables. The backend builds `AppConfig` in `backend/app/src/config/`. The frontend validates `NEXT_PUBLIC_*` in one module. No `figment`, `config`, `dotenvy`, or secrets-manager SDK is added.
- Non-secret backend values live in `config/{dev-local,dev-cloud,production}.env`. Non-secret frontend values live in `frontend/env/`. Cloud files use `*.example` placeholders and contain no credentials and no real hostnames.
- Real environment variables override file values. Local secrets live in untracked `config/*.secrets.env`. Cloud secrets are platform-provided environment variables. The provider (and whether that is Google Cloud Secret Manager at runtime) is not decided here and is not wired.
- Each backend env file labels itself with `BJJ_ENV`. A production or dev-cloud file cannot be loaded under `BJJ_ENV=dev-local`, and a local file cannot be loaded as cloud.
- `docs/CONFIGURATION.md` is the variable catalog for backend, frontend and Compose, including `BJJ_DATABASE_MAX_CONNECTIONS`, the `BJJ_DB_*` Compose variables, `OTEL_SDK_DISABLED`, and `BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT`.
- In `dev-cloud` and `production`, `BJJ_DATABASE_URL` is checked against the connection SQLx 0.9.1 will open. The final SSL mode must be `require`, `verify-ca`, or `verify-full`, including after duplicate `sslmode` or `ssl-mode` values. The effective host must not be loopback, `localhost`, an IPv4-mapped loopback address, or a unix socket, including when the exact query keys `host` or `hostaddr` change the connection. Process `PGHOST` or `PGHOSTADDR` is refused when it would change the connection away from the URL alone. SQLx ignores case-variant query keys, so those keys do not count as an override.
- `.gitleaks.toml` extends default secret scanning and leaves default rules on for every file. The documented development-only database password is allowlisted with a rule-level allowlist, and only on the files permitted to name it.
- Production sampling of `1.0` is allowed and logged as a warning; it is not a startup failure.

## Alternatives considered

- `figment` or the `config` crate: rejected by D3; they would decide deferred tooling.
- `dotenvy` in the backend: rejected; Node's `process.loadEnvFile` already covers the frontend, and the backend can take variables from the process environment after a documented local source step.
- Committing `BJJ_DATABASE_URL` in `config/dev-local.env`: rejected; the URL carries a password, even a development-only one. The Compose URL stays in `.env.example`.
- Failing startup when production samples every trace: rejected; the plan treats that combination as warn-only.

## Consequences

- Operators and later CD work consume environment variables, not a config framework. These files are documentation and local defaults until a deployment pipeline exists.
- Changing a catalogued variable without updating `docs/CONFIGURATION.md` fails `config_files.rs`.
- Cloud database connections cannot silently fall back to plaintext.
- The secrets provider, config crate, IaC, and real cloud endpoints stay open.
