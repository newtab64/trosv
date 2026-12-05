use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::shared::input;
use crate::shared::validation::to_int;

fn city_filter(request: &Request) -> Option<i64> {
    let input = input::query(request);
    // PHP's `integer()` cast: unparsable text is 0, which matches nothing.
    input
        .get("city_id")
        .filter(|value| !value.is_null())
        .map(|value| to_int(value).unwrap_or(0))
}

async fn list(query: db::AnyQuery<'static>) -> laravel::Result<Json<Value>> {
    let rows = query.select_as::<Value>().await?;
    Ok(Json(json!({ "data": rows })))
}

pub(crate) async fn cities() -> laravel::Result<Json<Value>> {
    list(db::query!(
        "SELECT json_build_object('id', id, 'name', name, 'type', type,
                'latitude', trim_scale(latitude), 'longitude', trim_scale(longitude))
         FROM cities ORDER BY name"
    ))
    .await
}

pub(crate) async fn wards(request: Request) -> laravel::Result<Json<Value>> {
    let city = city_filter(&request);
    list(db::query!(
        "SELECT json_build_object('id', w.id, 'name', w.name,
                'city', CASE WHEN c.id IS NULL THEN NULL
                        ELSE json_build_object('id', c.id, 'name', c.name, 'type', c.type) END,
                'latitude', trim_scale(w.latitude), 'longitude', trim_scale(w.longitude))
         FROM wards w LEFT JOIN cities c ON c.id = w.city_id
         WHERE {city}::bigint IS NULL OR w.city_id = {city}
         ORDER BY w.name"
    ))
    .await
}

pub(crate) async fn schools(request: Request) -> laravel::Result<Json<Value>> {
    let city = city_filter(&request);
    list(db::query!(
        "SELECT json_build_object('id', s.id, 'name', s.name,
                'city', CASE WHEN c.id IS NULL THEN NULL
                        ELSE json_build_object('id', c.id, 'name', c.name, 'type', c.type) END,
                'ward', CASE WHEN w.id IS NULL THEN NULL
                        ELSE json_build_object('id', w.id, 'name', w.name) END,
                'latitude', trim_scale(s.latitude), 'longitude', trim_scale(s.longitude))
         FROM schools s
         LEFT JOIN cities c ON c.id = s.city_id
         LEFT JOIN wards w ON w.id = s.ward_id
         WHERE {city}::bigint IS NULL OR s.city_id = {city}
         ORDER BY s.name"
    ))
    .await
}

pub(crate) async fn amenities() -> laravel::Result<Json<Value>> {
    list(db::query!(
        "SELECT json_build_object('id', id, 'name', name) FROM amenities ORDER BY name"
    ))
    .await
}
