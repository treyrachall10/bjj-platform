# BJJ Platform — System Architecture

**Version:** 1.0  
**Status:** Initial architecture baseline  
**Related document:** `docs/PRD.md`

## 1. Architecture Overview

The BJJ Platform is a cloud-hosted web application connecting Brazilian Jiu-Jitsu gyms with athletes through recorded training footage.

The system will use a modular monolith backend with independently deployed video processing workers, relational data storage, object storage, asynchronous messaging, and CDN-based video delivery.

The architecture prioritizes:

- Separation of business responsibilities.
- Maintainability and incremental development.
- Horizontal scalability.
- Independent video processing capacity.
- Cloud portability.
- Security and data isolation.
- Cost-efficient infrastructure.
- Observability and operational reliability.

The initial architecture must avoid premature microservices and unnecessary infrastructure complexity.

## 2. High-Level System Diagram

```mermaid
flowchart TD
    Client[Athletes and Gym Administrators]
    Frontend[Next.js Frontend - Vercel]
    Auth[Auth0]
    Backend[Rust Axum Backend - Cloud Run]
    DB[Supabase PostgreSQL]
    Queue[Google Cloud Pub/Sub]
    Worker[FFmpeg Workers - Cloud Run]
    CDN[Cloudflare CDN]
    Storage[Cloudflare R2]
    Secrets[Google Secret Manager]
    OTel[OpenTelemetry Collector]
    Grafana[Grafana Cloud]

    Client --> Frontend
    Client --> Auth
    Frontend --> Backend
    Backend --> Auth
    Backend --> DB
    Backend --> Queue
    Backend --> Storage
    Queue -->|Authenticated Push| Worker
    Worker --> Storage
    Worker -->|Processing Results| Queue
    Queue -->|Result Events| Backend

    Client -->|Authorized Video Requests| CDN
    CDN -->|Cache Miss| Storage
    Client -->|Authorized Upload| Storage

    Secrets --> Backend
    Secrets --> Worker
    Backend --> OTel
    Worker --> OTel
    OTel --> Grafana
```

This diagram represents the target logical architecture. Initial private video delivery may use R2 presigned URLs directly instead of the CDN path shown; CDN integration is added later (section 11.3). Detailed deployment, video authorization, and processing result mechanisms will be refined during feature implementation.

## 3. Technology Stack

| Category | Technology |
|---|---|
| Frontend framework | Next.js |
| Frontend language | TypeScript |
| Styling | Tailwind CSS |
| Frontend hosting | Vercel |
| Backend language | Rust |
| HTTP framework | Axum |
| Async runtime | Tokio |
| Middleware | Tower and Tower HTTP |
| Serialization | Serde |
| Build and dependency management | Cargo |
| Database | PostgreSQL |
| Database hosting | Supabase |
| Database access | SQLx |
| Database migrations | SQLx Migrate |
| Internal event bus | Tokio messaging primitives |
| Durable messaging | Google Cloud Pub/Sub |
| Video processing | FFmpeg |
| Object storage | Cloudflare R2 |
| Content delivery | Cloudflare CDN |
| Backend hosting | Google Cloud Run |
| Worker hosting | Google Cloud Run |
| Identity provider | Auth0 |
| Secrets management | Google Cloud Secret Manager |
| API documentation | OpenAPI and Swagger UI |
| Observability instrumentation | OpenTelemetry and Rust tracing |
| Monitoring platform | Grafana Cloud |
| Version control | Git and GitHub |
| CI/CD | GitHub Actions |
| Local infrastructure | Docker Compose |

## 4. Backend Architecture

### 4.1 Modular Monolith

The primary backend will be implemented as a modular monolith.

All business modules execute within the same deployed application while maintaining explicit ownership and dependency boundaries.

The backend will be stateless and horizontally scalable. Each replica will execute the same application code and access shared external infrastructure.

A standalone API gateway is not required initially.

Individual business modules may be extracted into microservices in the future when justified by demonstrated requirements involving:

- Independent scaling.
- Resource isolation.
- Deployment independence.
- Operational reliability.
- Team ownership.

### 4.2 Business Modules

#### Account Management

Responsible for:

- Internal user identities.
- Auth0 identity mappings.
- Account information.
- Account lifecycle management.
- Account-related business rules.

#### Gym Management

Responsible for:

- Gym creation and management.
- Gym administrators.
- Memberships.
- Invitations.
- Membership lifecycle.
- Gym-specific permissions.

#### Class Footage Management

Responsible for:

- Original gym training recordings.
- Training session metadata.
- Upload management.
- Footage publication.
- Footage access authorization.
- Original footage retention and deletion.

#### Personal Roll Footage Management

Responsible for:

- Athlete-selected footage.
- Temporal and spatial cropping specifications.
- Video processing requests.
- Processing status.
- Personal video libraries.
- Personal footage ownership and deletion.

## 5. Internal Module Architecture

Each business module follows pragmatic Domain-Driven Design and Clean Architecture principles.

### 5.1 Layered Architecture

```mermaid
flowchart TD
    Presentation[Presentation Layer]
    Application[Application Layer]
    Domain[Domain Layer]
    Contracts[Infrastructure Traits]
    Infrastructure[Infrastructure Implementations]
    External[Database and External Services]

    Presentation --> Application
    Application --> Domain
    Application --> Contracts
    Infrastructure -. Implements .-> Contracts
    Infrastructure --> Domain
    Infrastructure --> External
```

### Presentation Layer

Responsible for:

- HTTP routes and handlers.
- Request validation.
- Request and response DTOs.
- HTTP status codes.
- HTTP error response translation.

Presentation handlers invoke application services rather than accessing repositories directly.

### Application Layer

Responsible for:

- Application use cases.
- Workflow orchestration.
- Authorization enforcement.
- Transaction boundaries.
- Coordination of domain behavior.
- Repository operations.
- Cross-module communication.

### Domain Layer

Responsible for:

- Business entities.
- Value objects.
- Business rules and invariants.
- Domain behavior.

The domain layer must remain independent of HTTP, SQLx, cloud SDKs, and external infrastructure.

### Infrastructure Layer

Responsible for:

- SQLx repository implementations.
- Database queries and persistence.
- Object storage integrations.
- Message broker integrations.
- External service adapters.
- Concrete transaction implementations.

### 5.2 Dependency Injection

Use dependency injection with a composition root that constructs and wires application dependencies at startup.

Use Rust traits at infrastructure boundaries, including:

- Repositories.
- Unit of Work.
- Object storage.
- Message brokers.
- External service integrations.

Prefer concrete types for internal dependencies when abstraction provides no meaningful benefit.

Avoid unnecessary traits, speculative abstractions, and duplicated interfaces.

Async ports and contracts traits (M2 onward) use the `async-trait` crate: traits stay object-safe and futures are boxed. This is an accepted tradeoff against hand-written `Box::pin` futures.

## 6. Cross-Module Communication

### 6.1 Public Module Contracts

Business modules must communicate through explicitly defined public contracts.

Use separate contracts crates within the Cargo workspace.

Contracts crates may contain:

- Public API traits.
- Public request and response DTOs.
- Public event definitions.
- Public error types.

Consuming modules must depend on the contracts crate rather than the implementing business module.

Concrete implementations will be supplied through dependency injection.

Modules must not directly access another module's internal repositories, domain entities, infrastructure implementations, or database schema.

Circular module dependencies must be avoided.

### 6.2 Direct Communication

Operations requiring immediate responses will use in-process public contract method calls.

For example, Class Footage Management may call Gym Management's public API to verify an athlete's membership.

These calls may be asynchronous Rust methods but do not require network communication or a message broker.

### 6.3 In-Process Event Bus

Use an in-process event bus built using Tokio messaging primitives only for loss-tolerant, non-critical in-process events. Durable messaging and critical background jobs use Pub/Sub (section 6.4), never this bus.

```mermaid
flowchart TD
    Publisher[Publishing Business Module]
    Bus[Tokio In-Process Event Bus]
    ConsumerA[Business Module A]
    ConsumerB[Business Module B]

    Publisher --> Bus
    Bus --> ConsumerA
    Bus --> ConsumerB
```

The in-process event bus is restricted to events that can tolerate message loss.

Events are not durable and are not shared across backend replicas.

Critical workflows must not depend on successful delivery of in-memory events.

### 6.4 Durable Messaging

Use Google Cloud Pub/Sub for durable messaging and critical background jobs, including:

- Critical asynchronous operations.
- Durable cross-module events.
- Background job submission.
- Cross-network communication.
- Video processing jobs and results.

Use authenticated push subscriptions when delivering messages to Cloud Run services.

Message handlers must account for duplicate delivery, retries, and processing failures.

Where database changes and event publication must remain consistent, evaluate a transactional outbox or equivalent reliability mechanism.

RabbitMQ and Kafka are not required in the initial architecture.

Detailed message contracts, ordering requirements, retention, retry policies, dead-letter handling, and idempotency mechanisms will be established during feature planning.

## 7. Data Architecture

### 7.1 Database

Use one PostgreSQL database per environment, initially hosted through Supabase in cloud environments.

PostgreSQL stores:

- Account information.
- Gym information.
- Memberships and invitations.
- Training recording metadata.
- Personal footage metadata.
- Processing job information.
- Other relational business data.

Video files must not be stored directly in PostgreSQL.

### 7.2 Schema Ownership

Each business module owns a dedicated PostgreSQL schema.

```text
PostgreSQL
├── account
├── gym
├── class_footage
└── personal_roll
```

Each module exclusively owns its tables and persistence operations.

Direct cross-schema queries and modifications by other business modules are prohibited.

Cross-module data access must occur through public module contracts.

### 7.3 Database Migrations

Use SQLx migrations to manage database structure changes.

- Migrations must be version-controlled.
- Migration ownership must align with business module ownership.
- Migration execution must follow a controlled and deterministic order.
- Database changes must be reproducible across environments.
- Migrations must be validated before production deployment.
- Avoid destructive changes without explicit review.

Project Foundation (M1) creates no migrations and no schemas. The exact migration directory organization and execution mechanism will be proposed by the plan for the first milestone that creates a table (M2) and recorded when approved.

### 7.4 Unit of Work

Use the Unit of Work pattern for transaction management.

Define a database-independent UoW abstraction and provide a concrete SQLx implementation using native PostgreSQL transactions.

Transaction boundaries are determined at the application use-case level.

Use module-local transactions by default.

Support shared transactions across modules when strict atomicity is required.

The Unit of Work must support transaction reuse:

- When an existing transaction context is provided, reuse it.
- When no transaction context is provided, create and manage a new transaction.
- Only the transaction owner may commit or roll back.
- Participating operations must propagate failures to the transaction owner.
- Encapsulate transaction lifecycle management within the abstraction.
- Avoid unnecessary ownership flags and repeated transaction boilerplate.

All operations participating in an atomic transaction must use the same underlying database transaction.

External operations involving Auth0, object storage, or Pub/Sub cannot be rolled back through PostgreSQL transactions. Appropriate failure recovery and consistency mechanisms must be established for those workflows.

## 8. API Architecture

### 8.1 REST Conventions

Use RESTful HTTP APIs with:

- Plural resource names.
- Lowercase, kebab-case URL paths.
- JSON request and response bodies.
- camelCase JSON fields.
- UUID resource identifiers.
- Appropriate HTTP methods and status codes.

| Method | Responsibility |
|---|---|
| GET | Retrieve resources |
| POST | Create resources or initiate operations |
| PUT | Fully replace resources |
| PATCH | Partially update resources |
| DELETE | Remove resources |

### 8.2 Versioning

Use URL-based API versioning beginning with `/api/v1/`.

Use native Axum routing.

Introduce new versions for breaking public API changes.

Reuse application services and domain logic across API versions wherever appropriate.

Pagination conventions will be established when required.

### 8.3 API Documentation

Use OpenAPI and Swagger UI to document:

- Available endpoints.
- Request and response schemas.
- Authentication requirements.
- HTTP status codes.
- Standardized error responses.

Generate documentation from Rust API definitions where practical.

OpenAPI and Swagger UI are not part of Project Foundation (M1). The milestone that implements them is not yet assigned.

API documentation must remain synchronized with implementation.

### 8.4 Error Handling

Follow RFC 9457 — Problem Details for HTTP APIs.

Use `application/problem+json` for standardized HTTP error responses.

Support appropriate RFC 9457 fields:

- `type`
- `title`
- `status`
- `detail`
- `instance`

Use typed Rust errors internally.

Translate domain and application errors into HTTP responses within the presentation layer.

Do not expose sensitive implementation details to clients.

## 9. Authentication and Authorization

### 9.1 Authentication

Use Auth0 as the identity provider.

Authentication middleware must:

1. Receive the JWT access token.
2. Validate its signature, expiration, issuer, audience, and required claims.
3. Extract the Auth0 subject identifier.
4. Resolve the associated internal user UUID through Account Management's public API.
5. Pass authenticated user context to application handlers.

Business operations must use internal user UUIDs rather than external Auth0 identifiers.

### 9.2 Authorization

Authorization is enforced by the business modules responsible for protected resources.

Authorization includes:

- Gym membership verification.
- Gym administrator permissions.
- Resource ownership.
- Original footage access.
- Personal footage access.

Authorization decisions must be resolved before granting access to protected resources.

Detailed permission models and authorization optimization strategies will be established during feature development.

### 9.3 Security Conventions

- Use HTTPS for external communication.
- Configure CORS according to trusted frontend origins.
- Implement API rate limiting.
- Use Google Cloud Secret Manager for cloud application secrets.
- Never commit secrets or credentials to source control.
- Validate uploaded files and applicable file size restrictions.
- Keep object storage private.
- Use authenticated Pub/Sub push subscriptions.
- Apply dependency vulnerability scanning.
- Enforce least-privilege infrastructure permissions.

The specific rate-limiting mechanism remains deferred. Use managed Google Cloud capabilities where appropriate and cost-effective, otherwise implement application middleware.

## 10. Frontend Architecture

Use Next.js with TypeScript and Tailwind CSS.

Use server-side rendering where appropriate.

Use client-side components for interactive capabilities, including:

- Video playback.
- Timeline navigation.
- Temporal selection.
- Spatial cropping.
- Processing status updates.

The frontend must consume the Rust backend through its public REST API.

Business rules and authoritative authorization decisions must remain within the backend.

The frontend must support desktop and mobile browsers.

Initially host the frontend through Vercel.

Project Foundation (M1) scaffolds the frontend with TypeScript, the Next.js App Router, Tailwind CSS, and npm (Node LTS pinned), with a minimal page and no UI or state libraries.

### 10.1 Frontend Code Architecture

Approved decision: the frontend uses a feature-based architecture with the Next.js App Router and the smart/presentational component pattern. Code is organized by business domain, and each domain lives under its route segment in `app/`. The following structure illustrates the pattern. It lives under `frontend/`, and directories are created only when needed, so nothing here requires creating every directory up front.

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

Folders prefixed with an underscore (`_components`, `_containers`, `_data-access`) are private folders: Next.js does not treat them as routes.

Rules:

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

Project Foundation (M1) does not create these directories or any business functionality. They appear as each domain is implemented.

Still deferred: the state management library (if any), the design system and UI component library, the frontend authentication flow, and detailed API request flow beyond the rules above.

Server-state and client-state management libraries and the design system remain deferred; the M1 scaffold does not decide them.

## 11. Video Storage and Delivery

### 11.1 Object Storage

Use Cloudflare R2 for video object storage.

Store original training recordings and processed personal footage in separate logical storage namespaces.

The storage infrastructure must remain private.

Use an object storage abstraction to avoid coupling business logic to Cloudflare-specific implementations.

### 11.2 Uploading

Support direct, authorized uploads to object storage where appropriate.

The backend is responsible for:

- Authorizing uploads.
- Establishing recording metadata.
- Issuing temporary upload permissions.
- Tracking upload completion.
- Validating successful uploads.

Avoid routing large video files through the application backend unnecessarily.

Detailed upload protocols, multipart uploads, validation, and failure recovery will be established during implementation.

### 11.3 Content Delivery Network

Cloudflare CDN is the target mechanism for video delivery. CDN integration is added later. Until then, R2 presigned URLs are acceptable for initial private delivery (approved).

Once integrated, the CDN will handle geographic request routing and eligible edge caching.

Clients request video content through a consistent delivery endpoint rather than selecting cache locations themselves.

The backend must verify resource permissions before issuing temporary playback authorization.

Private video content must not become publicly accessible through CDN configuration.

Evaluate edge authorization using Cloudflare Workers or an equivalent mechanism that validates authorization before serving cached content.

Native R2 presigned URLs are the accepted initial delivery mechanism, before CDN integration. Objects stay private either way. Clients still fetch video from delivery infrastructure (storage presigned URLs now, the CDN later), not through the application backend.

The exact CDN authorization mechanism, cache keys, byte-range behavior, expiration policies, and cache invalidation strategy will be finalized during video delivery implementation.

### 11.4 Data Retention

Original gym recordings must expire after 14 days in accordance with the PRD.

Gym administrators may remove footage before expiration.

Personal footage remains independent of original recording retention and gym membership, subject to storage limits and applicable removal policies.

Storage lifecycle policies and application metadata cleanup must remain coordinated.

## 12. Video Processing Architecture

Use independently deployed FFmpeg worker containers hosted through Google Cloud Run.

```mermaid
sequenceDiagram
    participant User
    participant Backend
    participant PubSub
    participant Worker
    participant Storage

    User->>Backend: Submit video extraction request
    Backend->>Backend: Authorize and record processing job
    Backend->>PubSub: Publish processing request
    Backend-->>User: Return accepted response
    PubSub->>Worker: Authenticated push delivery
    Worker->>Storage: Retrieve source recording
    Worker->>Worker: Execute FFmpeg processing
    Worker->>Storage: Store processed video
    Worker->>PubSub: Publish processing result
    PubSub->>Backend: Deliver result event
    Backend->>Backend: Update processing status
    User->>Backend: Retrieve processing status
```

Video processing must not block normal HTTP request execution.

Workers must scale independently from the primary backend.

Persistent job tracking must support processing status and appropriate failure recovery.

Cloud Run services will be the initial worker hosting approach. Processing workloads must respect Pub/Sub acknowledgement deadlines and Cloud Run execution limits.

If video processing exceeds practical push-request execution limits, use Cloud Run Jobs or another durable job execution mechanism.

Detailed job lifecycle, resource allocation, retry policies, concurrency, and processing limits will be established during implementation.

## 13. Cloud Infrastructure

### 13.1 Initial Deployment

| Component | Hosting |
|---|---|
| Frontend | Vercel |
| Backend | Google Cloud Run |
| FFmpeg workers | Google Cloud Run |
| PostgreSQL | Supabase |
| Object storage | Cloudflare R2 |
| CDN | Cloudflare |
| Durable messaging | Google Cloud Pub/Sub |
| Secrets | Google Cloud Secret Manager |
| Authentication | Auth0 |
| Observability | Grafana Cloud |

### 13.2 Cloud Portability

The application must remain portable between cloud providers where practical.

- Package backend and worker applications as standard Docker containers. The backend Dockerfile is not part of M1; it lands in the first deployment-related milestone (not yet assigned).
- Avoid provider-specific application runtimes.
- Use PostgreSQL and standard database tooling.
- Isolate cloud integrations behind infrastructure traits.
- Use OpenTelemetry for provider-independent instrumentation.
- Externalize environment configuration.
- Avoid embedding cloud-specific behavior into business logic.

Supporting multiple cloud providers simultaneously is not required.

Infrastructure migration may require replacing adapters, updating deployment configuration, and migrating persistent data.

Kubernetes may be introduced in the future when justified by infrastructure requirements and available budget.

### 13.3 Cost Management

Initially prioritize free-tier infrastructure.

Monitor:

- Container execution and resource consumption.
- Object storage usage.
- Network transfer.
- Message broker usage.
- Database storage and utilization.
- Telemetry ingestion.
- Frontend hosting usage.

Configure budgets and billing alerts where supported.

Review provider quotas and plan eligibility before deployment.

Free-tier allowances are not guaranteed spending limits.

Paid infrastructure upgrades require approval.

Infrastructure as Code tooling and detailed provisioning workflows remain deferred until cloud environment setup.

## 14. Environment Configuration

Maintain three environments.

| Environment | Frontend | Backend | Infrastructure |
|---|---|---|---|
| dev-local | Local | Local | Local |
| dev-cloud | Local or deployed | Development cloud | Development cloud |
| production | Production deployment | Production cloud | Production cloud |

### dev-local

Run application components locally using Docker Compose and local development tooling.

Use local alternatives or emulators for managed cloud infrastructure where necessary. Project Foundation (M1) provides a root `compose.yaml` that includes `compose/db.yaml` (PostgreSQL, default profile); the backend and frontend run on the host. M1 includes no message broker emulator and no Auth0 emulator.

Support an appropriate local authentication solution compatible with the application's authentication boundary.

### dev-cloud

Deploy the backend and supporting infrastructure into an isolated cloud development environment.

Allow the frontend to run locally against the deployed development API.

### production

Deploy production application components and infrastructure using isolated configuration, data, credentials, and access policies.

Use the same application code across all environments.

Environment-specific behavior must be controlled through configuration rather than duplicated application implementations.

## 15. Observability

### 15.1 Technology

Use:

- Rust `tracing`.
- `tracing-subscriber`.
- Tower HTTP instrumentation.
- OpenTelemetry.
- `tracing-opentelemetry`.
- OpenTelemetry Collector.
- Grafana Cloud.

```mermaid
flowchart TD
    Backend[Backend Instrumentation]
    Worker[Worker Instrumentation]
    Infra[Infrastructure Metrics]
    Collector[OpenTelemetry Collector]
    Loki[Loki - Logs]
    Mimir[Mimir - Metrics]
    Tempo[Tempo - Traces]
    Grafana[Grafana Dashboards]

    Backend --> Collector
    Worker --> Collector
    Infra --> Collector
    Collector --> Loki
    Collector --> Mimir
    Collector --> Tempo
    Grafana --> Loki
    Grafana --> Mimir
    Grafana --> Tempo
```

Grafana Cloud will manage cloud telemetry storage, visualization, querying, correlation, and alerting.

Initially target Grafana Cloud's free tier.

### 15.2 Baseline Instrumentation

Metrics:

- HTTP request count.
- HTTP request latency.
- HTTP error rates.
- Database query duration.
- Database connection pool utilization.
- Transaction failures.

HTTP request count, latency, and error rate are always collected, independent of trace sampling. CPU and memory utilization come from the cloud provider's infrastructure-level metrics. Application-level CPU and memory instrumentation is deferred until a specific performance or debugging need arises.

Traces:

- HTTP request lifecycle.
- Cross-module operations.
- Database operations.
- External service calls.
- Background job execution.

Logs:

- Application startup and shutdown.
- Application errors.
- Authentication failures.
- Authorization denials.
- Unexpected failures.

### 15.3 Feature-Specific Observability

Observability must be incorporated during feature development.

The planner identifies meaningful telemetry requirements.

The developer implements instrumentation.

The reviewer verifies its correctness, usefulness, and security.

Define meaningful SLIs and SLOs based on business requirements.

Do not collect unnecessary telemetry or introduce arbitrary performance targets.

### 15.4 Infrastructure Metrics

Prefer infrastructure-provided metrics over manually maintained application metrics.

For example, obtain queue backlog measurements directly from Pub/Sub rather than maintaining distributed application counters.

### 15.5 Environment Isolation

| Configuration | dev-local | dev-cloud | production |
|---|---|---|---|
| Log level | DEBUG | DEBUG/INFO | INFO |
| Logs | Enabled | Enabled | Enabled |
| Metrics | Enabled | Enabled | Enabled |
| Traces | Enabled, 100% sampling | Enabled, 100% sampling | Enabled, 20% sampling initially |
| Monitoring | Optional local stack | Grafana Cloud | Grafana Cloud |
| Alerting | Disabled | Limited | Enabled |

Maintain logical isolation between development and production telemetry.

Provide an optional local Grafana, Loki, Prometheus, Tempo, and OpenTelemetry Collector stack through Docker Compose, as an optional observability profile (`compose/observability.yaml`) delivered in M1.

Never log credentials, JWTs, secrets, or sensitive personal information.

Avoid unbounded metric cardinality.

Propagate trace context across asynchronous operations where appropriate.

Telemetry collection failures must not unnecessarily interrupt application functionality.

## 16. Testing Strategy

Support the following testing categories:

| Test category | Responsibility |
|---|---|
| Unit tests | Validate individual business rules and isolated logic |
| Integration tests | Validate repositories, application services, and infrastructure integrations |
| API tests | Validate HTTP behavior, authentication, authorization, and error contracts |
| Architecture tests | Validate architectural constraints and module boundaries |
| End-to-end tests | Validate complete user workflows |
| Load tests | Measure system performance and scalability |

Test coverage must prioritize critical business workflows, security boundaries, transaction behavior, and failure recovery.

Feature development must include appropriate automated tests.

`docs/TESTING.md` documents the approved Project Foundation (M1) testing foundation:

- Backend: `cargo test` with `#[tokio::test]`; API tests using `tower::ServiceExt::oneshot`; real PostgreSQL (Compose locally, service container in CI) for database tests; hand-written fakes for infrastructure ports; architecture tests using `cargo_metadata`.
- Frontend: Vitest with Testing Library; Playwright for browser automation and smoke end-to-end tests.
- No coverage thresholds yet.

Coverage targets and the load-testing approach remain open.

## 17. CI/CD and Engineering Workflow

Use GitHub Actions for automated integration and deployment workflows. Project Foundation (M1) delivers continuous integration only; deployment (CD) pipelines, container registry, and cloud authentication are not part of M1 and their milestone is not yet assigned.

```mermaid
flowchart TD
    Development[Developer or Development Agent]
    PR[Pull Request]
    CI[Automated Validation]
    Review[Independent Review]
    Merge[Merge to Main]
    Build[Build Container Images]
    Dev[Deploy to dev-cloud]
    Approval[Production Approval]
    Prod[Deploy to Production]

    Development --> PR
    PR --> CI
    CI --> Review
    Review --> Merge
    Merge --> Build
    Build --> Dev
    Dev --> Approval
    Approval --> Prod
```

Continuous integration must include appropriate:

- Formatting checks.
- Linting.
- Compilation and type checking.
- Automated tests.
- Architecture validation.
- Dependency security checks.

Protect the main branch through GitHub rulesets and required validation checks.

Use the established agent orchestration workflow for feature planning, development, independent review, UI validation, and correction cycles.

Production deployment requires approval.

Detailed pipeline configuration, deployment authentication, artifact management, and rollback procedures will be established during implementation.

## 18. Repository Structure

```text
bjj-platform/
├── AGENTS.md
├── README.md
├── docs/
│   ├── PRD.md
│   ├── ARCHITECTURE.md
│   ├── TESTING.md
│   └── adr/
├── backend/
│   ├── Cargo.toml
│   ├── app/
│   ├── modules/
│   │   ├── account/
│   │   ├── account_contracts/
│   │   ├── gym/
│   │   ├── gym_contracts/
│   │   ├── class_footage/
│   │   ├── class_footage_contracts/
│   │   ├── personal_roll/
│   │   └── personal_roll_contracts/
│   └── shared/
├── frontend/
├── workers/
├── infrastructure/
├── .agents/
│   └── skills/
├── .github/
│   └── workflows/
└── compose.yaml
```

This structure represents the intended organization rather than a requirement to create every directory immediately. Project Foundation (M1) adopts it under `backend/` and creates the four business module crates as minimal crates; no contracts crates are created yet. `workers/`, `infrastructure/`, and other directories are created when needed.

Create contracts crates, shared components, and infrastructure directories when they become necessary.

## 19. Engineering Principles

- Follow KISS, YAGNI, DRY, and applicable SOLID principles.
- Preserve explicit business module boundaries.
- Prefer straightforward implementations over speculative abstractions.
- Maintain separation between business logic and infrastructure.
- Design transaction boundaries explicitly.
- Treat security, testing, and observability as development responsibilities.
- Introduce infrastructure complexity only when justified.
- Use measured performance and operational requirements to guide scaling decisions.
- Avoid premature microservices, CQRS, event sourcing, and distributed transaction frameworks.
- Reuse before custom code: Before implementing custom utility functionality, evaluate whether the standard library, an existing project dependency, or a well-maintained third-party library already solves the problem. Prefer established solutions when they reduce complexity and maintenance overhead. Avoid unnecessary dependencies and reinventing existing functionality. Reviewers must explicitly check for this.

## 20. Deferred Architectural Decisions

The following decisions will be resolved during scaffolding or relevant feature development:

- Frontend state management library selection (component organization and routing conventions are approved; see section 10.1), design system, and UI component library.
- Detailed frontend authentication and API request flows.
- Local authentication and managed-service emulation.
- Infrastructure as Code tooling.
- Database migration directory organization (proposed by the first milestone that creates a table; M1 has no migrations).
- Test coverage targets and the load-testing approach (the M1 test stack is approved; see section 16).
- Exact API rate-limiting mechanism.
- Database connection pooling configuration.
- Pagination conventions.
- Problem Details type catalog (M1 uses `type: about:blank` until one is decided).
- Any configuration crate, secrets-loading tooling, or wiring of the cloud secrets provider beyond M1's plain environment variables, committed non-secret per-environment files, and untracked local or platform-provided secrets.
- Application caching and invalidation.
- Detailed permission models.
- Message contracts and transactional outbox implementation.
- Pub/Sub retry and dead-letter policies.
- Background job concurrency and execution limits.
- Exact video upload protocols.
- CDN authorization, caching, and invalidation.
- Personal storage quotas.
- Video format and quality requirements.
- Specific SLO thresholds.
- Telemetry retention policies.
- Detailed CD deployment configuration, container registry, and the backend Dockerfile milestone (CI scope is approved for M1; see section 17).

Deferred decisions must not block development of unrelated capabilities.

## 21. Architecture Governance

This document records architecture decisions. `AGENTS.md` carries agent instructions and mandatory coding rules. The two must stay consistent. A discrepancy between them is a defect to fix in the same change that finds it; it is not resolved by precedence.

- `docs/PRD.md` defines product requirements and MVP scope.
- `docs/ARCHITECTURE.md` defines the technical system design and architecture decisions.
- `AGENTS.md` defines agent instructions and mandatory coding rules.
- `docs/TESTING.md` defines testing standards.
- `docs/adr/` records significant architecture decisions and their rationale.

Planning, development, and review agents must consult relevant documentation before implementing features.

Significant deviations from approved architecture require review and approval.

Update this document as the architecture evolves.