---
name: rust-architecture
description: Use when organizing Rust and Axum backend modules, designing layered architecture, defining infrastructure ports, or applying pragmatic DDD in a modular monolith.
---

# Rust Architecture Standards

Adapted from [longzhi/rust-coding-standards — rust-architecture](https://github.com/longzhi/rust-coding-standards/blob/main/skills/rust-architecture/SKILL.md) for a domain-first modular monolith with selective dependency inversion.

## Code Organization

Organize by business capability first and technical layer second. A module owns its business rules, application operations, persistence and public contract. Use files or directories for each layer according to its size; do not create empty layers or one-file directories merely for symmetry.

```text
src/
├── main.rs                  # Entry point / composition root
├── lib.rs                   # Library module declarations, if useful
├── modules/
│   ├── gym/
│   │   ├── mod.rs           # Explicit module public API
│   │   ├── presentation/    # Axum handlers, routes, HTTP DTOs
│   │   ├── application/     # Concrete use cases/services, infrastructure ports
│   │   ├── domain/          # Entities, value objects, invariants, domain ports when appropriate
│   │   └── infrastructure/  # SQLx repository and external adapters
│   └── ...
├── shared/                  # Small, genuinely shared primitives and technical facilities
└── server/                  # Router, application state and startup wiring, as needed
```

For small modules, equivalent files such as `handler.rs`, `service.rs`, `domain.rs`, and `repo.rs` are acceptable if consistent with repository conventions. A concrete repository belongs to infrastructure regardless of its filename.

| Layer | Responsibility |
| --- | --- |
| Presentation | Parse and validate transport input, extract identity, call application operations, map results to HTTP responses. |
| Application | Coordinate use cases, authorization, transactions and infrastructure calls; invoke domain logic. |
| Domain | Represent business concepts and enforce invariants independently of HTTP, SQL and provider SDKs. |
| Infrastructure | Implement persistence and external I/O contracts, translate infrastructure errors and external data. |

Keep HTTP DTOs in presentation; use plain application input/output types where separation is helpful. Do not expose SQLx row types or HTTP request types to the domain. Shared code should not become a dumping ground for domain-specific logic.

## Architecture Patterns

### Pragmatic DDD

- Model business concepts and boundaries before selecting code structure.
- Use bounded contexts as modules, not necessarily independently deployed services.
- Introduce aggregates and value objects when they express actual invariants or consistency boundaries.
- Keep domain rules separate from application orchestration.
- Use synchronous internal calls by default; add events or asynchronous messaging only for a demonstrated requirement.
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
| Application service -> another module's public API | Concrete public API unless a specific abstraction is justified |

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

- Construct pools, configuration, adapters and application services at startup in the composition root; inject dependencies rather than construct them inside use cases.
- Use Axum `State` and focused substates where useful. Keep state explicit; do not expose raw pools to handlers just to bypass application services.
- Handlers call concrete application services, not repositories directly.
- Modules communicate through explicit public interfaces; do not reach into another module's private repositories or tables.
- Avoid circular module dependencies. Keep shared infrastructure and shared types minimal.
- Establish transaction boundaries in application operations without leaking SQLx transaction types into domain logic. Use a focused persistence operation or an inward-owned transaction abstraction if required.
- Enforce resource authorization in the appropriate business use case, not solely in HTTP middleware.

### Configuration

Read environment variables at startup through typed configuration. Validate required settings before serving traffic. Do not scatter environment reads across business code. Never commit secrets or log credentials.

## Performance and Persistence Guidelines

- Use explicit SQL in infrastructure; avoid N+1 queries and unbounded list results.
- Paginate potentially large collections. Index based on actual query patterns and inspect execution plans where needed.
- Use database constraints and transactions to preserve consistency and handle concurrent writes.
- Prefer a single database with explicit module ownership until independent storage is justified.
- Introduce caching only when justified by workload or measured need. If cache-aside is used, define invalidation, TTL and consistency behavior; do not add Redis by default.

## Validation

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
- Is every introduced abstraction needed now?
