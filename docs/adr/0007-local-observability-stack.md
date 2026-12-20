# ADR-0007: Optional local observability stack with Docker Compose

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), who approved decisions D4 and D12 of the M1 plan (see [ADR-0001](0001-m1-approved-decisions-index.md))

## Context

`AGENTS.md` describes an optional dev-local Docker Compose observability stack (Collector, Grafana, Loki, Prometheus, Tempo) that must not be required for every development session, and lists its exact layout as not decided. Decision D4 of the M1 plan, approved in ADR-0001, assigns it to slice M1-07 as a profile of the local Compose project introduced in [ADR-0006](0006-local-compose-postgres.md). Application instrumentation is provider-independent OTLP (D12), so the stack only has to receive it. The cloud Collector topology and Grafana Cloud export are not decided and are out of scope.

## Decision

- `compose/observability.yaml` defines five services, all in the Compose profile `observability`: `otel-collector`, `tempo`, `loki`, `prometheus`, `grafana`. Configuration lives under `observability/`. A plain `docker compose up` still starts only `db`; `docker compose --profile observability up -d --wait` adds the stack.
- `compose.yaml` gains one `include` entry for `compose/observability.yaml` (with `project_directory: .`, like the database file). Compose has no optional `include` (see ADR-0006), so the entry is added now that the file exists.
- Images are pinned to the latest stable releases on 2026-12-20: Collector contrib 0.167.0, Tempo 3.1.2, Loki 3.7.11, Prometheus v3.17.0, Grafana 13.4.0.
- Data flow: the backend (on the host) exports OTLP to the Collector (`127.0.0.1:4317` gRPC, `127.0.0.1:4318` HTTP). The Collector runs `memory_limiter` then `queue_batch` and exports traces to Tempo (OTLP gRPC), logs to Loki's native OTLP endpoint, and metrics to Prometheus by remote write (receiver enabled by `--web.enable-remote-write-receiver`). Only `service.name`, `service.version` and `deployment.environment.name` resource attributes become metric labels.
- Grafana provisions the three datasources with fixed UIDs, trace-to-logs (query `{service_name=...} | trace_id=...`), log-to-trace (derived field on the OTLP `trace_id` structured metadata), and one read-only dashboard, "BJJ Platform - Backend baseline", built only from baseline metrics: `http.server.request.duration`, `db.client.connection.count` and `.max`, `db.client.operation.duration`, `bjj.db.transaction.failures`.
- Only Grafana (host port 3300, not Grafana's 3000 which the Next.js dev server uses) and the two OTLP ports are published, all on `127.0.0.1`. Loki, Tempo and Prometheus have no host ports.
- Nothing points outside the machine. Grafana's update checks, analytics, news feed and plugin pre-install are disabled; Loki and Tempo usage reporting is disabled. There are no Grafana Cloud endpoints or credentials, no cloud Collector configuration and no alert rules. The Grafana admin login is a development-only default, overridable through the git-ignored root `.env`.
- Short retention keeps disk use small: 72 h for Loki, 3 d for Prometheus. Tempo keeps its default.

## Alternatives considered

- Grafana Alloy instead of the OpenTelemetry Collector: `AGENTS.md` approves the OpenTelemetry Collector and keeps instrumentation independent of Grafana tooling.
- The Collector `batch` processor named in the plan: deprecated in Collector 0.167 in favour of `queue_batch`, which keeps its behaviour and defaults; `queue_batch` is used so the config does not start with a deprecated component. The Prometheus remote-write exporter has no exporter-level batching of its own, so a processor is still needed.
- Prometheus native OTLP receiver (`--web.enable-otlp-receiver`) instead of remote write: remote write was the plan's choice and gives explicit control over which resource attributes become labels.
- Publishing Loki, Tempo and Prometheus on loopback for direct access: not needed (Grafana and Explore cover it), and fewer published ports means fewer conflicts. Easy to add per developer with a Compose override.
- Tempo `metrics_generator`, exemplars, and trace-to-metrics links: not baseline requirements (YAGNI).
- Anonymous Grafana access: convenient, but a local web page could then drive an unauthenticated admin API on loopback; a password login costs one line in the README.
- Healthchecks via an extra sidecar for Loki, Tempo and the Collector: their images have no shell, so in-container checks are impossible; a probe container adds a moving part for little value.

## Consequences

- Developers get a local Grafana with `--profile observability`; the stack costs about 520 MiB of memory (measured idle) and is absent from default runs.
- `up --wait` cannot report Loki, Tempo and the Collector as healthy; Grafana's datasource health and the `/ready` endpoints are the signals (documented in `observability/README.md`). Prometheus and Grafana have real healthchecks.
- Docker Compose must be told the profile to manage the stack: `docker compose down` alone leaves it running.
- Metric names on the dashboard assume the backend sets the unit `s` on the two duration histograms and uses the attribute names from the M1 plan. M1-04 and M1-05 must keep those names, and should configure millisecond-to-second histogram bucket boundaries; the OpenTelemetry default boundaries make percentiles meaningless for durations in seconds.
- Image upgrades are deliberate pull requests. Tempo 3 and the Collector were both changing configuration keys at pinning time (Tempo's compactor was replaced; several Collector components were renamed), so upgrades need a re-run of the README check.
- Cloud Collector topology, Grafana Cloud export, alerting, SLIs, SLOs and any retention beyond local needs stay open.
