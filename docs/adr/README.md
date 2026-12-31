# Architecture Decision Records

An ADR records one significant architectural or engineering decision, the context it was made in, and its consequences. ADRs record decisions the user has approved. A discrepancy between an ADR and `AGENTS.md` or `docs/ARCHITECTURE.md` is a defect to fix in those documents.

## Conventions

- One decision per file, named `NNNN-short-kebab-title.md` with a zero-padded sequence number. Numbers are never reused.
- Start from [`0000-template.md`](0000-template.md) (short MADR format).
- Status is one of `Proposed`, `Accepted`, `Rejected`, `Deprecated`, or `Superseded by ADR-NNNN`.
- Accepted ADRs are not rewritten. To change a decision, add a new ADR and mark the old one superseded.
- Add every new ADR to the index below in the same pull request.
- A decision that `AGENTS.md` or `docs/ARCHITECTURE.md` lists as open stays open until the user approves it; record the approval in the ADR.

## Index

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-m1-approved-decisions-index.md) | M1 approved decisions index | Accepted |
| [0002](0002-backend-workspace-and-composition-root.md) | Backend workspace, composition root and liveness | Accepted |
| [0003](0003-problem-details-and-middleware-stack.md) | Problem Details error model and central middleware stack | Accepted |
| [0004](0004-backend-observability-baseline.md) | Backend observability baseline | Accepted |
| [0005](0005-postgres-access-and-unit-of-work.md) | PostgreSQL access, readiness and Unit of Work | Accepted |
| [0006](0006-local-compose-postgres.md) | Local development environment with Docker Compose and PostgreSQL | Accepted |
| [0007](0007-local-observability-stack.md) | Optional local observability stack (Collector, Grafana, Loki, Prometheus, Tempo) | Accepted |
| [0008](0008-frontend-foundation.md) | Frontend foundation | Accepted |
| [0009](0009-environment-configuration-and-secrets.md) | Environment configuration conventions and secrets hygiene | Accepted |
| [0010](0010-testing-foundation.md) | Testing foundation | Accepted |
