---
name: domain-driven-design
description: Model business capabilities using bounded contexts, ubiquitous language, entities, value objects, aggregates and pragmatic repository boundaries. Use for domain modeling, module boundaries, business rules and context mapping.
license: MIT
metadata:
  author: wondelai
  adaptation: pragmatic modular monolith with selective dependency inversion
---

# Domain-Driven Design Framework

Adapted from [wondelai/skills — domain-driven-design](https://github.com/wondelai/skills/tree/main/domain-driven-design) (upstream version 1.4.0, MIT), based on Eric Evans's Domain-Driven Design. This adaptation is standalone and aligns with the companion `rust-architecture` and `clean-architecture` skills.

Project constraints in `AGENTS.md` (full record: `/cursor/stores/self/docs/architecture.md`) take precedence over this skill.

## Core Principle

Model software around the business rather than the database, transport or framework. Use shared domain language in requirements, code and tests. Architecture is a tool to preserve important business behavior, not a goal in itself.

## 1. Ubiquitous Language

- Use names that domain experts understand. Prefer business operations such as `invite_member` to vague names such as `process`.
- Clarify ambiguous terminology with the user before implementing significant rules.
- Allow different bounded contexts to use distinct models for the same real-world concept when their responsibilities differ.
- Maintain consistency between requirements, implementation and tests.

## 2. Bounded Contexts and Context Mapping

A bounded context is a boundary within which a domain model has a consistent meaning. It is not automatically a microservice.

- Organize the modular monolith by business capability first and layer second.
- Define module responsibilities, ownership and public interfaces explicitly.
- Each module owns its persistence operations and business invariants. Other modules must not access its private repositories or mutate its tables directly.
- Keep shared kernels small; avoid sharing internal domain models indiscriminately.
- Translate external models at integration boundaries when needed to avoid leaking provider schemas into business logic. A simple mapping function is often sufficient; do not manufacture a separate anti-corruption layer for every integration.
- Use straightforward synchronous in-process calls between module public APIs (contracts crates) when suitable. Not HTTP. Avoid circular dependencies. Consumers must not depend on the implementing module.

## 3. Entities, Value Objects and Aggregates

| Concept | Purpose | Example |
| --- | --- | --- |
| Entity | Identity persists across state changes | Gym or Membership |
| Value object | Meaning is determined by its values; enforces relevant constraints | Validated EmailAddress |
| Aggregate | Consistency boundary for a cluster of related domain state | An invitation with its permitted state transitions |

- Give domain entities behavior that protects actual business invariants.
- Use value objects when validation, identity semantics or reuse justify them; plain values are sufficient otherwise.
- Keep aggregates small and choose their boundaries based on real consistency requirements.
- Reference other aggregates or contexts by identifiers and public contracts rather than importing private internals.
- Use transactions and database constraints as appropriate for consistency; eventual consistency is a choice, not a blanket requirement.
- Simple CRUD need not be converted into artificial aggregate hierarchies.

## 4. Domain Events

Domain events describe meaningful facts that have occurred, such as `InvitationAccepted`. They can decouple reactions from the operation that produced the fact.

- Use past-tense domain terminology.
- Distinguish internal domain events from integration events crossing module or system boundaries.
- Use events when asynchronous processing, independent consumers or decoupling is required.
- Do not mandate events for ordinary cross-module interactions or every state mutation.
- When durable messages are required, account for consistency, idempotency and delivery failures.
- Do not adopt event sourcing or CQRS merely because domain events are present.

## 5. Repositories, Factories and Dependency Inversion

Repositories encapsulate persistence behind domain-appropriate operations. Factories or constructors create valid objects.

**Required convention:** application services depend on traits for persistence and external I/O. Internal business collaborators are concrete by default.

- Define aggregate repository traits in the domain when they express domain concepts; define use-case-oriented repository traits and other external I/O contracts in application.
- Implement those traits in infrastructure, including PostgreSQL/SQLx, object storage, message queues and external identity providers.
- Define only the operations the consumer actually needs. Return domain/application types rather than database rows or provider DTOs.
- Inject concrete implementations at the composition root.
- Infrastructure traits are justified by isolation and testability even with one production adapter.
- Use concrete handlers, application services, domain entities, value objects and internal utilities. Do not create interfaces for them just to mirror the implementation or make everything abstract.
- Prefer constructors for ordinary creation; use factories only for meaningful assembly complexity.
- Prefer explicit focused repository methods or query parameters over a generic repository or Specification framework unless the complexity warrants it.

Example: a concrete `GymService` uses a `GymRepository` trait. A `PostgresGymRepository` implements that trait. An Axum handler calls the concrete service directly. Domain objects remain ordinary Rust types.

## 6. Strategic Design and Distillation

Identify the core domain that differentiates the product, supporting capabilities necessary for it, and generic capabilities that can use established services or libraries.

- Invest in rich modeling where business rules are complex or important.
- Keep supporting and generic CRUD functionality simple.
- Reassess domain boundaries as requirements evolve rather than prematurely splitting deployments.

## Common Mistakes

| Mistake | Correction |
| --- | --- |
| Technical-layer-first global folders | Organize around business modules. |
| Shared universal model | Give each context ownership of its model and contract. |
| Business rules scattered through handlers or SQL adapters | Move rules to the appropriate domain or application operation. |
| Services depending directly on concrete external adapters | Use consumer-owned infrastructure traits and inject implementations. |
| Trait for every concrete internal type | Keep internal types concrete unless abstraction solves an actual problem. |
| Giant aggregates or premature events | Model actual consistency boundaries and use straightforward calls by default. |
| Bounded context treated as a mandatory microservice | Preserve modular boundaries without introducing distributed deployment overhead. |

## Review Diagnostic

Evaluate the following based on relevance to the feature, not an arbitrary numerical DDD score:

- Are business terms clear and consistent?
- Are module ownership and public contracts explicit?
- Do domain types enforce meaningful business invariants?
- Do aggregate boundaries reflect real consistency needs?
- Are infrastructure dependencies inverted and external data translated appropriately?
- Are internal collaborators concrete unless another abstraction is warranted?
- Are simple operations kept simple and are events justified?

## Further Reading

- Eric Evans, *Domain-Driven Design: Tackling Complexity in the Heart of Software*.
- [Upstream DDD skill and supporting references](https://github.com/wondelai/skills/tree/main/domain-driven-design).
