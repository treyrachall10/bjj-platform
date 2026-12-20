# ADR-0001: M1 approved decisions index

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), who approved the M1 Project Foundation plan and the recommended answer to every decision D1 to D16 in section 9 of that plan

## Context

Milestone M1 (Project Foundation) was planned in `m1-project-foundation.plan.md`. Section 9 of the plan listed sixteen decisions that needed explicit approval before implementation, because several touch items that `AGENTS.md` and `docs/ARCHITECTURE.md` list as open. This ADR is the single index of those approvals so later slices and agents can cite them. Each slice that implements a decision records its own detailed ADR (for example the Compose layout, the configuration approach, and the frontend foundation); this document only indexes the approved answers.

## Decision

Every decision below was approved with the plan's recommended answer.

| ID | Topic | Approved decision | Primary slices |
| --- | --- | --- | --- |
| D1 | Testing strategy | Backend: built-in `cargo test` with `#[tokio::test]`; API tests with `tower::ServiceExt::oneshot`; real PostgreSQL (Compose locally, service container in CI) for database tests; hand-written fakes for ports, no mock framework; architecture tests with `cargo_metadata`; `cargo-nextest` optional. Frontend: Vitest and Testing Library; Playwright for browser automation and smoke end-to-end. No coverage thresholds. | M1-05, M1-10, M1-11 |
| D2 | CI/CD scope | GitHub Actions CI only: format, clippy, build, tests with a PostgreSQL service, architecture test, `cargo-deny`, frontend lint/typecheck/test/build, Compose config, gitleaks, actionlint. One aggregate required check, PR template, CODEOWNERS, optional Dependabot. No CD, registry pushes, or cloud authentication. Repository rulesets are applied manually by the owner. | M1-11 |
| D3 | Configuration approach | Plain environment variables and a typed config struct. Committed non-secret per-environment files in `config/` and `frontend/env/`. Secrets via untracked local files or platform-provided environment variables. No config crate and no secrets provider chosen by M1. | M1-02, M1-08, M1-09 |
| D4 | Local Compose layout | Root `compose.yaml` including `compose/db.yaml` and an optional `compose/observability.yaml`. `db` in the default profile, observability under an `observability` profile. Backend and frontend run on the host by default. No broker and no Auth0 emulator in M1. | M1-06, M1-07 |
| D5 | Migration layout and schema creation | M1 ships no migrations and no schemas. The M2 plan proposes the migration layout when the first table exists. Only runtime-checked SQL in M1 (no `sqlx::query!`). | M1-05, M2 |
| D6 | OpenAPI and Swagger | Not in M1. | M1-02, M1-03 |
| D7 | Frontend foundation | TypeScript, Next.js App Router, npm, pinned Node LTS, minimal page, no UI or state libraries. | M1-08 |
| D8 | Repository and crate layout | Layout per `docs/ARCHITECTURE.md` section 18 under `backend/`. The four module crates are created in M1 as minimal `routes()` crates. No contracts crates yet. | M1-02 |
| D9 | Unit of Work | Include the Unit of Work (trait, SQLx implementation, tests) in M1, preceded by a reviewed design note. | M1-05 |
| D10 | Health endpoints | `GET /api/v1/health/live` and `GET /api/v1/health/ready`, unauthenticated, with the response shape defined in the plan. | M1-02, M1-05, M1-08 |
| D11 | Problem Details | `type` is `about:blank` until a problem-type catalog is decided; `instance` is `urn:uuid:<request-id>`. | M1-03 |
| D12 | Telemetry transport and guards | OTLP over HTTP/protobuf with standard `OTEL_*` variables; metric names as in the plan; health probes excluded from traces but kept in metrics; dev-local refuses non-local export without an explicit override. | M1-04, M1-05 |
| D13 | Reconcile `docs/ARCHITECTURE.md` with `AGENTS.md` | The `AGENTS.md` and `docs/ARCHITECTURE.md` alignment is in progress in docs PR [#4](https://github.com/treyrachall10/bjj-platform/pull/4), separate from the M1 slices. This ADR records the user's approval of D1 to D16, including the M1 assignments for testing, CI, the local observability stack, and the configuration approach. | outside M1 slices |
| D14 | Backend Dockerfile | Deferred to the first deployment-related milestone. Not part of M1. | none |
| D15 | PostgreSQL major version in Compose | The latest Supabase-supported major version, verified at implementation time (likely 17). | M1-06 |
| D16 | PRD status and M1 acceptance criteria | `docs/PRD.md` is confirmed as approved, and the derived M1 acceptance criteria in plan section 1 are accepted. | all M1 slices |

Defaults from the plan that were also accepted: latest-stable Rust toolchain and Next.js pinned at implementation time, `unsafe_code = "forbid"` and clippy `-D warnings`, short MADR format for ADRs, loopback-only published ports, and a frontend page that also issues a browser-side fetch to exercise CORS.

## Alternatives considered

The alternatives for each decision are listed in section 9 of the M1 plan. They were not chosen.

## Consequences

- Slices M1-02 to M1-12 may rely on these decisions without asking again. A change to any of them needs a new ADR that supersedes the relevant row.
- Several approved items (D1 testing frameworks, D2 CI pipeline, D4 local observability stack) are listed in `AGENTS.md` as having no assigned milestone, or as open. The approval above assigns them to M1 as specified. `AGENTS.md` and `docs/ARCHITECTURE.md` are not edited by this ADR; aligning their wording is the separate documentation pull request referred to in D13.
- Detail not covered by these decisions stays open, including cloud provisioning, broker and local emulation, the secrets provider integration, Collector topology, pagination, caching, rate limiting, detailed authorization, frontend state and component architecture, and SLIs, SLOs, and alert thresholds.
- Each implementing slice writes its own ADR for the decision it realizes and adds it to the index in `docs/adr/README.md`.
