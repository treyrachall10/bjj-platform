//! Health endpoints. Unauthenticated; exempt from the JWT middleware slot added in M2.

use axum::{
    Extension, Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use bjj_http::ProblemDetails;
use bjj_postgres::Database;
use serde::Serialize;
use tracing::warn;

pub fn router() -> Router {
    Router::new()
        .route("/live", get(live))
        .route("/ready", get(ready))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthStatus {
    status: &'static str,
}

/// Liveness: the process is up and able to serve. Checks no dependencies.
async fn live() -> Json<HealthStatus> {
    Json(HealthStatus { status: "ok" })
}

/// Readiness: PostgreSQL answers within a short timeout. The failure body says nothing about
/// the database; the cause is logged as a fixed category.
async fn ready(Extension(database): Extension<Database>) -> Response {
    match database.ping().await {
        Ok(()) => Json(HealthStatus { status: "ok" }).into_response(),
        Err(unavailable) => {
            // WARN, because the central middleware already logs the 5xx at ERROR with the request
            // id; this line only adds the failure category.
            warn!(
                reason = unavailable.reason(),
                "readiness check failed: database unavailable"
            );
            ProblemDetails::new(StatusCode::SERVICE_UNAVAILABLE).into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::{
        Extension,
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
    };
    use bjj_postgres::{Database, DatabaseUrl};
    use tower::ServiceExt;

    use crate::{config::AppConfig, http};

    const UNREACHABLE_URL: &str = "postgres://leaky-user:leaky-password@127.0.0.1:1/leaky-db";

    fn database(url: &str) -> Database {
        Database::connect_lazy(
            &DatabaseUrl::parse(url).unwrap(),
            1,
            &opentelemetry::global::meter("test"),
        )
    }

    async fn get_path(path: &str, database: Database) -> axum::response::Response {
        let config = AppConfig::from_lookup(|key| match key {
            "BJJ_ENV" => Some("dev-local".to_owned()),
            "BJJ_DATABASE_URL" => Some(UNREACHABLE_URL.to_owned()),
            _ => None,
        })
        .unwrap();
        http::router(&config)
            .layer(Extension(database))
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    async fn json_body(response: axum::response::Response) -> serde_json::Value {
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    #[tokio::test]
    async fn liveness_returns_ok_json() {
        let response = get_path("/api/v1/health/live", database(UNREACHABLE_URL)).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            json_body(response).await,
            serde_json::json!({ "status": "ok" })
        );
    }

    #[tokio::test]
    async fn liveness_is_only_served_under_api_v1() {
        assert_eq!(
            get_path("/health/live", database(UNREACHABLE_URL))
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn readiness_is_ok_when_the_database_answers() {
        let Ok(url) = std::env::var("BJJ_DATABASE_URL") else {
            eprintln!("BJJ_DATABASE_URL is not set; skipping database test");
            return;
        };

        let response = get_path("/api/v1/health/ready", database(&url)).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            json_body(response).await,
            serde_json::json!({ "status": "ok" })
        );
    }

    #[tokio::test]
    async fn readiness_is_503_problem_json_without_connection_details_when_the_database_is_down() {
        let response = get_path("/api/v1/health/ready", database(UNREACHABLE_URL)).await;

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        let request_id = response.headers()["x-request-id"].clone();
        let body = json_body(response).await;
        assert_eq!(body["status"], 503);
        assert_eq!(body["type"], "about:blank");
        let instance = body["instance"].as_str().unwrap();
        assert!(instance.starts_with("urn:uuid:"), "{instance}");
        assert_eq!(
            instance.strip_prefix("urn:uuid:"),
            request_id.to_str().ok(),
            "instance is the request id"
        );
        let text = body.to_string();
        for leak in [
            "leaky",
            "127.0.0.1",
            "postgres",
            "sqlx",
            "refused",
            "password",
        ] {
            assert!(!text.contains(leak), "{text} leaks {leak}");
        }
    }

    #[tokio::test]
    async fn liveness_stays_ok_while_the_database_is_down() {
        let live = get_path("/api/v1/health/live", database(UNREACHABLE_URL)).await;
        let ready = get_path("/api/v1/health/ready", database(UNREACHABLE_URL)).await;

        assert_eq!(live.status(), StatusCode::OK);
        assert_eq!(ready.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
