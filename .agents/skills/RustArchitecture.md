---
name: rust-architecture
description: Use when organizing Rust and Axum backend modules, designing layered architecture, defining infrastructure ports, or applying pragmatic DDD in a modular monolith.
---

# Rust Architecture Standards

Adapted from [longzhi/rust-coding-standards — rust-architecture](https://github.com/longzhi/rust-coding-standards/blob/main/skills/rust-architecture/SKILL.md) for a domain-first modular monolith with selective dependency inversion.

Project constraints in `AGENTS.md` (full record: `/cursor/stores/self/docs/architecture.md`) take precedence over this skill.

## Code Organization

Organize by business capability first and technical layer second. Use a Cargo workspace. A module owns its business rules, application operations, and persistence. When another module must call it, put the public contract (interfaces, DTOs, public errors) in a **separate workspace crate**; consumers depend on that crate, not the implementing module. Create contracts crates only when a consumer needs them.

Exact crate and directory names are not decided beyond that; `docs/ARCHITECTURE.md` section 18 is the intended organization, not a requirement to create every directory. Do not invent a layout that contradicts `AGENTS.md`.

Inside an implementing crate, use files or directories for each layer according to its size; do not create empty layers or one-file directories merely for symmetry.

```text
# Layers inside an implementing crate (illustrative; not a decided tree)
presentation/     # Axum handlers, routes, HTTP DTOs
application/      # Concrete use cases/services, infrastructure ports
domain/           # Entities, value objects, invariants, domain ports when appropriate
infrastructure/   # SQLx repository and external adapters
```

A composition root (binary crate) wires dependencies at startup. Keep shared code to genuinely shared primitives and technical facilities; it must not become a dumping ground for domain-specific logic.

For small modules, equivalent files such as `handler.rs`, `service.rs`, `domain.rs`, and `repo.rs` are acceptable if consistent with repository conventions. A concrete repository belongs to infrastructure regardless of its filename.

| Layer | Responsibility |
| --- | --- |
| Presentation | Parse and validate transport input, extract identity, call application operations, map results to HTTP responses. |
| Application | Coordinate use cases, authorization, transactions and infrastructure calls; invoke domain logic. |
| Domain | Represent business concepts and enforce invariants independently of HTTP, SQL and provider SDKs. |
| Infrastructure | Implement persistence and external I/O contracts, translate infrastructure errors and external data. |

Keep HTTP DTOs in presentation; use plain application input/output types where separation is helpful. Do not expose SQLx row types or HTTP request types to the domain.

## Architecture Patterns

### Pragmatic DDD

- Model business concepts and boundaries before selecting code structure.
- Use bounded contexts as modules, not necessarily independently deployed services.
- Introduce aggregates and value objects when they express actual invariants or consistency boundaries.
- Keep domain rules separate from application orchestration.
- Use synchronous in-process calls by default; never HTTP between modules. Add events or asynchronous messaging only for a demonstrated requirement.
- Simple CRUD can remain simple; do not manufacture entities, layers of pass-through wrappers or speculative extensibility.
- Do not introduce CQRS, event sourcing or microservices solely to follow an architectural pattern.

### Dependency Injection and Selective Dependency Inversion

Dependency injection supplies dependencies from outside a component. Dependency inversion makes high-level business code depend on an inward-owned contract rather than a concrete external adapter. They are distinct.

**Required project convention:** use traits at infrastructure boundaries; use concrete types for ordinary internal collaborators.

| Dependency | Default |
| --- | --- |
| Application service -> database repository | Consumer-owned repository trait |
| Application service -> object storage | Consumer-owned storage trait |
| Application service -> message queue | Consumer-owned publisher/queue trait |
| Application service -> external identity provider | Consumer-owned identity trait |
| Axum handler -> application service | Concrete service |
| Application service -> domain entity or internal utility | Concrete type/function |
| Application service -> another module's public API | Contracts crate (concrete unless a specific abstraction is justified) |

Define a repository contract in the domain if it expresses domain aggregate semantics, or in application if it serves a use case. Define other external I/O ports in the consuming application layer. Implement the contracts in infrastructure. Application and domain must not import concrete SQLx repositories, cloud SDK adapters or provider-specific authentication clients. Pass domain/application types across the port, not SQLx rows, pools or provider DTOs.

A single production implementation is **not** a reason to skip an infrastructure port: isolation and testing are sufficient reasons. Do not create a trait for every internal service, handler, entity, utility or DTO. Add additional abstractions only when there is a concrete benefit.

Use generic trait bounds or an object-safe trait with shared ownership as appropriate. Neither dynamic dispatch nor an extra DI framework is mandatory.

```rust
// Illustrative wiring; not a complete implementation.
// application: GymRepository is an inward-owned port.
struct GymService<R: GymRepository> {
    repo: R,
}

impl<R: GymRepository> GymService<R> {
    fn new(repo: R) -> Self {
        Self { repo }
    }
}

// Composition root constructs and injects the infrastructure adapter.
let repository = PostgresGymRepository::new(pool);
let gym_service = GymService::new(repository);
// Axum state receives the concrete GymService<PostgresGymRepository>.
```

A service generic over a repository depends on the trait contract, even if the composition root chooses a concrete implementation at startup. Keep async trait object-safety and Send/Sync requirements in mind when selecting the injection approach.

### State and Module Boundaries

- Construct pools, adapters and application services at startup in the composition root; inject dependencies rather than construct them inside use cases.
- Use Axum `State` and focused substates where useful. Keep state explicit; do not expose raw pools to handlers just to bypass application services.
- Handlers call concrete application services, not repositories directly.
- Modules communicate through contracts crates; do not reach into another module's private repositories, entities, or tables.
- Avoid circular module dependencies. Keep shared infrastructure and shared types minimal.
- Establish transaction boundaries at the application use-case level. Use a database-independent Unit of Work trait; keep SQLx transactions in infrastructure. Module-local transactions by default; share one underlying DB transaction only when strict atomicity is required. Reuse a supplied transaction context; only the owner commits or rolls back.
- Enforce resource authorization in the appropriate business use case, not solely in HTTP middleware.

### Configuration

Three environments: **dev-local**, **dev-cloud**, **production**. Environment-specific configuration without duplicating application code. API endpoints and external connections follow the selected environment. Development and production data and resources are isolated. Secrets stay out of source control.

Cloud application secrets use Google Cloud Secret Manager (approved in `AGENTS.md`; provisioned when the first cloud environment is set up, not before). Configuration in M1 is plain environment variables with a typed config struct and committed non-secret per-environment files; secrets come from untracked local files or platform environment variables. Do not add a config crate or other config framework. Do not scatter ad-hoc environment reads through business code.

## Performance and Persistence Guidelines

- Use explicit SQL in infrastructure; avoid N+1 queries and unbounded list results.
- API pagination conventions are **not decided**. Do not invent a pagination protocol.
- One PostgreSQL database; one schema per business module; that module exclusively owns its tables. No cross-schema queries or writes.
- Index based on actual query patterns. Use database constraints and transactions to preserve consistency.
- No database-per-module, read replicas, or sharding without demonstrated need.
- Caching is **not decided**. Do not add Redis or cache-aside by default.

## Validation

Test categories are approved (unit, integration, API, architecture, end-to-end, load; `docs/ARCHITECTURE.md` section 16). The approved M1 test stack is `cargo test` with `#[tokio::test]`, `tower::ServiceExt::oneshot` for API tests, real PostgreSQL for database tests, hand-written fakes for ports (no mock framework), and `cargo_metadata` architecture tests. Coverage targets and the load-testing approach are **not decided**. Keep domain tests independent of HTTP and databases; do not treat the following as a full test plan.

- Test domain invariants without infrastructure.
- Test application workflows using focused fake implementations of infrastructure ports where useful.
- Test real SQLx repositories against PostgreSQL for queries, constraints and transaction behavior.
- Test Axum endpoints for transport, authentication, authorization and error mapping.
- Run repository-configured formatting, linting, compilation and tests.

## Review Checklist

- Are business capabilities the primary module boundaries?
- Are domain rules independent of HTTP and infrastructure?
- Do application services use inward-owned traits for external I/O?
- Are handlers, internal services and domain types concrete unless abstraction is justified?
- Is dependency construction centralized?
- Are module ownership and authorization enforced?
- Do consumers depend on contracts crates rather than implementing modules?
- Is every introduced abstraction needed now?
