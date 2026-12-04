use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::summary::find_summary;
use super::{Found, find, images};
use crate::modules::auth::{User, avatar_key, viewer};
use crate::shared::errors::not_found;
use crate::shared::php;

#[derive(db::FromRow)]
struct Ratings {
    listing: Option<f64>,
    landlord: Option<f64>,
    area: Option<f64>,
}

/// The id whose favorites show as hearts: only students have any.
pub(super) fn favorites_of(user: Option<&User>) -> i64 {
    user.filter(|user| user.is_student()).map_or(0, |user| user.id)
}

/// The student's chat about this room, and whether they may still review it.
async fn chat_state(listing: i64, student: i64) -> laravel::Result<(Option<i64>, bool)> {
    let conversation =
        db::query!("SELECT id FROM conversations WHERE listing_id = {listing} AND student_id = {student}")
            .scalar::<i64>()
            .await?;
    let reviewed = db::query!("SELECT id FROM reviews WHERE listing_id = {listing} AND student_id = {student}")
        .scalar::<i64>()
        .await?
        .is_some();
    Ok((conversation, conversation.is_some() && !reviewed))
}

async fn detail(listing: Found, user: Option<&User>) -> laravel::Result<Value> {
    let mut body = find_summary(listing.id, favorites_of(user))
        .await?
        .ok_or_else(not_found)?
        .resource();

    let (id, owner, ward) = (listing.id, listing.user_id, listing.ward_id);
    let amenities: Vec<Value> = db::query!(
        "SELECT a.id, a.name FROM amenities a
         JOIN amenity_listing al ON al.amenity_id = a.id WHERE al.listing_id = {id} ORDER BY a.id"
    )
    .select_as::<(i64, String)>()
    .await?
    .into_iter()
    .map(|(id, name)| json!({ "id": id, "name": name }))
    .collect();
    let ratings = db::query!(
        "SELECT (SELECT round(avg(listing_rating), 1)::float8 FROM reviews WHERE listing_id = {id}) AS listing,
                (SELECT round(avg(r.landlord_rating), 1)::float8 FROM reviews r
                 JOIN listings l ON l.id = r.listing_id WHERE l.user_id = {owner}) AS landlord,
                (SELECT round(avg(r.listing_rating), 1)::float8 FROM reviews r
                 JOIN listings l ON l.id = r.listing_id WHERE l.ward_id = {ward}) AS area"
    )
    .select_as::<Ratings>()
    .await?
    .into_iter()
    .next()
    .map(|ratings| {
        json!({
            "listing_avg": ratings.listing.map(php::float),
            "landlord_avg": ratings.landlord.map(php::float),
            "area_avg": ratings.area.map(php::float),
        })
    });
    let landlord = User::find(owner).await?.map(|landlord| {
        json!({
            "id": landlord.id,
            "name": landlord.name,
            "avatar": avatar_key(landlord.id, landlord.avatar.as_deref()),
            "phone": user.and(landlord.phone.as_deref()),
        })
    });

    let (conversation, can_review) = match user.filter(|user| user.is_student()) {
        Some(student) => chat_state(id, student.id).await?,
        None => (None, false),
    };

    if let Some(body) = body.as_object_mut() {
        body.insert("description".into(), json!(listing.description));
        body.insert("created_at".into(), json!(listing.created_at));
        body.insert("images".into(), json!(images::list(id).await?));
        body.insert("amenities".into(), json!(amenities));
        body.insert("landlord".into(), json!(landlord));
        body.insert("ratings".into(), json!(ratings));
        body.insert("my_conversation_id".into(), json!(conversation));
        body.insert("can_review".into(), json!(can_review));
    }
    Ok(body)
}

/// A just-written listing answers without its city and rating, as in PHP.
pub(super) async fn saved_detail(listing: Found, user: &User) -> laravel::Result<Json<Value>> {
    let mut body = detail(listing, Some(user)).await?;
    for path in ["/ward/city", "/avg_rating"] {
        if let Some(field) = body.pointer_mut(path) {
            *field = Value::Null;
        }
    }
    Ok(Json(json!({ "data": body })))
}

pub(crate) async fn show(Params(id): Params<i64>, request: Request) -> laravel::Result<Json<Value>> {
    let user = viewer(&request).await?;
    let listing = find(id).await?.visible_to(user.as_ref())?;
    let body = detail(listing, user.as_ref()).await?;
    Ok(Json(json!({ "data": body })))
}
