mod attachment;
mod conversation;
mod message;
mod reaction;
mod unsend;

use laravel::broadcast::{self, Channels};
use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

use crate::modules::auth::User;
use crate::shared::errors::not_found;
use crate::shared::sql::{self, NOW};

pub(crate) use attachment::attachment;
pub(crate) use conversation::{index, store, store_direct};
pub(crate) use message::{mark_read, messages, send};
pub(crate) use reaction::{remove_reaction, set_reaction};
pub(crate) use unsend::destroy;

const UNSENT: &str = "Tin nhắn đã được thu hồi";

/// Hidden with "delete for me". `$1` is the viewer.
const NOT_HIDDEN: &str = "(m.deleted_for_user_ids IS NULL OR NOT m.deleted_for_user_ids @> to_jsonb($1::bigint))";

#[derive(db::FromRow)]
struct Conversation {
    id: i64,
    listing_id: Option<i64>,
    student_id: i64,
    landlord_id: i64,
}

impl Conversation {
    async fn of(id: i64, user: &User) -> laravel::Result<Self> {
        Self::find(id).await?.open_to(user)
    }

    async fn find(id: i64) -> laravel::Result<Self> {
        db::query!("SELECT id, listing_id, student_id, landlord_id FROM conversations WHERE id = {id}")
            .select_as::<Self>()
            .await?
            .into_iter()
            .next()
            .ok_or_else(not_found)
    }

    /// Outsiders get a 404 so conversation ids cannot be probed.
    fn open_to(self, user: &User) -> laravel::Result<Self> {
        if self.student_id == user.id || self.landlord_id == user.id {
            Ok(self)
        } else {
            Err(not_found())
        }
    }

    async fn touch(&self) -> laravel::Result<()> {
        sql::query(format!("UPDATE conversations SET updated_at = {NOW} WHERE id = $1"))?
            .bind(self.id)
            .update()
            .await?;
        Ok(())
    }

    fn channels(&self) -> [String; 3] {
        [
            format!("conversation.{}", self.id),
            format!("App.Models.User.{}", self.student_id),
            format!("App.Models.User.{}", self.landlord_id),
        ]
    }
}

/// The message is already stored, so a broadcast failure must not fail the request.
async fn publish(channels: &[String], event: &str, payload: Value) {
    for channel in channels {
        if let Err(error) = broadcast::private(channel).send_now(event, payload.clone()).await {
            tracing::warn!(%error, event, "broadcast failed");
        }
    }
}

pub(crate) fn channels(channel: &mut Channels) {
    channel.private(
        "conversation.{conversationId}",
        async |Params(id): Params<i64>, user: Authenticated<User>| match Conversation::of(id, &user).await {
            Ok(_) => Ok(true),
            Err(error) if error.status() == StatusCode::NOT_FOUND => Ok(false),
            Err(error) => Err(error),
        },
    );
    channel.private(
        "App.Models.User.{id}",
        async |Params(id): Params<i64>, user: Authenticated<User>| user.id == id,
    );
}
