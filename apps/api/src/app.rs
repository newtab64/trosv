use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{LimitUploads, SecurityHeaders, TrustHosts};
use laravel::{Application, model};
use laravel_sanctum::{SanctumConfig, SanctumServiceProvider};

use crate::config::trosv::Trosv;
use crate::modules::auth::User;
use crate::routes;
use crate::shared::errors::Failure;
use crate::shared::{errors, middleware as mw};

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_config(|config, _| {
            let ttl = config.section::<Trosv>().token_ttl_minutes;
            let sanctum = config.section_mut::<SanctumConfig>();
            sanctum.expiration = Some(ttl);
            sanctum.guard = Vec::new();
            sanctum.routes = false;
        })
        .with_providers(|providers| {
            providers.add(SanctumServiceProvider::new().guard::<User>());
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, config| {
            let trosv = config.section::<Trosv>().clone();
            routing
                .api(move |route| routes::api(route, &trosv))
                .routes(routes::root)
                .health("/up");
        })
        .with_middleware(|middleware, config| {
            let proxies = config.section::<Trosv>().trusted_proxies.clone();
            if !proxies.is_empty() {
                middleware.trust_proxies(proxies.split(',').map(str::trim).map(str::to_owned));
            }
            middleware
                .remove::<SecurityHeaders>()
                // As in PHP: the container healthcheck and the proxies call by other names than APP_URL.
                .remove::<TrustHosts>()
                .prepend(mw::ensure_production_config)
                .prepend(mw::security_headers)
                .append(LimitUploads::megabytes(26))
                .api(|api| {
                    api.prepend(mw::request_id);
                });
        })
        .with_schedule(|schedule, _| {
            // Expired tokens would otherwise pile up forever, one per login.
            schedule.command("sanctum:prune-expired --hours=24").daily();
        })
        .with_errors(|errors, _| {
            errors.dont_report::<Failure>().respond(errors::render);
        })
}

#[must_use]
pub fn create() -> Application {
    configure().create()
}
