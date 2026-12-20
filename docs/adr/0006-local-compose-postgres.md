# ADR-0006: Local development environment with Docker Compose and PostgreSQL

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), who approved decisions D4, D14 and D15 of the M1 plan (see [ADR-0001](0001-m1-approved-decisions-index.md))

## Context

`AGENTS.md` requires a dev-local environment in which the database runs locally, and lists the exact local Docker Compose layout as open. Decision D4 of the M1 plan, approved in ADR-0001, fixes the layout. `docs/ARCHITECTURE.md` section 13 (local environment) and the M1-06 slice of the M1 plan describe the scope: one command gives every developer and agent the same PostgreSQL, with no broker and no Auth0 emulator.

## Decision

- A root `compose.yaml` (project name `bjj-platform`) includes `compose/db.yaml`. `compose/db.yaml` defines one `db` service in the default profile, so `docker compose up -d --wait` always starts it.
- `db` runs the official image `postgres:17.12-bookworm` (pinned minor and Debian release). The major version is 17, the latest PostgreSQL major that Supabase, our cloud database host, supports for new projects as of 2026-12-20 (Supabase also supports 15; it does not offer 16, 18 or 19). Matching the major version keeps local behaviour close to dev-cloud and production. The minor version is bumped deliberately in a pull request.
- Data lives in the named volume `db-data`. `docker compose down -v` deletes it and fully resets the database.
- The port is published only on `127.0.0.1` (default host port 5432, configurable with `BJJ_DB_PORT`).
- The healthcheck runs `pg_isready` over TCP on `127.0.0.1`. The image starts a temporary server that listens only on the Unix socket while it initialises a new data directory; a TCP check does not report healthy until the real server is up, which makes `up --wait` reliable.
- Credentials are development-only defaults (`bjj_dev` / `bjj_dev_password_not_a_secret`, database `bjj`) that are overridable through the git-ignored root `.env`. `.env.example` documents the variables. These values must not be reused in dev-cloud or production configuration.
- The backend and frontend run on the host. There is no backend `Dockerfile` or Compose `app` profile (D14 deferred it). There is no broker, Auth0 emulator, seed data, migration or schema (D5).
- The minimum Docker Compose version is v2.20.0 (`include`).
- The optional observability stack (`compose/observability.yaml`, profile `observability`, M1-07) joins by adding one entry to the `include` list in `compose.yaml`. The M1 plan proposed `required: false` on that entry, but the Compose Specification has no such attribute for `include` (only `path`, `project_directory` and `env_file`); Compose 2.40 fails with "no such file" when an included file is missing. The file is therefore not listed until it exists.

## Alternatives considered

- PostgreSQL 15: still supported by Supabase, but older; the default for new Supabase projects is 17.
- PostgreSQL 18: newest official image, but not offered by Supabase, so local behaviour could diverge from the hosted database.
- The Supabase `supabase/postgres` image: ships Supabase-specific roles and extensions that the platform does not use at this stage; the official image plus the same major version is simpler.
- One Compose file with profiles: rejected by D4 in favour of per-concern files, so the optional observability stack stays separate.
- Defining the observability include conditionally (shell logic, `COMPOSE_FILE`, or an empty placeholder file): more fragile than adding one line when the file exists.

## Consequences

- `docker compose up -d --wait` is the single command for the local database; the documented connection string is `postgres://bjj_dev:bjj_dev_password_not_a_secret@127.0.0.1:5432/bjj` (`BJJ_DATABASE_URL`).
- Developers with a host PostgreSQL on port 5432 must set `BJJ_DB_PORT`.
- M1-07 edits `compose.yaml` to add its include entry.
- The local broker or emulator (when the first asynchronous feature needs one) and the Auth0 local approach (M2) remain open and are decided by their own slices.
- Because the database user created by the image is a superuser, local tests can create test schemas freely; this does not mirror the privileges of the hosted database role, which is decided with cloud provisioning.
