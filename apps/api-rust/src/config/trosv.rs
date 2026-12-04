use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub(crate) struct Trosv {
    #[env("AI_URL", default = "http://localhost:8001")]
    pub(crate) ai_url: String,
    #[env("AUTH_THROTTLE_PER_MINUTE", default = 10)]
    pub(crate) auth_throttle: i64,
    #[env("TRUSTED_PROXIES", default = "")]
    pub(crate) trusted_proxies: String,
    #[env("SANCTUM_TOKEN_TTL_MINUTES", default = 43200)]
    pub(crate) token_ttl_minutes: u64,
}
