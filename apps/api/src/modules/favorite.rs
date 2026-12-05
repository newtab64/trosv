use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::modules::auth::{STUDENT, User};
use crate::modules::listing::Search;
use crate::shared::errors::not_found;
use crate::shared::input;
use crate::shared::paginate::Page;
use crate::shared::sql::{self, Bind, NOW};

pub(crate) async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Json<Value>> {
    user.require(STUDENT)?;
    let page = Page::from_query(&input::query(&request)).await?;
    Search {
        binds: vec![Bind::Int(user.id)],
        distance: None,
        joins: "JOIN favorites fav ON fav.listing_id = l.id AND fav.user_id = $1",
        filter: "l.status <> 'hidden'".to_owned(), // a hidden listing would only open a 404 page
        order: "fav.created_at DESC NULLS FIRST, fav.listing_id DESC".to_owned(),
    }
    .page(&page)
    .await
}

pub(crate) async fn attach(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Json<Value>> {
    user.require(STUDENT)?;
    let added = sql::query(format!(
        "INSERT INTO favorites (user_id, listing_id, created_at, updated_at)
         SELECT $1, id, {NOW}, {NOW} FROM listings WHERE id = $2 AND status <> 'hidden'
         ON CONFLICT (user_id, listing_id) DO UPDATE SET user_id = excluded.user_id RETURNING listing_id"
    ))?
    .bind(user.id)
    .bind(id)
    .scalar::<i64>()
    .await?;
    added.ok_or_else(not_found)?;
    Ok(Json(json!({ "data": { "is_favorited": true } })))
}

pub(crate) async fn detach(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Json<Value>> {
    user.require(STUDENT)?;
    db::query!("SELECT id FROM listings WHERE id = {id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(not_found)?;
    let user_id = user.id;
    db::query!("DELETE FROM favorites WHERE user_id = {user_id} AND listing_id = {id}")
        .delete()
        .await?;
    Ok(Json(json!({ "data": { "is_favorited": false } })))
}
