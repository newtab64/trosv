use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::message::{announce, insert};
use super::{Conversation, NOT_HIDDEN, UNSENT};
use crate::modules::auth::{STUDENT, User, avatar_key};
use crate::shared::errors::{forbidden, message as status_message, not_found};
use crate::shared::sql::{self, NOW, iso};
use crate::shared::validation::{
    Rule::{Exists, Int, Required},
    Validator, to_int,
};
use crate::shared::{files, input};

#[derive(db::FromRow)]
struct Row {
    id: i64,
    listing_id: Option<i64>,
    listing_title: Option<String>,
    listing_cover: Option<String>,
    other_id: i64,
    other_name: String,
    other_avatar: Option<String>,
    other_role: String,
    last_sender_id: Option<i64>,
    last_body: Option<String>,
    last_unsent: bool,
    last_created_at: Option<String>,
    unread_count: i64,
}

impl Row {
    fn resource(&self) -> Value {
        json!({
            "id": self.id,
            "listing": self.listing_id.map(|id| json!({
                "id": id,
                "title": self.listing_title,
                "cover_image": self.listing_cover.as_deref().map(files::public_url),
            })),
            "other_user": {
                "id": self.other_id,
                "name": self.other_name,
                "avatar": avatar_key(self.other_id, self.other_avatar.as_deref()),
                "role": self.other_role,
            },
            "last_message": self.last_sender_id.map(|sender| json!({
                "sender_id": sender,
                "body": if self.last_unsent { Some(UNSENT) } else { self.last_body.as_deref() },
                "created_at": self.last_created_at,
            })),
            "unread_count": self.unread_count,
        })
    }
}

/// The user's conversations, newest first, or just one of them.
async fn conversations(user: &User, only: Option<i64>) -> laravel::Result<Vec<Value>> {
    let rows = sql::query(format!(
        "SELECT c.id, l.id AS listing_id, l.title AS listing_title,
                (SELECT i.path FROM listing_images i WHERE i.listing_id = l.id ORDER BY i.id LIMIT 1) AS listing_cover,
                o.id AS other_id, o.name AS other_name, o.avatar AS other_avatar, o.role AS other_role,
                last.sender_id AS last_sender_id, last.body AS last_body,
                last.deleted_at IS NOT NULL AS last_unsent, {} AS last_created_at,
                (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id AND m.sender_id <> $1
                    AND m.read_at IS NULL AND m.deleted_at IS NULL) AS unread_count
         FROM conversations c
         JOIN users o ON o.id = CASE WHEN c.student_id = $1 THEN c.landlord_id ELSE c.student_id END
         LEFT JOIN listings l ON l.id = c.listing_id
         LEFT JOIN LATERAL (SELECT m.* FROM messages m WHERE m.conversation_id = c.id AND {NOT_HIDDEN}
                            ORDER BY m.id DESC LIMIT 1) last ON true
         WHERE (c.student_id = $1 OR c.landlord_id = $1) AND ($2::bigint IS NULL OR c.id = $2)
         ORDER BY c.updated_at DESC",
        iso("last.created_at")
    ))?
    .bind(user.id)
    .bind(only)
    .select_as::<Row>()
    .await?;
    Ok(rows.iter().map(Row::resource).collect())
}

pub(crate) async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "data": conversations(&user, None).await? })))
}

async fn between(me: i64, other: i64) -> laravel::Result<Option<Conversation>> {
    Ok(db::query!(
        "SELECT id, listing_id, student_id, landlord_id FROM conversations
         WHERE LEAST(student_id, landlord_id) = LEAST({me}::bigint, {other}::bigint)
           AND GREATEST(student_id, landlord_id) = GREATEST({me}::bigint, {other}::bigint)"
    )
    .select_as::<Conversation>()
    .await?
    .into_iter()
    .next())
}

/// One conversation per pair of people, whichever of them started it.
async fn find_or_create(me: i64, other: i64, listing: Option<i64>) -> laravel::Result<(Conversation, bool)> {
    let mut created = false;
    let mut found = between(me, other).await?;
    if found.is_none() {
        // A parallel request may win this insert; both then read the same row.
        created = sql::query(format!(
            "INSERT INTO conversations (student_id, landlord_id, listing_id, created_at, updated_at)
             VALUES ($1, $2, $3, {NOW}, {NOW}) ON CONFLICT DO NOTHING RETURNING id"
        ))?
        .bind(me)
        .bind(other)
        .bind(listing)
        .scalar::<i64>()
        .await?
        .is_some();
        found = between(me, other).await?;
    }
    let found = found.ok_or_else(not_found)?;
    if listing.is_some() && found.listing_id != listing {
        sql::query(format!(
            "UPDATE conversations SET listing_id = $2, updated_at = {NOW} WHERE id = $1"
        ))?
        .bind(found.id)
        .bind(listing)
        .update()
        .await?;
    }
    Ok((found, created))
}

/// Introduces the chat with the room's link, but not again within 15 minutes.
async fn greet(conversation: &Conversation, user: &User, listing: i64) -> laravel::Result<()> {
    let link = format!("/rooms/{listing}");
    let id = conversation.id;
    let sent = db::transaction(async |_tx| {
        // Locks the conversation so a double click cannot greet twice.
        db::query!("SELECT id FROM conversations WHERE id = {id} FOR UPDATE")
            .select()
            .await?;
        let recent = sql::query(format!(
            "SELECT id FROM messages WHERE conversation_id = $1 AND sender_id = $2 AND body = $3
               AND created_at >= {NOW} - interval '15 minutes' LIMIT 1"
        ))?
        .bind(id)
        .bind(user.id)
        .bind(link.clone())
        .scalar::<i64>()
        .await?;
        let mut sent = Vec::new();
        if recent.is_none() {
            for body in ["Chào bạn, mình quan tâm đến phòng trọ này:", &link] {
                sent.push(insert(conversation, user, body, None, None).await?);
            }
        }
        Ok(sent)
    })
    .await?;
    for message in sent {
        announce(conversation, user, message).await?;
    }
    Ok(())
}

async fn respond(user: &User, id: i64, created: bool) -> laravel::Result<(StatusCode, Json<Value>)> {
    let row = conversations(user, Some(id)).await?.into_iter().next();
    Ok((
        if created { StatusCode::CREATED } else { StatusCode::OK },
        Json(json!({ "data": row })),
    ))
}

pub(crate) async fn store(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.require(STUDENT)?;
    let input = input::all(&request)?;
    Validator::new(&input, vec![("listing_id", vec![Required, Int, Exists("listings")])])
        .messages(&[
            ("listing_id.required", ":attribute là bắt buộc."),
            ("listing_id.exists", ":attribute không tồn tại."),
        ])
        .validate()
        .await?;
    let listing = input.get("listing_id").and_then(to_int).unwrap_or(0);
    let owner = db::query!("SELECT user_id FROM listings WHERE id = {listing} AND status <> 'hidden'")
        .scalar::<i64>()
        .await?
        .ok_or_else(not_found)?;
    if owner == user.id {
        return Err(forbidden());
    }
    let (conversation, created) = find_or_create(user.id, owner, Some(listing)).await?;

    greet(&conversation, &user, listing).await?;
    respond(&user, conversation.id, created).await
}

pub(crate) async fn store_direct(
    Params(target): Params<i64>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let target = User::find_or_fail(target).await?;
    user.require(STUDENT)?;
    if !target.is_student() || target.id == user.id {
        return Err(status_message(404, "Chỉ có thể nhắn tin cho sinh viên khác."));
    }
    let (conversation, created) = find_or_create(user.id, target.id, None).await?;
    respond(&user, conversation.id, created).await
}
