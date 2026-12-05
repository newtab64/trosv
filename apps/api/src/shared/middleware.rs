use laravel::cache;
use laravel::http::{Next, Request, Response, middleware};
use laravel::time::ToSpan;

use super::errors::Failure;
use crate::modules::auth::User;

pub(crate) const STRICT_POLICY: &str = "default-src 'none'; frame-ancestors 'none'";

/// Every response, errors included. A response that already has a CSP keeps it.
pub(crate) fn apply_security_headers(response: Response) -> Response {
    let has_policy = response.headers().contains_key("content-security-policy");
    let response = response
        .with_header("x-content-type-options", "nosniff")
        .with_header("referrer-policy", "strict-origin-when-cross-origin")
        .with_header("x-frame-options", "DENY");
    if has_policy {
        response
    } else {
        response.with_header("content-security-policy", STRICT_POLICY)
    }
}

#[middleware]
pub(crate) async fn security_headers(request: Request, next: Next) -> Response {
    apply_security_headers(next.run(request).await)
}

/// Refuses to serve a production deploy that would leak debug pages or sign with no key.
#[middleware]
pub(crate) async fn ensure_production_config(request: Request, next: Next) -> laravel::Result<Response> {
    let app = &laravel::config().app;
    if app.env.is_production() {
        if app.debug {
            tracing::error!("Refusing to serve: APP_DEBUG must be false in production.");
            return Err(laravel::abort(500));
        }
        if app.key.as_deref().unwrap_or_default().is_empty() {
            tracing::error!("Refusing to serve: APP_KEY must be set in production.");
            return Err(laravel::abort(500));
        }
    }
    Ok(next.run(request).await)
}

/// Echoes a sane client-supplied X-Request-Id, or a fresh UUID.
#[middleware]
pub(crate) async fn request_id(request: Request, next: Next) -> Response {
    let id = request
        .header("x-request-id")
        .filter(|id| (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .map_or_else(|| laravel::str::uuid().to_string(), str::to_owned);
    tracing::debug!(request_id = %id, path = request.path(), "request");
    next.run(request).await.with_header("x-request-id", id)
}

/// Fixed window per user and route, for routes behind the token guard.
#[middleware]
pub(crate) async fn throttle(request: Request, next: Next, limit: i64, window: i64) -> laravel::Result<Response> {
    let who = match request.user::<User>().await? {
        Some(user) => format!("u:{}", user.id),
        None => format!("ip:{}", request.ip()),
    };
    count(&request, &who, limit, window).await?;
    Ok(next.run(request).await)
}

/// The same per IP, for public routes, which have no guard to ask for a user.
#[middleware]
pub(crate) async fn throttle_ip(request: Request, next: Next, limit: i64, window: i64) -> laravel::Result<Response> {
    let who = format!("ip:{}", request.ip());
    count(&request, &who, limit, window).await?;
    Ok(next.run(request).await)
}

/// Counted before handling, so parallel requests cannot all slip through.
/// The framework's `Throttle` is a token bucket, which refills early.
async fn count(request: &Request, who: &str, limit: i64, window: i64) -> laravel::Result<()> {
    let route = request
        .current_route()
        .map_or_else(|| request.path().to_owned(), |route| route.uri().to_owned());
    let key = format!("api-throttle:{who}:{}|{route}", request.method());
    if cache::increment_or_add(&key, 1, window.seconds()).await? > limit {
        return Err(Failure::Throttled.into());
    }
    Ok(())
}
