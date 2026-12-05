use laravel::broadcast::Channels;
use laravel::prelude::*;
use laravel_sanctum::authenticate;

use crate::config::trosv::Trosv;
use crate::modules::auth::{self, User};
use crate::modules::{ai, favorite, health, listing, messaging, reference};
use crate::shared::errors::not_found;
use crate::shared::middleware::{throttle, throttle_ip};

pub(crate) fn api(route: &mut Router, config: &Trosv) {
    route.get("/health", health::show);

    route.get("/cities", reference::cities);
    route.get("/wards", reference::wards);
    route.get("/schools", reference::schools);
    route.get("/amenities", reference::amenities);

    route
        .post("/register", auth::register)
        .middleware(throttle_ip(config.auth_throttle, 60));
    route
        .post("/login", auth::login)
        .middleware(throttle_ip(config.auth_throttle, 60));
    route.get("/users/{user}", auth::show_public);

    route.get("/listings", listing::index);
    route.get("/listings/{listing}", listing::show);
    route.get("/listings/{listing}/reviews", listing::reviews);

    route.middleware(authenticate::<User>()).group(|route| {
        route.post("/logout", auth::logout);
        route.get("/me", auth::me);
        route.put("/profile", auth::update_profile);

        route.get("/my/listings", listing::mine);
        route.post("/listings", listing::store);
        route.put("/listings/{listing}", listing::update);
        route.delete("/listings/{listing}", listing::destroy);
        route.post("/listings/{listing}/images", listing::upload_images);
        route.delete("/listings/{listing}/images/{image}", listing::delete_image);
        route.post("/listings/{listing}/reviews", listing::store_review);

        route.get("/favorites", favorite::index);
        route.put("/favorites/{listing}", favorite::attach);
        route.delete("/favorites/{listing}", favorite::detach);

        route.get("/conversations", messaging::index);
        route.post("/conversations", messaging::store);
        route.post("/users/{user}/message", messaging::store_direct);
        route.get("/conversations/{conversation}/messages", messaging::messages);
        route
            .post("/conversations/{conversation}/messages", messaging::send)
            .middleware(throttle(30, 60));
        route.post("/conversations/{conversation}/read", messaging::mark_read);
        route.delete("/messages/{message}", messaging::destroy);
        route.put("/messages/{message}/reactions", messaging::set_reaction);
        route.delete("/messages/{message}/reactions", messaging::remove_reaction);

        route.middleware(throttle(10, 60)).group(|route| {
            route.post("/ai/roommates", ai::roommates);
            route.post("/ai/price-advice", ai::price_advice);
            route.post("/ai/area-suggestions", ai::area_suggestions);
            route.post("/ai/chat", ai::chat);
            route.post("/ai/description", ai::description);
        });
    });

    route.fallback(async || not_found());
}

/// Outside `/api`, and without sessions or CSRF: both are authorized by the request itself.
pub(crate) fn root(route: &mut Router) {
    let mut channels = Channels::default();
    messaging::channels(&mut channels);
    route
        .post("/broadcasting/auth", channels)
        .middleware((authenticate::<User>(), throttle(120, 60)));
    route.get("/attachments/{message}", messaging::attachment);
}
