# Local observability stack (dev-local, optional)

A disposable Grafana stack for looking at the backend's telemetry on your machine. It is never required: a plain `docker compose up -d --wait` starts only the database. Local only: nothing here contains Grafana Cloud endpoints or credentials, and the cloud Collector topology is not decided or configured. See [ADR-0007](../docs/adr/0007-local-observability-stack.md).

## Run it

From the repository root (Docker Compose v2.20 or newer):

```bash
docker compose --profile observability up -d --wait   # database + observability stack
docker compose --profile observability down -v        # stop and delete all data (database included)
```

`docker compose down` without `--profile observability` does not stop the stack, because Compose only manages services of the profiles you name.

| What | Where (host, loopback only) | Notes |
| --- | --- | --- |
| Grafana | <http://127.0.0.1:3300> | login `admin` / `bjj_dev_password_not_a_secret` (development-only; override with `BJJ_GRAFANA_ADMIN_PASSWORD`). Port 3300 avoids the Next.js dev server on 3000 (`BJJ_GRAFANA_PORT`) |
| OTLP gRPC / HTTP into the Collector | `127.0.0.1:4317` / `127.0.0.1:4318` | `BJJ_OTLP_GRPC_PORT`, `BJJ_OTLP_HTTP_PORT` |

Loki, Tempo and Prometheus are reachable only inside the Compose network (and through Grafana); they publish no host ports.

## Point the backend at it

```bash
OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318
OTEL_EXPORTER_OTLP_PROTOCOL=http/protobuf
```

These are the standard variables from the M1 plan's catalog. The stack does not change what the backend emits; it only receives it.

## Layout

| Path | Purpose |
| --- | --- |
| `collector/config.yaml` | OTLP in (gRPC and HTTP), `memory_limiter` then `queue_batch`, traces to Tempo, logs to Loki (native OTLP endpoint), metrics to Prometheus by remote write |
| `tempo/config.yaml` | single-binary Tempo, local storage |
| `loki/config.yaml` | single-binary Loki, filesystem storage, 72 h retention |
| `prometheus/prometheus.yml` | remote-write receiver (enabled by a flag in `compose/observability.yaml`); scrapes only Prometheus and the Collector's own metrics; 3 d retention |
| `grafana/provisioning/datasources/` | Prometheus, Loki and Tempo with fixed UIDs; trace to logs and log to trace links |
| `grafana/dashboards/backend-baseline.json` | the single baseline dashboard |

Images are pinned in `compose/observability.yaml`; bump them deliberately in a pull request and re-run the check below.

## Baseline dashboard

"BJJ Platform - Backend baseline" uses only the baseline metrics from `AGENTS.md`, under the standard OpenTelemetry names (the Collector's Prometheus translation adds unit and type suffixes):

| Panel | OTLP metric | Prometheus series |
| --- | --- | --- |
| Request rate, error rate (5xx share), latency percentiles | `http.server.request.duration` (s) | `http_server_request_duration_seconds_{count,bucket}` |
| Database pool connections | `db.client.connection.count{state}`, `db.client.connection.max` | `db_client_connection_count`, `db_client_connection_max` |
| Database operation duration | `db.client.operation.duration` (s) | `db_client_operation_duration_seconds_bucket` |
| Transaction failures | `bjj.db.transaction.failures{reason}` | `bjj_db_transaction_failures_total` |

Panels stay empty until the backend emits the metric. Latency percentiles are only as precise as the histogram bucket boundaries the backend configures; keep boundaries in the millisecond to second range (the OpenTelemetry default boundaries start at 0, 5, 10 and are far too coarse for request durations in seconds).

## Check that it works

Datasource health (expects three `OK`):

```bash
for u in bjj-prometheus bjj-loki bjj-tempo; do
  curl -s -u admin:bjj_dev_password_not_a_secret http://127.0.0.1:3300/api/datasources/uid/$u/health; echo
done
```

Send synthetic traces, logs and metrics with `telemetrygen` (no backend needed):

```bash
T=ghcr.io/open-telemetry/opentelemetry-collector-contrib/telemetrygen:v0.167.0
docker run --rm --network host $T traces  --otlp-endpoint 127.0.0.1:4317 --otlp-insecure --service smoke --traces 5
docker run --rm --network host $T logs    --otlp-endpoint 127.0.0.1:4317 --otlp-insecure --service smoke --logs 5
docker run --rm --network host $T metrics --otlp-endpoint 127.0.0.1:4317 --otlp-insecure --service smoke --metrics 5 --otlp-metric-name smoke.gauge
```

Then in Grafana Explore: Loki `{service_name="smoke"}`, Prometheus `smoke_gauge`, Tempo search for service `smoke`. Tempo 3 can take 30 seconds or more to make new traces searchable.

Correlation: a log record carries the OTLP `trace_id`, which Loki stores as structured metadata. In Explore, a log line links to its trace ("View trace"), and a span's "Logs for this trace" opens `{service_name="..."} | trace_id="..."`.

## Resource use

Measured idle with the database running (Docker on Linux, light synthetic traffic): Grafana about 275 MiB, Tempo 75 MiB, Loki 60 MiB, Prometheus 50 MiB, Collector 58 MiB, so roughly 520 MiB for the stack and under 1 % CPU. Plan for about 1 GiB of free memory.

## Known limits

- Loki, Tempo and the Collector images contain no shell, so Compose cannot run in-container healthchecks for them; `up --wait` waits for those services to be running, and Grafana's datasource health is the readiness signal. Prometheus and Grafana have healthchecks.
- Tempo uses its default retention (14 days of local disk); Loki and Prometheus are set to 72 h and 3 d. `down -v` resets everything.
- Grafana runs with a development-only admin login on loopback. There is no authentication hardening, alerting or long retention by design.
