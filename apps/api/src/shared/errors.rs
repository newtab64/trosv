//! Every `/api/*` error is JSON with a Vietnamese message (`API_CONTRACT` §1).

use laravel::http::{Request, Response};
use laravel::prelude::*;
use serde_json::{Value, json};

/// Errors whose body the API decides itself.
#[derive(Debug)]
pub(crate) enum Failure {
    /// 422 with Laravel's `{ message, errors }`.
    Invalid(Value),
    /// A status with its own message.
    Message(u16, &'static str),
    Throttled,
    AiUnavailable(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(body) => write!(f, "{body}"),
            Self::Message(_, message) => f.write_str(message),
            Self::Throttled => f.write_str(THROTTLED),
            Self::AiUnavailable(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for Failure {}

const THROTTLED: &str = "Bạn đã gửi quá nhiều yêu cầu. Vui lòng thử lại sau.";

pub(crate) fn forbidden() -> laravel::Error {
    laravel::abort(403)
}

pub(crate) fn not_found() -> laravel::Error {
    laravel::abort(404)
}

pub(crate) fn message(status: u16, text: &'static str) -> laravel::Error {
    Failure::Message(status, text).into()
}

fn json_response(status: u16, body: Value) -> Response {
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(body),
    )
        .into_response()
}

/// Symfony also lists the allowed methods; here only the `Allow` header does.
fn method_not_allowed(request: &Request) -> Response {
    let path = request.path().trim_start_matches('/');
    json_response(
        405,
        json!({ "message": format!("The {} method is not supported for route {path}.", request.method()) }),
    )
}

/// Replaces the framework's English error body on `/api/*`.
pub(crate) fn render(response: Response, error: &laravel::Error, request: &Request) -> Response {
    let failure = error.downcast_ref::<Failure>();
    let is_api = request.path().starts_with("/api/");

    let rendered = match failure {
        Some(Failure::Invalid(body)) => json_response(422, body.clone()),
        Some(Failure::Message(status, text)) => json_response(*status, json!({ "message": text })),
        Some(Failure::AiUnavailable(_)) => {
            json_response(503, json!({ "message": "Dịch vụ AI tạm thời không khả dụng." }))
        }
        Some(Failure::Throttled) => json_response(429, json!({ "message": THROTTLED })),
        None if is_api => {
            let status = error.status().as_u16();
            if status == 405 {
                return super::middleware::apply_security_headers(method_not_allowed(request));
            }
            let text = match status {
                401 => "Bạn chưa đăng nhập.",
                403 => "Bạn không có quyền thực hiện thao tác này.",
                404 => "Không tìm thấy dữ liệu.",
                _ => "Lỗi máy chủ.",
            };
            json_response(status, json!({ "message": text }))
        }
        None => response,
    };
    super::middleware::apply_security_headers(rendered)
}
