use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::detail::detail;
use super::{Search, TYPES, find};
use crate::modules::auth::{LANDLORD, User};
use crate::shared::errors::not_found;
use crate::shared::paginate::Page;
use crate::shared::sql::Bind;
use crate::shared::validation::{
    Input, Rule,
    Rule::{Array, Between, Exists, In, Int, Max, Min, Nullable, Num, Required, Sometimes, Str},
    Validator, to_ids, to_int, to_num,
};
use crate::shared::{files, input};

pub(crate) async fn mine(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Json<Value>> {
    user.require(LANDLORD)?;
    let query = input::query(&request);
    let page = Page::from_query(&query).await?;
    let mut binds = vec![Bind::Int(0), Bind::Int(user.id)];
    let mut filter = "l.user_id = $2".to_owned();
    if let Some(status) = query
        .get("status")
        .and_then(Value::as_str)
        .filter(|status| *status != "0")
    {
        binds.push(Bind::Text(status.to_owned()));
        filter.push_str(" AND l.status = $3");
    }
    Search {
        binds,
        distance: None,
        joins: "",
        filter,
        order: "l.id DESC".to_owned(),
    }
    .page(&page)
    .await
}

async fn validated(input: &Input, partial: bool) -> laravel::Result<Input> {
    let presence = if partial { Sometimes } else { Required };
    let mut rules: Vec<(&'static str, Vec<Rule>)> = vec![
        ("title", vec![presence, Str, Min(5.0), Max(200.0)]),
        ("type", vec![presence, In(TYPES)]),
        ("price", vec![presence, Int, Between(100_000.0, 100_000_000.0)]),
        ("area_m2", vec![presence, Num, Between(5.0, 1000.0)]),
        ("address", vec![presence, Str, Max(300.0)]),
        ("latitude", vec![presence, Num, Between(-90.0, 90.0)]),
        ("longitude", vec![presence, Num, Between(-180.0, 180.0)]),
        ("ward_id", vec![presence, Int, Exists("wards")]),
        ("description", vec![Sometimes, Nullable, Str, Max(5000.0)]),
        ("amenity_ids", vec![Sometimes, Array]),
        ("amenity_ids.*", vec![Int, Exists("amenities")]),
    ];
    if partial {
        rules.push(("status", vec![Sometimes, In(&["available", "rented", "hidden"])]));
    }
    Validator::new(input, rules)
        .messages(&[
            ("required", "Cần cung cấp :attribute."),
            ("string", ":attribute phải là chuỗi."),
            ("integer", ":attribute phải là số nguyên."),
            ("numeric", ":attribute phải là số."),
            ("array", ":attribute phải là một mảng."),
            ("exists", ":attribute không tồn tại."),
            ("in", ":attribute không hợp lệ."),
        ])
        .attributes(&[
            ("title", "Tiêu đề"),
            ("type", "Loại tin"),
            ("price", "Giá"),
            ("area_m2", "Diện tích"),
            ("address", "Địa chỉ"),
            ("latitude", "Vĩ độ"),
            ("longitude", "Kinh độ"),
            ("ward_id", "Quận"),
            ("description", "Mô tả"),
            ("amenity_ids", "Tiện ích"),
            ("amenity_ids.*", "Tiện ích"),
        ])
        .validate()
        .await
}

/// Insert or update the listing and its amenities together.
async fn save(user: &User, id: Option<i64>, data: &Input) -> laravel::Result<i64> {
    let text = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_owned);
    let num = |key: &str| data.get(key).and_then(to_num);
    let int = |key: &str| data.get(key).and_then(to_int);
    let (title, kind, address, status) = (text("title"), text("type"), text("address"), text("status"));
    let (price, ward) = (int("price"), int("ward_id"));
    let (area, lat, lng) = (num("area_m2"), num("latitude"), num("longitude"));
    // Null clears the description; leaving it out keeps it.
    let (new_description, description) = (data.contains_key("description"), text("description"));
    let amenities = to_ids(data.get("amenity_ids"));
    let owner = user.id;

    db::transaction(async |_tx| {
        let insert = || {
            db::query!(
                "INSERT INTO listings (user_id, ward_id, title, description, type, price, area_m2, address,
                                       latitude, longitude, status, created_at, updated_at)
                 VALUES ({owner}, {ward}, {title}, {description}, {kind}, {price}, {area}::float8::numeric, {address},
                         {lat}::float8::numeric, {lng}::float8::numeric, 'available',
                         date_trunc('second', timezone('utc', now())), date_trunc('second', timezone('utc', now())))
                 RETURNING id"
            )
        };
        let update = |listing: i64| {
            db::query!(
                "UPDATE listings SET ward_id = COALESCE({ward}, ward_id), title = COALESCE({title}, title),
                    description = CASE WHEN {new_description} THEN {description} ELSE description END,
                    type = COALESCE({kind}, type), price = COALESCE({price}, price),
                    area_m2 = COALESCE({area}::float8::numeric, area_m2), address = COALESCE({address}, address),
                    latitude = COALESCE({lat}::float8::numeric, latitude),
                    longitude = COALESCE({lng}::float8::numeric, longitude), status = COALESCE({status}, status),
                    updated_at = date_trunc('second', timezone('utc', now()))
                 WHERE id = {listing} RETURNING id"
            )
        };
        let saved = id.map_or_else(insert, update);
        let listing = saved.scalar::<i64>().await?.ok_or_else(not_found)?;
        if let Some(amenities) = amenities {
            db::query!("DELETE FROM amenity_listing WHERE listing_id = {listing}")
                .delete()
                .await?;
            db::query!(
                "INSERT INTO amenity_listing (listing_id, amenity_id)
                 SELECT {listing}, value::bigint FROM jsonb_array_elements_text({amenities}::jsonb)
                 ON CONFLICT DO NOTHING"
            )
            .insert()
            .await?;
        }
        Ok(listing)
    })
    .await
}

pub(crate) async fn store(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.require(LANDLORD)?;
    let data = validated(&input::all(&request)?, false).await?;
    let id = save(&user, None, &data).await?;
    let body = detail(find(id).await?, Some(&user)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "data": body }))))
}

pub(crate) async fn update(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let listing = find(id).await?;
    user.require(LANDLORD)?;
    let data = validated(&input::all(&request)?, true).await?;
    listing.owned_by(&user)?;
    save(&user, Some(id), &data).await?;
    let body = detail(find(id).await?, Some(&user)).await?;
    Ok(Json(json!({ "data": body })))
}

pub(crate) async fn destroy(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Json<Value>> {
    let listing = find(id).await?;
    user.require(LANDLORD)?;
    listing.owned_by(&user)?;
    let paths = db::query!("SELECT path FROM listing_images WHERE listing_id = {id}")
        .select_as::<(String,)>()
        .await?;
    db::query!("DELETE FROM listings WHERE id = {id}").delete().await?;
    for (path,) in paths {
        files::remove("public", &path).await;
    }
    Ok(Json(json!({ "data": null })))
}
