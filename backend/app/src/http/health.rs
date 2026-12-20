//! Health endpoints. Unauthenticated; exempt from the JWT middleware slot added in M2.

use axum::{Json, Router, routing::get};
use serde::Serialize;

pub fn router() -> Router {
    Router::new().route("/live", get(live))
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

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
    };
    use tower::ServiceExt;

    use crate::{config::AppConfig, http};

    async fn get_path(path: &str) -> axum::response::Response {
        let config =
            AppConfig::from_lookup(|key| (key == "BJJ_ENV").then(|| "dev-local".to_owned()))
                .unwrap();
        http::router(&config)
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn liveness_returns_ok_json() {
        let response = get_path("/api/v1/health/live").await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json, serde_json::json!({ "status": "ok" }));
    }

    #[tokio::test]
    async fn liveness_is_only_served_under_api_v1() {
        assert_eq!(
            get_path("/health/live").await.status(),
            StatusCode::NOT_FOUND
        );
    }
}
