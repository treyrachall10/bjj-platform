---
name: clean-architecture
description: Apply inward-facing dependency rules to layered modular backends. Use when organizing presentation, application, domain and infrastructure layers, defining dependency injection or isolating external services with pragmatic ports and adapters.
license: MIT
metadata:
  author: wondelai
  adaptation: pragmatic layered architecture with selective dependency inversion
---

# Clean Architecture Framework

Adapted from [wondelai/skills — clean-architecture](https://github.com/wondelai/skills/tree/main/clean-architecture) (upstream version 1.4.0, MIT), based on Robert C. Martin's Clean Architecture. This adaptation is standalone and deliberately avoids mandatory interfaces for internal collaborators.

Project constraints in `AGENTS.md` (full record: `/cursor/stores/self/docs/architecture.md`) take precedence over this skill.

## Core Principle

Source dependencies point toward business policy, not outward toward technical implementation details. Keep business rules independent of web frameworks, databases, queues and external providers while minimizing unnecessary abstractions.

## 1. Layers and the Dependency Rule

Organize by business module first and technical layer second.

| Layer | Responsibility | Dependencies |
| --- | --- | --- |
| Presentation | HTTP routing, request/response translation and handlers | Concrete application services; application contracts |
| Application | Use cases, orchestration, resource authorization, transaction coordination | Domain and inward-owned infrastructure ports |
| Domain | Entities, value objects and business invariants | Domain types and framework-independent primitives |
| Infrastructure | Persistence and external service adapters | Inward-owned port contracts and external libraries |

Infrastructure implements contracts defined in domain/application. Runtime control can flow from an application service to an infrastructure adapter, but the service's source dependency is the inward-owned contract. The composition root is allowed to know about all layers to assemble the system.

Do not import Axum, SQLx or external provider SDK types into domain logic. Do not make the application layer depend directly on concrete infrastructure implementations.

## 2. Selective Dependency Inversion and Injection

Use abstraction where it protects a real architecture boundary, not at every method call.

| Relationship | Default design |
| --- | --- |
| Handler -> application service/use case | Concrete type |
| Application service -> domain entity/internal helper | Concrete type or function |
| Application service -> database repository | Trait/interface |
| Application service -> object storage, message queue or external identity provider | Trait/interface |
| Infrastructure adapter -> external library | Concrete SDK/client |
| Module -> another module | Contracts crate; concrete unless a trait has a specific benefit |

- Define ports in the consuming inner layer. Aggregate repository contracts can live in domain; use-case persistence contracts and other external I/O ports generally belong in application.
- Implement ports in infrastructure. Use domain/application input, result and error types instead of external representations.
- Construct and inject concrete adapters at startup. Do not instantiate them inside business operations.
- In Rust, use generics or trait objects as appropriate; dynamic dispatch is not a requirement.
- Keep infrastructure ports even if only one production implementation exists: testability and isolation justify the boundary.
- Do not require paired input/output interfaces for every use case, an interface per service or a generic repository base trait.
- Do not create abstractions solely for theoretical future flexibility.

## 3. Entities and Use Cases

Entities express domain business rules. Application use cases coordinate domain operations, I/O, permissions and consistency requirements.

- Keep use cases focused on a business operation and accept/return plain application or domain values.
- Keep HTTP-specific validation and response mapping in presentation; enforce business invariants in domain and resource access in application as appropriate.
- Use concrete application services or functions by default, grouping related operations when that is clearer than a separate class/struct per use case.
- Separate persistence models from domain types when their shapes or semantics differ; avoid mechanical DTO duplication where it provides no isolation or clarity.
- Simple CRUD operations may use thin domain models or application orchestration without artificial behavior-rich wrappers.

## 4. Interface Adapters and Frameworks

External adapters translate between application contracts and external mechanisms.

- Axum handlers translate requests into calls to concrete application services.
- SQLx repositories implement persistence contracts and own SQL, mapping and storage-specific errors.
- Object storage, queue and identity adapters implement focused application ports.
- The startup/composition root assembles configuration, shared clients, repositories, application services and routes.
- Do not add a presenter, controller facade or extra translation layer unless it has a real role.
- Share technical infrastructure such as database pools without sharing module-private business persistence.

## 5. Component and SOLID Principles

Keep closely related code together and maintain explicit module boundaries. Avoid dependency cycles and unnecessary coupling.

- Single responsibility: group code around cohesive business reasons for change.
- Open/closed: introduce extension points when real variation demands them, not preemptively.
- Liskov substitution: implementations of a port must honor its semantic contract.
- Interface segregation: keep infrastructure ports focused on consumer needs; avoid giant generic interfaces.
- Dependency inversion: protect business policy from external mechanisms through inward-owned ports.

Apply KISS, YAGNI and DRY pragmatically. Do not sacrifice correctness, security or clear boundaries for fewer files; equally, do not manufacture layers or abstractions merely to satisfy a checklist.

## 6. Boundaries and Testing

Use full boundaries where the separation matters; choose the simplest mechanism that preserves them.

- Keep domain tests independent of web servers and databases.
- Test application behavior with focused fakes of infrastructure ports when useful.
- Test actual infrastructure behavior with integration tests, including database constraints and transactions.
- Test presentation for routing, input, authorization behavior and error mapping.
- Ensure modules interact through contracts crates rather than private repositories or tables. Cross-module calls are in-process, not HTTP.
- Avoid a service split or remote interface until a real deployment, scaling or isolation need exists.

## Common Mistakes

| Mistake | Correction |
| --- | --- |
| SQLx or provider-specific types in business logic | Move external mechanics into infrastructure and use inward-owned contracts. |
| Business rules in handlers | Delegate to concrete application operations and domain types. |
| Application service instantiates a database adapter | Construct dependencies in startup and inject them. |
| Interfaces for all handlers, services and domain entities | Keep internal collaborators concrete; reserve abstraction for real boundaries. |
| One giant generic repository or service | Use focused operations reflecting business requirements. |
| Circular module dependencies | Clarify ownership and public contracts; break the dependency cycle. |
| Mandatory events or microservices | Prefer synchronous internal calls and modular deployment until justified. |

## Review Diagnostic

Do not apply an arbitrary architecture score or penalize the absence of unnecessary abstractions. Verify instead:

- Is the source dependency direction inward at infrastructure boundaries?
- Are external I/O contracts owned by their consumers and implemented in infrastructure?
- Are internal collaborators concrete unless a real abstraction is justified?
- Are business rules testable without an external framework or database?
- Are use cases independent of HTTP and provider-specific types?
- Does startup assemble dependencies explicitly?
- Are module ownership, authorization and consistency preserved?

## Further Reading

- Robert C. Martin, *Clean Architecture: A Craftsman's Guide to Software Structure and Design*.
- [Upstream Clean Architecture skill and supporting references](https://github.com/wondelai/skills/tree/main/clean-architecture).
