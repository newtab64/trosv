use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::attachment::{self, FileForm, attachment_url, safe_name};
use super::{Conversation, NOT_HIDDEN, publish};
use crate::modules::auth::User;
use crate::shared::errors::not_found;
use crate::shared::sql::{self, NOW, iso};
use crate::shared::validation::{
    Errors,
    Rule::{Int, Max, Min, Nullable, Required, Str},
    Validator, to_int,
};
use crate::shared::{files, input};

#[derive(db::FromRow)]
struct Row {
    id: i64,
    sender_id: i64,
    unsent: bool,
    body: Option<String>,
    seen_at: Option<String>,
    reactions: Value,
    attachment_name: Option<String>,
    has_attachment: bool,
    created_at: Option<String>,
}

fn select() -> String {
    format!(
        "SELECT m.id, m.sender_id, m.deleted_at IS NOT NULL AS unsent, m.body, {} AS seen_at,
                COALESCE(NULLIF(m.reactions, '[]'::jsonb), '{{}}'::jsonb) AS reactions,
                m.attachment_name, COALESCE(m.attachment_path <> '', false) AS has_attachment, {} AS created_at
         FROM messages m",
        iso("m.seen_at"),
        iso("m.created_at")
    )
}

impl Row {
    /// The attachment link is signed on every read because it expires.
    fn resource(&self, viewer: &User) -> Value {
        let sent = !self.unsent;
        json!({
            "id": self.id,
            "sender_id": self.sender_id,
            "is_mine": self.sender_id == viewer.id,
            "is_unsent": self.unsent,
            "body": self.body.as_ref().filter(|_| sent),
            "seen_at": self.seen_at,
            "reactions": self.reactions,
            "attachment_name": self.attachment_name.as_ref().filter(|_| sent),
            "attachment_url": (sent && self.has_attachment).then(|| attachment_url(self.id)),
            "created_at": self.created_at,
        })
    }
}

pub(crate) async fn messages(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let conversation = Conversation::find(id).await?;
    let input = input::all(&request)?;
    Validator::new(&input, vec![("after_id", vec![Nullable, Int, Min(0.0)])])
        .messages(&[
            ("after_id.integer", ":attribute phải là số nguyên."),
            ("after_id.min", ":attribute phải lớn hơn hoặc bằng 0."),
        ])
        .validate()
        .await?;
    conversation.open_to(&user)?;
    let after = input.get("after_id").and_then(to_int);
    let order = if after.is_some() { "" } else { "DESC" };
    let filter = format!(
        "m.conversation_id = $2 AND ($3::bigint IS NULL OR m.id > $3) AND {NOT_HIDDEN} ORDER BY m.id {order} LIMIT 500"
    );
    let mut rows = sql::query(format!("{} WHERE {filter}", select()))?
        .bind(user.id)
        .bind(id)
        .bind(after)
        .select_as::<Row>()
        .await?;
    if after.is_none() {
        rows.reverse();
    }
    Ok(Json(
        json!({ "data": rows.iter().map(|row| row.resource(&user)).collect::<Vec<_>>() }),
    ))
}

pub(super) async fn insert(
    conversation: &Conversation,
    user: &User,
    body: &str,
    path: Option<String>,
    name: Option<String>,
) -> laravel::Result<i64> {
    // One statement, so a stored message always moves its conversation to the top.
    sql::query(format!(
        "WITH touched AS (UPDATE conversations SET updated_at = {NOW} WHERE id = $1)
         INSERT INTO messages (conversation_id, sender_id, body, attachment_path, attachment_name, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, {NOW}, {NOW}) RETURNING id"
    ))?
    .bind(conversation.id)
    .bind(user.id)
    .bind(body.to_owned())
    .bind(path)
    .bind(name)
    .scalar::<i64>()
    .await?
    .ok_or_else(not_found)
}

/// Broadcasts a stored message and returns its resource.
pub(super) async fn announce(conversation: &Conversation, user: &User, id: i64) -> laravel::Result<Value> {
    let row = sql::query(format!("{} WHERE m.id = $1", select()))?
        .bind(id)
        .select_as::<Row>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(not_found)?
        .resource(user);
    let mut sent = row.clone();
    if let Some(sent) = sent.as_object_mut() {
        sent.shift_remove("is_mine");
    }
    let payload = json!({
        "conversation_id": conversation.id,
        "conversation": {
            "id": conversation.id,
            "last_message": {
                "sender_id": row.get("sender_id"),
                "body": row.get("body"),
                "attachment_name": row.get("attachment_name"),
                "created_at": row.get("created_at"),
            },
        },
        "message": sent,
    });
    publish(&conversation.channels(), "message.sent", payload).await;
    Ok(row)
}

pub(crate) async fn send(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let conversation = Conversation::find(id).await?;
    let input = input::all(&request)?;
    let file = input::files::<FileForm>(&request).await?.and_then(|form| form.file);
    let presence = if file.is_some() { Nullable } else { Required };
    let mut errors: Errors = Validator::new(&input, vec![("body", vec![presence, Str, Max(1000.0)])])
        .messages(&[
            ("body.required", "Nội dung tin nhắn là bắt buộc."),
            ("body.max", "Nội dung tin nhắn tối đa 1000 ký tự."),
        ])
        .errors()
        .await?;
    if let Some(file) = &file {
        attachment::check(file, &mut errors).await?;
    }
    errors.into_result()?;
    let conversation = conversation.open_to(&user)?;

    let (path, name) = match &file {
        Some(file) => (
            Some(attachment::store(file, id).await?),
            Some(safe_name(file.client_name())),
        ),
        None => (None, None),
    };
    let body = input.get("body").and_then(Value::as_str).unwrap_or_default();
    let message = match insert(&conversation, &user, body, path.clone(), name).await {
        Ok(message) => message,
        Err(error) => {
            if let Some(path) = path {
                files::remove("local", &path).await;
            }
            return Err(error);
        }
    };
    let row = announce(&conversation, &user, message).await?;
    Ok((StatusCode::CREATED, Json(json!({ "data": row }))))
}

pub(crate) async fn mark_read(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Json<Value>> {
    let conversation = Conversation::of(id, &user).await?;
    let seen_at = crate::shared::php::iso(laravel::now().timestamp());
    sql::query(format!(
        "UPDATE messages SET read_at = {NOW}, seen_at = {NOW}, updated_at = {NOW}
         WHERE conversation_id = $1 AND sender_id <> $2 AND read_at IS NULL"
    ))?
    .bind(id)
    .bind(user.id)
    .update()
    .await?;
    publish(
        &[
            format!("conversation.{}", conversation.id),
            format!("App.Models.User.{}", user.id),
        ],
        "message.seen",
        json!({ "conversation_id": id, "reader_id": user.id, "seen_at": seen_at }),
    )
    .await;
    Ok(Json(json!({ "data": null })))
}
