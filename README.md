# BJJ Platform

A web platform that connects Brazilian Jiu-Jitsu gyms with their athletes through recorded training footage. Gyms distribute class footage to authorized members; athletes extract footage of their own training, build personal libraries, and review their progress.

The backend is a Rust modular monolith (Axum, SQLx, PostgreSQL) with independently deployed video processing workers. The frontend is Next.js with TypeScript and Tailwind CSS.

Status: Milestone M1 (Project Foundation) is in progress. There is no runnable application yet.

## Documentation map

| Document | Purpose |
| --- | --- |
| [`docs/PRD.md`](docs/PRD.md) | Product requirements and MVP scope |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Technical system design and architecture source of truth |
| [`AGENTS.md`](AGENTS.md) | Mandatory engineering and architectural constraints for contributors and agents |
| [`docs/adr/`](docs/adr/README.md) | Architecture decision records and the decision index |

## Getting started

Development setup instructions will be added in `docs/DEVELOPMENT.md` as the foundation milestone lands. Until then, the documents above are the reference.

## Contributing

Read [`AGENTS.md`](AGENTS.md) before making changes. Significant architectural decisions are recorded as ADRs under [`docs/adr/`](docs/adr/README.md).
