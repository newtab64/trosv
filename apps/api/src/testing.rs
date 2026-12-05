use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// A fresh application over a copy of `DATABASE_URL` holding the demo data.
/// Each test's writes are rolled back.
#[must_use]
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "false"),
            ("APP_KEY", "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE="),
            ("APP_URL", "http://localhost:8000"),
            ("FAKE_MODE", "false"),
            ("GEMINI_API_KEY", "test-key"),
            ("AUTH_THROTTLE_PER_MINUTE", "10"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("DB_CONNECTION", "postgres"),
            ("DB_TIME_PRECISION", "0"),
        ])
        .refresh_database()
        .seed_once(crate::seeders::database)
}
