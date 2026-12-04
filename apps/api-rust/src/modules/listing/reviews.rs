use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::find;
use crate::modules::auth::{STUDENT, User, avatar_key, viewer};
use crate::shared::errors::{message, not_found};
use crate::shared::input;
use crate::shared::paginate::Page;
use crate::shared::sql::{self, NOW, iso};
use crate::shared::validation::{
    Rule::{Between, Int, Max, Nullable, Required, Str},
    Validator, invalid, to_int,
};

#[derive(db::FromRow)]
struct Review {
    id: i64,
    student_id: i64,
    student: String,
    listing_rating: i32,
    landlord_rating: i32,
    comment: Option<String>,
    created_at: Option<String>,
}

fn select() -> String {
    format!(
        "SELECT r.id, r.student_id, u.name AS student, r.listing_rating::int AS listing_rating,
                r.landlord_rating::int AS landlord_rating, r.comment, {} AS created_at
         FROM reviews r JOIN users u ON u.id = r.student_id",
        iso("r.created_at")
    )
}

impl Review {
    /// PHP loads the student as `id,name` only, so the avatar is always the derived one.
    fn resource(&self) -> Value {
        json!({
            "id": self.id,
            "student": {
                "id": self.student_id,
                "name": self.student,
                "avatar": avatar_key(self.student_id, None),
            },
            "listing_rating": self.listing_rating,
            "landlord_rating": self.landlord_rating,
            "comment": self.comment,
            "created_at": self.created_at,
        })
    }
}

pub(crate) async fn reviews(Params(id): Params<i64>, request: Request) -> laravel::Result<Json<Value>> {
    let user = viewer(&request).await?;
    find(id).await?.visible_to(user.as_ref())?;
    let page = Page::from_query(&input::query(&request)).await?;
    let total = db::query!("SELECT count(*) FROM reviews WHERE listing_id = {id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let rows = sql::query(format!(
        "{} WHERE r.listing_id = $1 ORDER BY r.id DESC LIMIT {} OFFSET {}",
        select(),
        page.size,
        page.offset()
    ))?
    .bind(id)
    .select_as::<Review>()
    .await?;
    Ok(Json(page.envelope(
        &rows.iter().map(Review::resource).collect::<Vec<_>>(),
        total,
    )))
}

pub(crate) async fn store_review(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let listing = find(id).await?;
    user.require(STUDENT)?;
    let data = Validator::new(
        &input::all(&request)?,
        vec![
            ("listing_rating", vec![Required, Int, Between(1.0, 5.0)]),
            ("landlord_rating", vec![Required, Int, Between(1.0, 5.0)]),
            ("comment", vec![Nullable, Str, Max(1000.0)]),
        ],
    )
    .messages(&[
        ("required", "Cần cung cấp :attribute."),
        ("integer", ":attribute phải là số nguyên."),
        ("between", ":attribute phải từ :min đến :max sao."),
    ])
    .validate()
    .await?;
    if listing.status == "hidden" {
        return Err(not_found());
    }
    let (student, owner) = (user.id, listing.user_id);
    let talked = db::query!("SELECT id FROM conversations WHERE student_id = {student} AND landlord_id = {owner}")
        .scalar::<i64>()
        .await?;
    if talked.is_none() {
        return Err(message(403, "Bạn cần nhắn tin với chủ nhà trước khi đánh giá."));
    }

    let rating = |key: &str| data.get(key).and_then(to_int);
    let review = sql::query(format!(
        "INSERT INTO reviews (listing_id, student_id, listing_rating, landlord_rating, comment, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, {NOW}, {NOW}) ON CONFLICT DO NOTHING RETURNING id"
    ))?
    .bind(id)
    .bind(student)
    .bind(rating("listing_rating"))
    .bind(rating("landlord_rating"))
    .bind(data.get("comment").and_then(Value::as_str).map(str::to_owned))
    .scalar::<i64>()
    .await?
    .ok_or_else(|| invalid("listing_id", "Bạn đã đánh giá tin này rồi."))?;

    let row = sql::query(format!("{} WHERE r.id = $1", select()))?
        .bind(review)
        .select_as::<Review>()
        .await?
        .into_iter()
        .next();
    Ok((
        StatusCode::CREATED,
        Json(json!({ "data": row.as_ref().map(Review::resource) })),
    ))
}
