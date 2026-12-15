# Agent constraints

Mandatory. Do not invent architecture. Do not treat deferred items as decided.

Full record: [`/cursor/stores/self/docs/architecture.md`](/cursor/stores/self/docs/architecture.md)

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

- Message queue for async work. FFmpeg workers are independent of the backend and scale on processing demand.
- Do not block HTTP on video processing. Persist job tracking for status.
- Video files in object storage, not PostgreSQL; metadata and ownership in PostgreSQL.
- CDN for delivery; private origin. Signed URLs or cookies for protected video.
- Clients fetch video from delivery infrastructure, not through the app backend.
- One CDN initially, path-based config for class footage vs personal rolls.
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
- Configuration tooling and secrets-management provider are **not decided**. Do not invent a config framework.

## Observability

**Stack:** OpenTelemetry plus the Rust tracing ecosystem where appropriate: `tracing`, `tracing-subscriber`, `tower-http`, `opentelemetry`, `tracing-opentelemetry`. An OpenTelemetry Collector receives, processes, batches, and exports telemetry.

**Platform:**

- Cloud (dev-cloud and production): Grafana Cloud, initially the free tier (Loki, Mimir, Tempo, Grafana). Collector exports through Grafana Cloud's OTLP endpoint. Do not deploy or maintain Loki, Mimir, or Tempo ourselves in cloud.
- **dev-local:** optional Docker Compose stack (Collector, Grafana, Loki, Prometheus, Tempo). Must not be required for every dev session. Exact Compose layout is **not decided**.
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

## Deferred — not decided

Do not implement, assume, or invent:

- Migration layout
- OpenAPI/Swagger
- Testing strategy
- Detailed authorization (permission models, caching, broker-based authz)
- API pagination conventions
- Frontend architecture and state
- Cloud provider
- Message broker selection
- Video job lifecycle (queue contracts, retries, idempotency, completion)
- CI/CD
- Configuration tooling and secrets-management provider
- Collector deployment topology
- Specific SLIs, SLOs, and alert thresholds (defined per feature)
- Exact local Docker Compose layout

Observability, environment/config rules, and the three local/cloud environments are decided above. What remains open is listed here.

React and TypeScript are proposed for the frontend and are **not finalized**.
