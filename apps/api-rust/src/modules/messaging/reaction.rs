use laravel::prelude::*;
use serde_json::{Value, json};

use super::unsend::{find_message, message};
use super::{Conversation, publish};
use crate::modules::auth::User;
use crate::shared::errors::not_found;
use crate::shared::input;
use crate::shared::sql::{self, NOW};
use crate::shared::validation::{
    Rule::{In, Required, Str},
    Validator,
};

const EMOJI: &[&str] = &["👍", "❤️", "😂", "😮", "😢", "😠"];

/// Sets, changes or toggles one person's reaction in a single statement.
async fn react(id: i64, user: &User, conversation: &Conversation, emoji: Option<&str>) -> laravel::Result<Json<Value>> {
    let reactions = sql::one(
        sql::query(format!(
            "UPDATE messages SET updated_at = {NOW}, reactions = COALESCE(NULLIF(
                CASE WHEN $3::text IS NULL OR old.r ->> $2 = $3 THEN old.r - $2
                     ELSE old.r || jsonb_build_object($2, $3) END, '{{}}'::jsonb), '[]'::jsonb)
             FROM (SELECT id, COALESCE(NULLIF(reactions, '[]'::jsonb), '{{}}'::jsonb) AS r
                   FROM messages WHERE id = $1 FOR UPDATE) old
             WHERE messages.id = old.id RETURNING messages.reactions"
        ))?
        .bind(id)
        .bind(user.id.to_string())
        .bind(emoji.map(str::to_owned)),
    )
    .await?
    .ok_or_else(not_found)?;
    publish(
        &conversation.channels()[..1],
        "message.reacted",
        json!({ "conversation_id": conversation.id, "message_id": id, "user_id": user.id, "reactions": reactions }),
    )
    .await;
    Ok(Json(json!({ "data": { "reactions": reactions } })))
}

pub(crate) async fn set_reaction(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let found = find_message(id).await?;
    let input = input::all(&request)?;
    Validator::new(&input, vec![("emoji", vec![Required, Str, In(EMOJI)])])
        .messages(&[
            ("emoji.required", "Emoji là bắt buộc."),
            ("emoji.in", "Emoji không nằm trong bộ cho phép."),
        ])
        .validate()
        .await?;
    let conversation = Conversation::of(found.conversation_id, &user).await?;
    react(id, &user, &conversation, input.get("emoji").and_then(Value::as_str)).await
}

pub(crate) async fn remove_reaction(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Json<Value>> {
    let (_, conversation) = message(id, &user).await?;
    react(id, &user, &conversation, None).await
}
