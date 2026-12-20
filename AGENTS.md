# Agent constraints

Mandatory. Do not invent architecture. Do not treat open items as decided. Do not treat approved technologies as a mandate to implement or provision them before their milestone.

Full record: [`/cursor/stores/self/docs/architecture.md`](/cursor/stores/self/docs/architecture.md)

Technology approvals come from [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) and are listed below. `docs/ARCHITECTURE.md` records architecture decisions (what the system is built from and how). `AGENTS.md` carries agent instructions and mandatory coding rules. The two must stay consistent. A discrepancy between them is a defect to fix in the same change that finds it; it is not resolved by precedence.

If a skill or rule disagrees with this file or that document, follow this file. Do not rewrite third-party skill packs to match.

Planner, developer, and reviewer agents must follow these constraints. Do not start application implementation from this file alone.

## Stack and shape

- Modular monolith for the primary backend.
- Stack: Rust, Cargo workspaces, Axum, Tokio, Tower and Tower HTTP, SQLx, PostgreSQL, Serde, Auth0, FFmpeg.
- Business modules: Account Management, Gym Management, Class Footage Management, Personal Roll Footage Management.
- Video processing workers deploy independently of the backend. Backend instances are stateless.
- Microservices only when justified by scaling, isolation, or independent deployment.
- No standalone API gateway initially.
- No premature CQRS, event sourcing, or extra infrastructure.

## Approved technologies

Approved by the user via `docs/ARCHITECTURE.md` (sections 3, 10, 11, 12, 13, 15, 17) and the earlier decisions recorded here. **Approved means the technology is the choice; it does not mean implement or provision it now.** What lands when is in "Implementation timing" below. Detail beyond this list lives in `docs/ARCHITECTURE.md`, which must stay consistent with this file.

| Area | Approved technology |
| --- | --- |
| Backend | Rust, Cargo workspaces, Axum, Tokio, Tower and Tower HTTP, Serde |
| Database | PostgreSQL, SQLx, SQLx Migrate (migrations tool) |
| Database hosting | Supabase (cloud environments) |
| Identity | Auth0 |
| Video processing | FFmpeg, in independently deployed workers |
| Backend and worker hosting | Google Cloud Run |
| Message broker | Google Cloud Pub/Sub, for durable messaging and critical background jobs (including video processing jobs) |
| Internal event bus | Tokio messaging primitives; approved only for loss-tolerant, non-critical in-process events. Never for critical workflows, durable messaging, or background jobs (ARCHITECTURE.md section 6.3) |
| Object storage | Cloudflare R2 |
| CDN | Cloudflare CDN (one CDN initially). The CDN is the delivery target; CDN integration is added later, and R2 presigned URLs are acceptable for private delivery until then |
| Secrets management (cloud) | Google Cloud Secret Manager |
| Frontend | Next.js (React) with the App Router, TypeScript, Tailwind CSS, npm; feature-based architecture with the smart/presentational component pattern (see "Frontend architecture") |
| Frontend hosting | Vercel |
| API documentation | OpenAPI with Swagger UI |
| Observability | OpenTelemetry, `tracing` ecosystem, OpenTelemetry Collector, Grafana Cloud (cloud environments) |
| Local infrastructure | Docker Compose (root `compose.yaml` including `compose/db.yaml`, plus an optional observability profile) |
| Source control and CI/CD | Git and GitHub, GitHub Actions (CI first; deployment pipelines later) |
| Testing | Test categories per ARCHITECTURE.md section 16. Backend: `cargo test` with `#[tokio::test]`, API tests via `tower::ServiceExt::oneshot`, real PostgreSQL for database tests, hand-written fakes for ports, architecture tests via `cargo_metadata`. Frontend: Vitest with Testing Library, Playwright |

## Implementation timing

Approved technologies are adopted when the milestone that needs them is planned, not up front. Milestones are from `docs/PRD.md` section 11 (M1 Project Foundation, M2 Account Management, M3 Gym Management, M4 Class Footage Management, M5 Personal Footage Extraction, M6 Personal Footage Management, M7 MVP Release). M1 assignments below come from the approved M1 plan (`/cursor/stores/self/plans/m1-project-foundation.plan.md`, section 9, decisions D1 to D16); M2 and later come from PRD wording. Anything neither source assigns is marked "milestone not yet assigned". Do not assign it yourself.

| Implementation or provisioning | Lands | Basis |
| --- | --- | --- |
| Cargo workspace under `backend/` (layout per `docs/ARCHITECTURE.md` section 18), minimal crates for the four business modules (no contracts crates yet), composition root, `/api/v1`, health endpoints, RFC 9457 errors, central middleware | M1 | PRD M1 "application scaffolding"; D8, D10, D11 |
| Baseline observability instrumentation (OTLP over HTTP, standard `OTEL_*` variables) | M1 | Built during initial backend scaffolding; D12 |
| Database access baseline and Unit of Work (trait, SQLx implementation, tests); runtime-checked SQL only | M1 | D9 |
| No migrations and no schemas | M1 ships none | D5 |
| Local development environment: root `compose.yaml` including `compose/db.yaml` (PostgreSQL, default profile); backend and frontend run on the host; no broker and no Auth0 emulator | M1 | PRD M1 "development environments"; D4, D15 |
| Optional local observability Compose profile (`compose/observability.yaml`: Collector, Grafana, Loki, Prometheus, Tempo) | M1 | D4 |
| Environment configuration: plain environment variables with a typed config struct, committed non-secret per-environment files (`config/`, `frontend/env/`), secrets via untracked local files or platform environment variables; no config crate and no secrets provider wired | M1 | D3 |
| Frontend scaffolding: TypeScript, Next.js App Router, Tailwind CSS, npm with pinned Node LTS, minimal page, three environment configurations; no UI or state libraries; no feature directories | M1 | PRD M1 "application scaffolding"; D7 |
| Testing foundation: `cargo test` with `#[tokio::test]`, API tests via `tower::ServiceExt::oneshot`, real PostgreSQL for database tests, hand-written fakes for ports, architecture tests via `cargo_metadata`; Vitest with Testing Library; Playwright; `docs/TESTING.md`; no coverage thresholds | M1 | D1 |
| GitHub Actions CI only (formatting, linting, build, tests, architecture tests, dependency and secret checks, frontend checks, one aggregate required check) | M1 | D2 |
| Migration layout and execution mechanism for SQLx Migrate | Proposed by M2's plan when the first table exists; each module's migrations arrive with the milestone that creates its schema | D5; ARCHITECTURE.md section 7.3 |
| Auth0 integration and JWT validation middleware | M2 | PRD M2 "authentication and account functionality" |
| Object storage (R2), presigned-URL delivery, upload, retention for class footage | M4 | PRD M4 "uploading, publishing, playback, and retention" |
| Cloudflare CDN integration for video delivery | Milestone not yet assigned (after initial presigned-URL delivery) | Added later by user decision |
| Message broker (Pub/Sub), FFmpeg workers, worker hosting on Cloud Run, job tracking | M5 | PRD M5 "background processing" |
| Production deployment | M7 | PRD M7 "deployment" |
| Deployment (CD) pipelines, container registry, cloud authentication | Milestone not yet assigned | D2 limits M1 to CI only |
| Backend Dockerfile and container image build | Milestone not yet assigned (first deployment-related milestone) | D14 defers it |
| dev-cloud provisioning (Cloud Run, Supabase, Secret Manager, Grafana Cloud, other cloud resources) | Milestone not yet assigned | ARCHITECTURE.md section 13 gives no milestone |
| Frontend feature directories and domain code per the approved structure | Created when the milestone implementing each domain needs them; none in M1 | Frontend architecture decision |
| Vercel frontend hosting setup | Milestone not yet assigned | Needed once a deployed frontend exists |
| OpenAPI generation and Swagger UI | Milestone not yet assigned; not in M1 | D6 |
| Tokio in-process event bus | Milestone not yet assigned | Only when a loss-tolerant, non-critical in-process event requirement exists |

## Frontend architecture (approved)

Approved by the user and recorded in `docs/ARCHITECTURE.md` section 10.1. Feature-based architecture with the Next.js App Router and the smart/presentational component pattern. This is approved structure, not a mandate to create it: Project Foundation (M1) creates no feature directories and no business functionality, and directories are created only when a domain needs them. The structure below lives under `frontend/` and is illustrative of the pattern:

```text
src/
├── app/
│   ├── gym/
│   │   ├── page.tsx
│   │   ├── members/
│   │   │   ├── page.tsx
│   │   │   └── _components/
│   │   ├── _components/
│   │   ├── _containers/
│   │   └── _data-access/
│   │       ├── api/
│   │       ├── store/
│   │       └── types/
│   ├── account/
│   ├── class-footage/
│   └── personal-roll/
└── shared/
    ├── components/
    ├── hooks/
    ├── api/
    └── utils/
```

Underscore-prefixed folders are private to Next.js routing (not routes). Planner, developer, reviewer, and ui-validator agents must follow these rules:

- Organize functionality by business domain.
- Use Next.js file-based routing and nested routes.
- Pages act as smart components by default.
- Presentational components receive data and callbacks through props.
- Introduce independent smart containers only when justified by complexity, independent data fetching, or reusable behavior.
- Centralize domain-specific API calls within `_data-access/api`.
- Use `_data-access/store` for shared domain state when necessary.
- Execute independent API requests in parallel and avoid redundant requests.
- Prefer server-side data fetching where appropriate.
- Keep domain-specific functionality within its domain; place genuinely reusable functionality in `shared/`.
- Create directories and abstractions only when needed.
- No state management library is selected yet. Do not add one.

## Module layers

Each business module has four layers:

| Layer | Owns | Must not |
| --- | --- | --- |
| Presentation | HTTP routes/handlers, request validation, response formatting, DTOs, HTTP status, mapping errors to HTTP | Domain rules, persistence |
| Application | Use cases, orchestration, authorization, transaction boundaries, coordination of domain, repositories, and public contracts | HTTP types, SQLx types, provider SDKs |
| Domain | Entities, value objects, behavior, invariants | HTTP, SQLx, external infrastructure |
| Infrastructure | Repository implementations, persistence, external integrations, broker and object-storage adapters | Domain rules that belong inward |

## Dependencies

- Composition root constructs and wires dependencies at startup.
- Traits at infrastructure boundaries only: repositories, transactions, object storage, message brokers, external integrations.
- Prefer concrete types internally when abstraction has no real benefit.
- Presentation handlers may depend on concrete application services.
- Application services may depend on domain entities and internal utilities.
- No unnecessary interfaces or speculative extensibility.
- Async ports and contracts traits (M2 onward) use the `async-trait` crate: traits stay object-safe and futures are boxed. This is an accepted tradeoff against hand-written `Box::pin` futures.

## Cross-module communication

- Cross-module calls are in-process method calls, **not HTTP**.
- Public contracts live in **separate Cargo workspace crates** (public interfaces, DTOs, public error types).
- Consumers depend on the contracts crate, never the implementing module.
- Inject concrete implementations at the composition root.
- Create contracts crates when a consumer needs them; do not add empty crates up front.
- No circular module dependencies.
- Modules must not touch another module's internal repositories, entities, or infrastructure.

## Database

- One PostgreSQL database initially.
- One schema per business module; that module exclusively owns its tables.
- No direct queries or writes across schemas.
- Cross-module data only through the owning module's public API.
- No database-per-module, read replicas, or sharding without demonstrated need.

## Transactions (Unit of Work)

- Database-independent UoW trait; SQLx transactions stay in infrastructure.
- Transaction boundaries at the application use-case level.
- Module-local transactions by default; shared transactions only when strict atomicity is required, all on the same underlying DB transaction.
- Reuse an existing transaction context if supplied and propagate errors to the owner; otherwise create and manage a new transaction.
- Only the owner commits or rolls back. Encapsulate lifecycle in the UoW; no ownership flags or repeated boilerplate in services.
- Auth0 and object storage cannot join PostgreSQL transactions; choose failure handling per use case at implementation time.
- No distributed transactions or Sagas until required.

## REST API

- Plural resources, lowercase kebab-case paths, JSON bodies, **camelCase** fields, UUID identifiers.
- GET retrieve, POST create, PUT replace, PATCH partial update, DELETE remove.
- API documentation uses OpenAPI with Swagger UI (approved technology; milestone not yet assigned).
- URL versioning from `/api/v1/`. Native Axum routing. New versions only for breaking public contracts; versions may coexist; reuse application and domain logic.
- No extra versioning library without a demonstrated benefit.

## Authentication and authorization

- Auth0 is the identity provider.
- Central JWT validation in Axum middleware: signature, expiration, issuer, audience, required claims.
- Extract the Auth0 subject; resolve it to an internal user UUID via Account Management's public API.
- Pass authenticated user context downstream. Business operations use internal UUIDs, not Auth0 identifiers.
- Authorization is owned by the module that owns the resource.
- Check gym membership, ownership, and permissions before access.
- Cross-module authorization data only through public contracts.
- Authorization may be async and must finish before returning protected resources.

## Errors

RFC 9457 Problem Details (`application/problem+json`) with `type`, `title`, `status`, `detail`, `instance`.

- Typed Rust errors internally.
- HTTP mapping only in presentation.
- Application and domain stay independent of HTTP status codes.
- Do not leak sensitive internals.

## Background work and video

- Message queue for async work. Google Cloud Pub/Sub is used for durable messaging and critical background jobs, including video processing jobs (lands with background processing, see Implementation timing). The in-process Tokio event bus is only for loss-tolerant, non-critical in-process events; critical workflows must not depend on it. FFmpeg workers are independent of the backend and scale on processing demand.
- Do not block HTTP on video processing. Persist job tracking for status.
- Video files in object storage, not PostgreSQL; metadata and ownership in PostgreSQL.
- The CDN is the delivery target; the origin stays private. CDN integration is added later. Until then, R2 presigned URLs are acceptable for protected video. Once the CDN is integrated, use signed URLs or cookies.
- Clients fetch video from delivery infrastructure (CDN, or storage presigned URLs until CDN integration), not through the app backend.
- One CDN initially (Cloudflare CDN, approved), path-based config for class footage vs personal rolls.
- Do not cache unprocessed uploads.

## Environments and configuration

Three environments:

- **dev-local:** frontend, backend, database, message broker, workers, and supporting infrastructure run locally. Use local alternatives or emulators for cloud services where necessary.
- **dev-cloud:** backend and supporting infrastructure in a dedicated cloud development environment. The frontend can run locally against the deployed dev API.
- **production:** frontend, backend, and supporting infrastructure in the cloud.

Rules:

- Environment-specific configuration without duplicating application code.
- The frontend supports all three environment configurations.
- API endpoints and external service connections follow the selected environment.
- Development and production data and resources are isolated.
- Secrets and credentials stay out of source control.
- Cloud application secrets use Google Cloud Secret Manager (approved technology; provisioned when the first cloud environment is set up). Configuration in M1 is plain environment variables with a typed config struct and committed non-secret per-environment files; secrets come from untracked local files or platform environment variables (D3). Do not add a config crate or other config framework.

## Observability

**Stack:** OpenTelemetry plus the Rust tracing ecosystem where appropriate: `tracing`, `tracing-subscriber`, `tower-http`, `opentelemetry`, `tracing-opentelemetry`. An OpenTelemetry Collector receives, processes, batches, and exports telemetry.

**Platform:**

- Cloud (dev-cloud and production): Grafana Cloud, initially the free tier (Loki, Mimir, Tempo, Grafana). Collector exports through Grafana Cloud's OTLP endpoint. Do not deploy or maintain Loki, Mimir, or Tempo ourselves in cloud.
- **dev-local:** optional Docker Compose stack (Collector, Grafana, Loki, Prometheus, Tempo). Must not be required for every dev session. It is an optional Compose profile (`compose/observability.yaml`) alongside the default `db` profile (D4).
- Application instrumentation stays independent of Grafana Cloud so the provider can be replaced without touching business logic.

**Baseline (initial backend scaffolding, via central middleware and reusable code, not per endpoint):**

- Metrics: HTTP request count, latency, error rate; DB pool utilization; DB query duration; transaction failures. Request count, latency, and error rate are always collected, independent of trace sampling.
- CPU and memory come from the cloud provider's infrastructure metrics. Application-level CPU and memory instrumentation is deferred until a specific performance or debugging need arises.
- Traces: HTTP request lifecycle, cross-module API calls, database operations, external service calls, background job execution.
- Logs: startup and shutdown, application errors, authentication failures, authorization denials, unexpected failures.

**Feature observability is part of Definition of Done where applicable.** Planner identifies telemetry from business requirements and failure scenarios. Developer implements it with the feature. Reviewer verifies it is correct, useful, and secure. Define SLIs/SLOs from business requirements; no arbitrary performance targets. Collect actionable telemetry, not everything. Specific SLIs, SLOs, and alert thresholds are **not decided** (defined per feature).

**Infrastructure metrics:** prefer native broker, hosting-platform, and database metrics over hand-maintained application metrics. Queue depth is a gauge from the broker's reported waiting messages; never maintained by application increments and decrements.

**Per environment:** same instrumentation code everywhere; only configuration differs.

| | dev-local | dev-cloud | production |
| --- | --- | --- | --- |
| Log level | DEBUG | DEBUG/INFO | INFO |
| Logs / metrics | Enabled | Enabled | Enabled |
| Traces | Enabled, 100% sampling | Enabled, 100% sampling | Enabled, 20% sampling initially |
| Monitoring | Optional local Grafana stack | Grafana Cloud | Grafana Cloud |
| Alerting | Disabled | Limited | Enabled |

- Dev and production telemetry are isolated (separate tenants, data sources, or Grafana Cloud stacks) and never aggregated.
- Environment-specific telemetry credentials and resource attributes.
- Exporters, sampling, and log levels are configurable per environment. Trace sampling: 100% in dev-local and dev-cloud, initially 20% in production. Collector deployment topology is **not decided**.
- Local development must not export to production by accident.

**Cost:** target the free tier. Monitor ingestion and active series against limits. Use sampling, filtering, and aggregation. Reevaluate when usage nears limits. No paid upgrade without approval.

**Security and reliability:**

- Never log JWTs, passwords, credentials, secrets, or sensitive personal information.
- Propagate trace context across boundaries and async background jobs where appropriate.
- Consistent structured names and attributes.
- No unbounded metric cardinality (no user IDs or job IDs as metric labels).
- Telemetry collection or export failures must not interrupt normal operation.
- Alerts are actionable and tied to meaningful reliability and performance objectives.

## Engineering principles

KISS, YAGNI, DRY, applicable SOLID. Maintainability and simplicity over speculative scale. Explicit module boundaries. Decisions from real requirements and measured bottlenecks.

**Reuse before custom code (mandatory coding rule).** Before implementing custom utility functionality, evaluate whether the standard library, an existing project dependency, or a well-maintained third-party library already solves the problem. Prefer established solutions when they reduce complexity and maintenance overhead. Avoid unnecessary dependencies and reinventing existing functionality. Reviewers must explicitly check for this.

## Still open (not decided)

Do not implement, assume, or invent these. Each is open in `docs/ARCHITECTURE.md` as well, or is a detail-level item inside an approved technology.

- Migration directory layout and execution mechanism (the SQLx Migrate tool is approved). M1 ships no migrations or schemas; the plan for the first milestone that creates a table proposes the layout.
- Test coverage targets and load-testing approach (the M1 test stack is approved).
- Deployment (CD) pipeline configuration, deployment authentication, container registry and image build, artifact management, and rollback (GitHub Actions CI is approved for M1).
- Any configuration crate, secrets-loading tooling, or wiring of the cloud secrets provider beyond M1's plain environment variables.
- Infrastructure as Code tooling.
- Local emulation of managed services (including the broker) and a local authentication solution. M1 provides neither.
- Problem Details type catalog (M1 uses `type: about:blank` until one is decided).
- Detailed authorization (permission models, caching, broker-based authz).
- Application caching and invalidation.
- API pagination conventions.
- API rate-limiting mechanism.
- Database connection pooling configuration.
- Frontend state management library (and any server-state or data-fetching library), design system and UI component library, frontend authentication flow, and detailed API request flow beyond the approved frontend architecture rules.
- Video job lifecycle: message contracts, queue contracts, retries and dead-letter handling, idempotency, completion, concurrency and execution limits, whether workers must move from Cloud Run services (the initial approach, ARCHITECTURE.md section 12) to Cloud Run Jobs, transactional outbox.
- Whether contracts crates may also hold public event definitions. `docs/ARCHITECTURE.md` section 6.1 lists them; this file lists interfaces, DTOs, and public error types. Unanswered question for the user; keep both as written until answered.
- Upload protocols, CDN authorization mechanism, cache keys, invalidation, byte-range and expiration policy.
- Collector deployment topology.
- Specific SLIs, SLOs, and alert thresholds (defined per feature); telemetry retention policies.
- Repository and crate layout beyond M1: contracts crate names, `workers/`, `infrastructure/` (M1 uses `docs/ARCHITECTURE.md` section 18 under `backend/`; create other directories only when needed).

Cloud provider, message broker, secrets provider, OpenAPI/Swagger, migration tool, CI/CD, and the frontend stack are approved technologies (see above); they are no longer open. Observability, environment/config rules, and the three local/cloud environments are decided above.
