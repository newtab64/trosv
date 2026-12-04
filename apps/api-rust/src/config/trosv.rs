use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub(crate) struct Trosv {
    /// Anything but `false` answers locally, without Gemini.
    #[env("FAKE_MODE", default = "true")]
    pub(crate) fake_mode: String,
    #[env("GEMINI_API_KEY")]
    pub(crate) gemini_api_key: Option<String>,
    #[env("LLM_API_KEY")]
    pub(crate) llm_api_key: Option<String>,
    #[env("GEMINI_MODEL", default = "gemini-3.5-flash-lite")]
    pub(crate) gemini_model: String,
    #[env("AUTH_THROTTLE_PER_MINUTE", default = 10)]
    pub(crate) auth_throttle: i64,
    #[env("TRUSTED_PROXIES", default = "")]
    pub(crate) trusted_proxies: String,
    #[env("SANCTUM_TOKEN_TTL_MINUTES", default = 43200)]
    pub(crate) token_ttl_minutes: u64,
}

impl Trosv {
    /// `GEMINI_API_KEY`, else `LLM_API_KEY`; an empty value counts as unset.
    pub(crate) fn gemini_key(&self) -> Option<&str> {
        [&self.gemini_api_key, &self.llm_api_key]
            .into_iter()
            .filter_map(Option::as_deref)
            .find(|key| !key.is_empty())
    }
}
