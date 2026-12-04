use std::collections::HashMap;

mod gemini;
mod local;

use laravel::db;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::config::trosv::Trosv;
use crate::modules::auth::{LANDLORD, STUDENT, User, interest_list};
use crate::shared::errors::{Failure, not_found};
use crate::shared::validation::{
    Input,
    Rule::{Array, Exists, In, Int, Max, Min, Nullable, Num, Required, Sometimes, Str},
    Validator, invalid, to_ids, to_int, to_num,
};
use crate::shared::{input, php};

#[derive(Debug, Clone, Copy)]
enum Task {
    Roommates,
    PriceAdvice,
    Areas,
    Chat,
    Description,
}

/// Gemini when it is configured, else (or when it fails) the local answer.
async fn ask(task: Task, payload: Value, required: &[&str]) -> laravel::Result<Map<String, Value>> {
    let down = |reason: String| {
        tracing::error!(?task, reason, "AI unavailable");
        laravel::Error::from(Failure::AiUnavailable(reason))
    };
    let settings = laravel::config();
    let config = settings.section::<Trosv>();
    let key = config.gemini_key();
    let fake = config.fake_mode.trim().to_lowercase() != "false";
    let written = match key.filter(|_| !fake) {
        None => None,
        Some(key) => match task {
            Task::Roommates => gemini::roommates(key, &payload).await,
            Task::PriceAdvice => gemini::price_advice(key, &payload).await,
            Task::Areas => gemini::areas(key, &payload).await,
            Task::Chat => gemini::chat(key, &payload).await,
            Task::Description => gemini::description(key, &payload).await,
        },
    };
    let answer = match written {
        Some(answer) => answer,
        None if !fake && key.is_none() => {
            return Err(down(
                "GEMINI_API_KEY or LLM_API_KEY is not set and FAKE_MODE is off.".into(),
            ));
        }
        None => match task {
            Task::Roommates => local::roommates(&payload),
            Task::PriceAdvice => local::price_advice(&payload).map_err(down)?,
            Task::Areas => local::areas(&payload),
            Task::Chat => local::chat(&payload),
            Task::Description => local::description(&payload),
        },
    };
    let Value::Object(data) = answer else {
        return Err(down("AI answer is not an object.".into()));
    };
    if let Some(field) = required.iter().find(|field| !data.contains_key(**field)) {
        return Err(down(format!("AI answer is missing required field '{field}'.")));
    }
    Ok(data)
}

/// PHP's `(int)` cast of a JSON value.
fn cast_int(value: Option<&Value>) -> i64 {
    php::whole(value.and_then(to_num).unwrap_or(0.0))
}

fn string(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or_default()
}

fn rows(response: &Map<String, Value>) -> &[Value] {
    response
        .get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn data(value: &Value) -> Json<Value> {
    Json(json!({ "data": value }))
}

fn candidate(user: &User) -> Value {
    json!({
        "id": user.id,
        "budget_min": user.budget_min.unwrap_or(0),
        "budget_max": user.budget_max.unwrap_or(0),
        "sleep_schedule": user.sleep_schedule,
        "cleanliness": user.cleanliness,
        "smoking": user.smoking.unwrap_or(false),
        "personality": user.personality,
        "interests": interest_list(user.interests.as_deref()),
    })
}

pub(crate) async fn roommates(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Value>> {
    me.require(STUDENT)?;
    let complete = me.school_id.is_some()
        && me.budget_min.is_some()
        && me.budget_max.is_some()
        && me.sleep_schedule.is_some()
        && me.cleanliness.is_some()
        && me.smoking.is_some()
        && me.personality.is_some()
        && me.looking_for_roommate;
    if !complete {
        return Err(invalid("profile", "Hãy hoàn thiện hồ sơ và bật tìm bạn cùng phòng."));
    }

    let (id, my_school, min, max) = (me.id, me.school_id, me.budget_min, me.budget_max);
    let found = db::query!(
        "SELECT * FROM users WHERE role = 'student' AND looking_for_roommate AND id <> {id}
           AND budget_min <= {max} AND budget_max >= {min}
         ORDER BY school_id = {my_school} DESC, updated_at DESC LIMIT 20"
    )
    .select_as::<User>()
    .await?;
    if found.is_empty() {
        return Ok(data(&json!([])));
    }

    let response = ask(
        Task::Roommates,
        json!({
            "requester": candidate(&me),
            "candidates": found.iter().map(candidate).collect::<Vec<_>>(),
            "limit": 5,
        }),
        &["results"],
    )
    .await?;

    let school_ids: Vec<i64> = found.iter().filter_map(|user| user.school_id).collect();
    let schools: HashMap<i64, String> = db::query!(
        "SELECT id, name FROM schools
         WHERE id IN (SELECT value::bigint FROM jsonb_array_elements_text({school_ids}::jsonb))"
    )
    .select_as::<(i64, String)>()
    .await?
    .into_iter()
    .collect();

    let mine = interest_list(me.interests.as_deref());
    let mut results: Vec<(usize, i64, i64, Value)> = Vec::new();
    for row in rows(&response) {
        let wanted = cast_int(row.get("id"));
        let Some(user) = found
            .iter()
            .find(|user| user.id == wanted)
            .filter(|_| results.len() < 5)
        else {
            continue;
        };
        let theirs = interest_list(user.interests.as_deref());
        let shared: Vec<&str> = mine.iter().copied().filter(|item| theirs.contains(item)).collect();
        let score = cast_int(row.get("score"));
        results.push((
            shared.len(),
            score,
            user.id,
            json!({
                "user_id": user.id,
                "name": user.name,
                "school": user.school_id.as_ref().and_then(|school| schools.get(school)),
                "interests": theirs,
                "interests_shared": shared,
                "score": score,
                "reason": string(row.get("reason")),
            }),
        ));
    }
    results.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    Ok(data(&results.into_iter().map(|(.., row)| row).collect()))
}

#[derive(db::FromRow)]
struct Room {
    title: String,
    kind: String,
    price: i32,
    area: f64,
    address: String,
    description: Option<String>,
    ward_id: i64,
    ward: String,
    city_id: i64,
}

async fn visible_room(id: i64) -> laravel::Result<Option<(Room, Vec<String>)>> {
    let room = db::query!(
        "SELECT l.title, l.type AS kind, l.price, l.area_m2::float8 AS area, l.address, l.description,
                l.ward_id, w.name AS ward, w.city_id
         FROM listings l JOIN wards w ON w.id = l.ward_id WHERE l.id = {id} AND l.status <> 'hidden'"
    )
    .select_as::<Room>()
    .await?;
    let Some(room) = room.into_iter().next() else {
        return Ok(None);
    };
    let amenities = db::query!(
        "SELECT a.name FROM amenities a JOIN amenity_listing al ON al.amenity_id = a.id
         WHERE al.listing_id = {id} ORDER BY a.id"
    )
    .select_as::<(String,)>()
    .await?;
    Ok(Some((room, amenities.into_iter().map(|(name,)| name).collect())))
}

fn median(sorted: &[i32]) -> f64 {
    let at = |index: usize| sorted.get(index).copied().map_or(0.0, f64::from);
    f64::midpoint(at(sorted.len().saturating_sub(1) / 2), at(sorted.len() / 2))
}

pub(crate) async fn price_advice(
    Authenticated(me): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    me.require(STUDENT)?;
    let input = input::all(&request)?;
    Validator::new(&input, vec![("listing_id", vec![Required, Int, Exists("listings")])])
        .messages(&[
            ("listing_id.required", "Tin đăng là bắt buộc."),
            ("listing_id.exists", "Tin đăng không tồn tại."),
        ])
        .validate()
        .await?;
    let id = input.get("listing_id").and_then(to_int).unwrap_or(0);
    let (room, amenities) = visible_room(id).await?.ok_or_else(not_found)?;

    let kind = room.kind.as_str();
    let (low, high) = ((room.area * 0.6).to_string(), (room.area * 1.4).to_string());
    let mut scope = "ward";
    let mut prices: Vec<i32> = Vec::new();
    for (name, ward, city) in [("ward", Some(room.ward_id), None), ("city", None, Some(room.city_id))] {
        scope = name;
        prices = db::query!(
            "SELECT l.price FROM listings l JOIN wards w ON w.id = l.ward_id
             WHERE l.status <> 'hidden' AND l.id <> {id} AND l.type = {kind}
               AND l.area_m2 BETWEEN {low}::text::numeric AND {high}::text::numeric
               AND (l.ward_id = {ward} OR w.city_id = {city})
             ORDER BY l.price"
        )
        .select_as::<(i32,)>()
        .await?
        .into_iter()
        .map(|(price,)| price)
        .collect();
        if prices.len() >= 3 {
            break;
        }
    }
    if prices.len() < 3 {
        return Err(invalid("listing_id", "Chưa đủ tin tương tự để so sánh giá."));
    }

    let stats = json!({
        "count": prices.len(),
        "min": prices.first(),
        "median": php::whole(median(&prices).round()),
        "max": prices.last(),
        "scope": scope,
    });
    let response = ask(
        Task::PriceAdvice,
        json!({
            "listing": {
                "type": room.kind,
                "price": room.price,
                "area_m2": php::float(room.area),
                "ward": room.ward,
                "amenities": amenities,
            },
            "stats": stats,
        }),
        &["verdict", "fair_min", "fair_max", "tips", "message"],
    )
    .await?;
    let tips: Vec<&Value> = match response.get("tips") {
        Some(Value::Array(tips)) => tips.iter().filter(|tip| tip.is_string()).collect(),
        Some(Value::Object(tips)) => tips.values().filter(|tip| tip.is_string()).collect(),
        Some(tip) if tip.is_string() => vec![tip],
        _ => Vec::new(),
    };
    Ok(data(&json!({
        "listing_price": room.price,
        "verdict": string(response.get("verdict")),
        "fair_min": cast_int(response.get("fair_min")),
        "fair_max": cast_int(response.get("fair_max")),
        "tips": tips,
        "message": string(response.get("message")),
        "stats": stats,
    })))
}

#[derive(db::FromRow)]
struct Area {
    id: i64,
    name: String,
    lat: Option<f64>,
    lng: Option<f64>,
    listings: i64,
    price: f64,
    rating: Option<f64>,
}

#[derive(db::FromRow)]
struct School {
    name: String,
    lat: Option<f64>,
    lng: Option<f64>,
    city_id: Option<i64>,
    city: Option<String>,
}

async fn preferences(request: &Request) -> laravel::Result<Input> {
    Validator::new(
        &input::all(request)?,
        vec![
            ("budget_min", vec![Sometimes, Nullable, Int, Min(0.0)]),
            ("budget_max", vec![Sometimes, Nullable, Int, Min(0.0)]),
            ("school_id", vec![Sometimes, Nullable, Int, Exists("schools")]),
            ("priorities", vec![Sometimes, Nullable, Array]),
            (
                "priorities.*",
                vec![In(&["cheap", "near_school", "well_rated", "many_options"])],
            ),
        ],
    )
    .messages(&[
        ("priorities.*", "Giá trị ưu tiên không hợp lệ."),
        ("school_id.exists", "Trường không tồn tại."),
    ])
    .attributes(&[("priorities", "Ưu tiên")])
    .validate()
    .await
}

pub(crate) async fn area_suggestions(
    Authenticated(me): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    me.require(STUDENT)?;
    let input = preferences(&request).await?;

    let given = |key: &str| input.get(key).and_then(to_int);
    let min = given("budget_min").or_else(|| me.budget_min.map(i64::from));
    let max = given("budget_max").or_else(|| me.budget_max.map(i64::from));
    if min.is_none() && max.is_none() {
        return Err(invalid("budget_min", "Hãy cung cấp ngân sách hoặc hoàn thiện hồ sơ."));
    }
    let (min, max) = (min.unwrap_or(0), max.unwrap_or(i64::MAX));
    let school_id = given("school_id").or(me.school_id);
    let school = db::query!(
        "SELECT s.name, s.latitude::float8 AS lat, s.longitude::float8 AS lng, s.city_id, c.name AS city
         FROM schools s LEFT JOIN cities c ON c.id = s.city_id WHERE s.id = {school_id}"
    )
    .select_as::<School>()
    .await?
    .into_iter()
    .next();

    let city_id = school.as_ref().and_then(|school| school.city_id);
    let areas = db::query!(
        "SELECT w.id, w.name, w.latitude::float8 AS lat, w.longitude::float8 AS lng, count(*) AS listings,
                avg(l.price)::float8 AS price, avg(r.rating)::float8 AS rating
         FROM wards w JOIN listings l ON l.ward_id = w.id
         LEFT JOIN LATERAL (SELECT avg(listing_rating) AS rating FROM reviews WHERE listing_id = l.id) r ON true
         WHERE l.status = 'available' AND l.price BETWEEN {min} AND {max}
           AND ({city_id}::bigint IS NULL OR w.city_id = {city_id})
         GROUP BY w.id ORDER BY w.id"
    )
    .select_as::<Area>()
    .await?;
    if areas.is_empty() {
        return Ok(data(&json!([])));
    }

    let stats: Vec<Value> = areas
        .iter()
        .map(|area| {
            let points = school
                .as_ref()
                .and_then(|school| Some((school.lat?, school.lng?, area.lat?, area.lng?)));
            json!({
                "ward_id": area.id,
                "name": area.name,
                "listings_count": area.listings,
                "avg_price": php::whole(area.price.round()),
                "avg_rating": area.rating.map(|rating| php::float(php::round(rating, 1))),
                "distance_to_school_km": points.map(|(a, b, c, d)| php::float(php::haversine_km(a, b, c, d, 2))),
            })
        })
        .collect();
    let response = ask(
        Task::Areas,
        json!({
            "preferences": {
                "budget_min": min,
                "budget_max": max,
                "priorities": input.get("priorities").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!([])),
                "school": school.as_ref().map(|school| &school.name),
                "city": school.as_ref().and_then(|school| school.city.as_ref()),
            },
            "areas": stats,
            "limit": 3,
        }),
        &["results"],
    )
    .await?;

    let mut results = Vec::new();
    for row in rows(&response) {
        let wanted = cast_int(row.get("ward_id"));
        let Some(area) = stats
            .iter()
            .find(|area| area.get("ward_id") == Some(&json!(wanted)))
            .filter(|_| results.len() < 3)
        else {
            continue;
        };
        results.push(json!({
            "ward_id": area.get("ward_id"),
            "name": area.get("name"),
            "reason": string(row.get("reason")),
            "stats": {
                "listings_count": area.get("listings_count"),
                "avg_price": area.get("avg_price"),
                "avg_rating": area.get("avg_rating"),
                "distance_to_school_km": area.get("distance_to_school_km"),
            },
        }));
    }
    Ok(data(&json!(results)))
}

pub(crate) async fn chat(_user: Authenticated<User>, request: Request) -> laravel::Result<Json<Value>> {
    let input = input::all(&request)?;
    Validator::new(
        &input,
        vec![
            ("message", vec![Required, Str, Min(1.0), Max(1000.0)]),
            ("history", vec![Sometimes, Nullable, Array, Max(10.0)]),
            ("history.*.role", vec![In(&["user", "assistant"])]),
            ("history.*.content", vec![Required, Str, Max(2000.0)]),
            ("listing_id", vec![Sometimes, Nullable, Int, Exists("listings")]),
        ],
    )
    .messages(&[
        ("message.required", "Tin nhắn là bắt buộc."),
        ("message.max", "Tin nhắn tối đa 1000 ký tự."),
        ("history.max", "Lịch sử tối đa 10 lượt."),
        ("history.*.role", "Vai trò trong lịch sử chỉ là user hoặc assistant."),
        (
            "history.*.content.max",
            "Nội dung từng lượt lịch sử tối đa 2.000 ký tự.",
        ),
        ("listing_id.exists", "Tin đăng không tồn tại."),
    ])
    .attributes(&[("message", "Tin nhắn"), ("history", "Lịch sử")])
    .validate()
    .await?;

    let listing = match input.get("listing_id").and_then(to_int) {
        Some(id) => visible_room(id).await?.map(|(room, amenities)| {
            json!({
                "title": room.title,
                "price": room.price,
                "area_m2": php::float(room.area),
                "address": room.address,
                "ward": room.ward,
                "amenities": amenities,
                "description": room.description,
            })
        }),
        None => None,
    };
    let history: Vec<Value> = match input.get("history") {
        Some(Value::Array(turns)) => turns.clone(),
        Some(Value::Object(turns)) => turns.values().cloned().collect(),
        _ => Vec::new(),
    };
    let history: Vec<Value> = history
        .iter()
        .map(|turn| json!({ "role": string(turn.get("role")), "content": string(turn.get("content")) }))
        .collect();
    let response = ask(
        Task::Chat,
        json!({ "message": input.get("message"), "history": history, "listing": listing }),
        &["reply"],
    )
    .await?;
    Ok(data(&json!({ "reply": response.get("reply") })))
}

pub(crate) async fn description(
    Authenticated(me): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    me.require(LANDLORD)?;
    let input = Validator::new(
        &input::all(&request)?,
        vec![
            ("title", vec![Sometimes, Nullable, Str, Max(200.0)]),
            ("type", vec![Sometimes, Nullable, In(&["room", "apartment", "house"])]),
            ("price", vec![Sometimes, Nullable, Int, Min(0.0)]),
            ("area_m2", vec![Sometimes, Nullable, Num, Min(0.0)]),
            ("address", vec![Sometimes, Nullable, Str, Max(255.0)]),
            ("ward_id", vec![Sometimes, Nullable, Int, Exists("wards")]),
            ("amenity_ids", vec![Sometimes, Nullable, Array]),
            ("amenity_ids.*", vec![Int, Exists("amenities")]),
        ],
    )
    .messages(&[
        ("type", "Loại nhà không hợp lệ."),
        ("ward_id.exists", "Quận không tồn tại."),
        ("amenity_ids.*.exists", "Tiện ích không tồn tại."),
    ])
    .attributes(&[("ward_id", "Quận"), ("amenity_ids", "Tiện ích")])
    .validate()
    .await?;

    let ward_id = input.get("ward_id").and_then(to_int);
    let ward = db::query!("SELECT name FROM wards WHERE id = {ward_id}")
        .scalar::<String>()
        .await?;
    let amenities = match to_ids(input.get("amenity_ids")) {
        None => None,
        Some(ids) => {
            let all = db::query!("SELECT id, name FROM amenities ORDER BY id")
                .select_as::<(i64, String)>()
                .await?;
            Some(
                all.into_iter()
                    .filter(|(id, _)| ids.contains(id))
                    .map(|(_, name)| name)
                    .collect::<Vec<_>>(),
            )
        }
    };
    let title = input
        .get("title")
        .filter(|title| !title.is_null())
        .cloned()
        .unwrap_or_else(|| json!("Nhà cho thuê"));
    let response = ask(
        Task::Description,
        json!({
            "title": title,
            "type": input.get("type"),
            "price": input.get("price"),
            "area_m2": input.get("area_m2"),
            "address": input.get("address"),
            "ward": ward,
            "amenities": amenities,
        }),
        &["description"],
    )
    .await?;
    Ok(data(&json!({ "description": response.get("description") })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_of_even_and_odd() {
        assert_eq!(median(&[1, 2, 9]), 2.0);
        assert_eq!(median(&[1, 2, 3, 9]), 2.5);
    }
}
