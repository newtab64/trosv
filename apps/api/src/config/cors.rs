use laravel::config::cors::{Allowed, Cors};
use laravel::config::{self, Env};
use laravel::time::ToSpan;

#[config::section]
fn cors(env: &Env) -> Cors {
    let get = |key: &str, default: &str| env.get::<String>(key).unwrap_or_else(|| default.to_owned());
    let mut origins = vec![get("FRONTEND_URL", "http://localhost:3001")];
    origins.extend(
        get("FRONTEND_EXTRA_URLS", "")
            .split(',')
            .map(|origin| origin.trim().to_owned()),
    );
    origins.push(get("FRONTEND_PREVIEW_URL", "http://localhost:3002"));
    origins.retain(|origin| !origin.is_empty());

    Cors {
        paths: vec!["api/*".to_owned(), "broadcasting/auth".to_owned()],
        methods: Allowed::Any,
        origins: Allowed::only(origins),
        origin_patterns: Vec::new(),
        headers: Allowed::only(vec![
            "Accept".to_owned(),
            "Content-Type".to_owned(),
            "Authorization".to_owned(),
        ]),
        exposed_headers: Vec::new(),
        max_age: Some(0.seconds().into()),
        credentials: false,
    }
}
