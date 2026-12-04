use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{Conversation, UNSENT, publish};
use crate::modules::auth::User;
use crate::shared::errors::{message as status_message, not_found};
use crate::shared::sql::{self, NOW, iso};
use crate::shared::{files, input};

#[derive(db::FromRow)]
pub(super) struct Message {
    sender_id: i64,
    pub(crate) conversation_id: i64,
    unsent: bool,
    expired: bool,
    created_at: Option<String>,
}

/// A message of a conversation the user takes part in.
pub(super) async fn message(id: i64, user: &User) -> laravel::Result<(Message, Conversation)> {
    let found = find_message(id).await?;
    let conversation = Conversation::of(found.conversation_id, user).await?;
    Ok((found, conversation))
}

pub(super) async fn find_message(id: i64) -> laravel::Result<Message> {
    sql::query(format!(
        "SELECT sender_id, conversation_id, deleted_at IS NOT NULL AS unsent,
                COALESCE(created_at < {NOW} - interval '60 minutes', false) AS expired, {} AS created_at
         FROM messages WHERE id = $1",
        iso("created_at")
    ))?
    .bind(id)
    .select_as::<Message>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(not_found)
}

pub(crate) async fn destroy(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let (found, conversation) = message(id, &user).await?;
    let done = || Ok(Json(json!({ "data": null })));
    let event = |removed: bool, deleted_for: &[i64], last: Option<Value>| {
        json!({
            "conversation_id": conversation.id,
            "message_id": id,
            "sender_id": found.sender_id,
            "removed": removed,
            "deleted_for": deleted_for,
            "conversation": { "id": conversation.id, "last_message": last },
        })
    };

    if input::all(&request)?.get("scope").and_then(Value::as_str) == Some("unsent") {
        if found.sender_id != user.id {
            return Err(status_message(403, "Chỉ người gửi mới thu hồi được tin nhắn."));
        }
        if found.unsent {
            return done(); // idempotent
        }
        if found.expired {
            return Err(status_message(422, "Đã quá thời gian cho phép thu hồi tin nhắn."));
        }
        // The CTE reads the path before the update clears it; a racing second call updates no row.
        let unsent = sql::query(format!(
            "WITH old AS (SELECT id, attachment_path FROM messages WHERE id = $1 AND deleted_at IS NULL FOR UPDATE)
             UPDATE messages m SET deleted_at = {NOW}, deleted_for_user_ids = NULL, attachment_path = NULL,
                    updated_at = {NOW}
             FROM old WHERE m.id = old.id
             RETURNING COALESCE(old.attachment_path, '') AS path, NOT EXISTS (
                SELECT 1 FROM messages n WHERE n.conversation_id = m.conversation_id AND n.id > m.id) AS newest"
        ))?
        .bind(id)
        .select_as::<(String, bool)>()
        .await?;
        if let Some((path, newest)) = unsent.into_iter().next() {
            // The preview in the chat list changes only if this was its last message.
            let last = newest.then(|| json!({ "body": UNSENT, "created_at": found.created_at }));
            if !path.is_empty() {
                files::remove("local", &path).await;
            }
            publish(&conversation.channels(), "message.deleted", event(true, &[], last)).await;
        }
        return done();
    }

    let hidden = sql::query(format!(
        "UPDATE messages SET deleted_for_user_ids = COALESCE(deleted_for_user_ids, '[]'::jsonb) || to_jsonb($2::bigint),
                updated_at = {NOW}
         WHERE id = $1 AND (deleted_for_user_ids IS NULL OR NOT deleted_for_user_ids @> to_jsonb($2::bigint))
         RETURNING id"
    ))?
    .bind(id)
    .bind(user.id)
    .scalar::<i64>()
    .await?;
    if hidden.is_some() {
        publish(
            &conversation.channels(),
            "message.deleted",
            event(false, &[user.id], None),
        )
        .await;
    }
    done()
}
