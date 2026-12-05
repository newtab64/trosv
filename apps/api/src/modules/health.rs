use laravel::db;
use laravel::prelude::*;
use serde_json::json;

/// Internal probe: never exposes the underlying error.
pub(crate) async fn show() -> Response {
    let ok = db::query!("SELECT 1").select_one().await.is_ok();
    let body = json!({
        "ok": ok,
        "app": laravel::config().app.name,
        "database": if ok { "ok" } else { "unavailable" },
        "time": laravel::now().timestamp().strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string(),
    });
    (
        if ok {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(body),
    )
        .into_response()
}
