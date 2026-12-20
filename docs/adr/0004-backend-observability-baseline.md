# ADR-0004: Backend observability baseline

- Status: Accepted
- Date: 2026-12-20
- Approved by: Project owner (repository owner), through the approved M1 Project Foundation plan, slice M1-04, and decision D12 of that plan (indexed in [ADR-0001](0001-m1-approved-decisions-index.md))

## Context

`AGENTS.md` requires baseline telemetry from central code, not per endpoint: HTTP request count, latency and error rate always collected regardless of trace sampling; request traces; startup, shutdown and failure logs; OpenTelemetry with the `tracing` ecosystem; instrumentation independent of Grafana; per-environment log level and sampling; dev and production telemetry never mixed; export failures never interrupting normal operation. M1-04 delivers the backend side. The local stack that receives it is M1-07 (optional Compose profile); cloud Collector topology and Grafana Cloud wiring are not decided.

## Decision

- **One crate, `bjj-observability`** (`backend/shared/observability`), isolates every OpenTelemetry dependency. `app` depends on it, not on `opentelemetry*`. It exposes `init(&TelemetryConfig) -> TelemetryGuard`, `meter()` for later slices, and the HTTP layers `http::metrics` and `http::trace`.
- **Crate set, pinned in lockstep in `[workspace.dependencies]`:** `opentelemetry`, `opentelemetry_sdk`, `opentelemetry-otlp`, `opentelemetry-appender-tracing`, `opentelemetry-semantic-conventions` at 0.33, with `tracing-opentelemetry` 0.34 (the release built for 0.33) and `tower-http` 0.7 (`trace` feature). The OpenTelemetry Rust API still changes between minor versions: bump them together and re-run the tests in `bjj-observability` and `app/tests/telemetry.rs`, which exercise the exporters end to end.
- **Transport.** OTLP over HTTP/protobuf only (D12), `reqwest` blocking client on the SDK's own export threads, rustls for `https` endpoints. The configured base endpoint gets `/v1/traces`, `/v1/metrics`, `/v1/logs` appended and is passed to each exporter explicitly, so per-signal `OTEL_EXPORTER_OTLP_*_ENDPOINT` variables cannot redirect export around the isolation guards. Credentials (`OTEL_EXPORTER_OTLP_HEADERS`), the export timeout and the batch tunables (`OTEL_BSP_*`, `OTEL_BLRP_*`) are read by the SDK itself and are never copied into `AppConfig`.
- **Signals.** Metrics: `http.server.request.duration` (unit `s`, explicit buckets 1 ms to 10 s) with exactly `http.request.method` (standard methods, otherwise `_OTHER`), `http.route` (template, or `unmatched`) and `http.response.status_code`; recorded by a layer, independent of trace sampling. Traces: one server span per request named from the route template, with method, route, status and request id; no headers, query string or body; health probes get no span but are counted in metrics. Logs: `tracing` events go to the console and, through `opentelemetry-appender-tracing`, to OTLP; records emitted while handling a traced request carry its trace and span ids.
- **Sampling.** `ParentBased(TraceIdRatio)`; ratio `1.0` in dev-local and dev-cloud, `0.2` in production, overridable with `OTEL_TRACES_SAMPLER_ARG`. Inbound `traceparent` headers are deliberately not extracted: no upstream propagator exists yet, and honouring a client-supplied sampled flag would let any caller force telemetry volume. The parent-based wrapper is in place for when propagation is decided.
- **Spans are exported at INFO and above regardless of `RUST_LOG`**, so lowering the log level cannot silently remove traces; volume is controlled by sampling.
- **Log format (resolves the ANSI follow-up from ADR-0002).** JSON lines in dev-cloud and production, and for startup failures before the environment is known; human-readable in dev-local, coloured only when standard output is a terminal. dev-local's default filter keeps the HTTP and OpenTelemetry crates at `info` so debug output stays readable; an explicit `RUST_LOG` is used as given.
- **Failure behaviour.** Export runs on SDK background threads with bounded queues; a full queue drops telemetry. The SDK reports each failed batch as an ERROR event; those are hidden from the console and replaced by one WARN per kind of problem per 30 seconds, not exported themselves. The guard flushes with a 5 second bound when dropped at process exit.
- **Export-isolation guards (startup validation).** dev-local may export only to loopback, `localhost`, `host.docker.internal` or a single-label host (a Compose service) unless `BJJ_TELEMETRY_ALLOW_NON_LOCAL_EXPORT=true`. dev-cloud and production require `OTEL_EXPORTER_OTLP_ENDPOINT`, or `OTEL_SDK_DISABLED=true` as the explicit acknowledgement that they run without telemetry; setting both is a conflict. dev-local with no endpoint exports nothing. `deployment.environment.name` is always `BJJ_ENV`; a conflicting `OTEL_RESOURCE_ATTRIBUTES` value is rejected. Only `http/protobuf` is accepted for `OTEL_EXPORTER_OTLP_PROTOCOL`.
- **Reuse before custom code.** Custom code is limited to what no maintained crate provides at this size: the route and method labelling of two Axum layers, the export-failure rate limiter (about 60 lines, see Alternatives), the endpoint and resource-attribute parsing in config, and the OTLP endpoint guards.

## Alternatives considered

- **`axum-otel-metrics` / `axum-prometheus`**: third-party, tied to older OpenTelemetry versions or Prometheus naming, and they own the metric names and buckets that the dashboard contract fixes. A 40-line layer on the OpenTelemetry metrics API is simpler to keep correct.
- **`tower-http` `TraceLayer` only, with its default spans**: no OpenTelemetry-conformant span names or attributes, and it cannot skip health probes; used with custom span construction instead.
- **`tracing-throttle` for the failure warnings**: a young single-maintainer crate that deduplicates by event content; the need is one narrow rule (one warning per SDK problem kind per window), and the level change from ERROR to WARN needs a custom layer anyway.
- **`opentelemetry-semantic-conventions`** is used for attribute and metric names (stable constants, no transitive dependencies) rather than string literals.
- **gRPC (`tonic`) export**: rejected by D12. **`reqwest` async client or `hyper` client**: the async variants need the experimental async-runtime batch processors; the blocking client on the SDK's own threads is the default path and does not depend on the application's runtime.
- **A custom `BJJ_*` variable for disabling telemetry**: `OTEL_SDK_DISABLED` is the standard name, matching T4 (standard `OTEL_*` variables).
- **Drop rustls and allow only `http`**: saves about 80 crates and a C build step (aws-lc) for a topology that is not decided; kept because Grafana Cloud's OTLP endpoint and most cloud Collectors are `https` only, and an `https` endpoint would otherwise fail at runtime with only a warning. Easy to remove later by dropping the `reqwest-rustls` feature.

## Consequences

- New dependencies: the OpenTelemetry set above, `tower-http` (`trace`), `reqwest` with rustls (through `opentelemetry-http`), and dev-only `opentelemetry-proto` and `prost` for decoding the test receiver's payloads.
- Request spans correlate to error responses through the `request.id` span attribute (the id in `x-request-id` and in `instance` once M1-03's request-id layer is in); the trace id itself is not in the problem body (D11 uses the request id).
- Health probes are absent from traces by default; trace verification needs another route (a 404 is traced).
- Metric export interval defaults to 15 s in dev-local and 60 s elsewhere (`OTEL_METRIC_EXPORT_INTERVAL`, milliseconds). Request duration covers handling until the response head; streaming bodies are not timed, and a request whose client disconnects early is not recorded.
- Database, pool and transaction telemetry arrive with M1-05 using `bjj_observability::meter()`. Cross-module, external-call and background-job spans follow the `tracing` span conventions (documented in M1-12) and first appear with the code that makes those calls.
- SLIs, SLOs, alert thresholds, application CPU and memory metrics, the cloud Collector topology and Grafana Cloud configuration remain undecided and are not implemented.
