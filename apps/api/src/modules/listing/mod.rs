mod detail;
mod images;
mod manage;
mod reviews;
mod search;
mod summary;

use laravel::db;

use crate::modules::auth::User;
use crate::shared::errors::{forbidden, not_found};
use crate::shared::sql::{self, iso};

pub(crate) use detail::show;
pub(crate) use images::{delete_image, upload_images};
pub(crate) use manage::{destroy, mine, store, update};
pub(crate) use reviews::{reviews, store_review};
pub(crate) use search::index;
pub(crate) use summary::Search;

const TYPES: &[&str] = &["room", "apartment", "house"];

#[derive(db::FromRow)]
struct Found {
    id: i64,
    user_id: i64,
    ward_id: i64,
    status: String,
    description: Option<String>,
    created_at: Option<String>,
}

async fn find(id: i64) -> laravel::Result<Found> {
    sql::query(format!(
        "SELECT id, user_id, ward_id, status, description, {} AS created_at FROM listings WHERE id = $1",
        iso("created_at")
    ))?
    .bind(id)
    .select_as::<Found>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(not_found)
}

impl Found {
    /// Hidden listings exist only for their owner.
    fn visible_to(self, user: Option<&User>) -> laravel::Result<Self> {
        if self.status == "hidden" && user.is_none_or(|user| user.id != self.user_id) {
            return Err(not_found());
        }
        Ok(self)
    }

    fn owned_by(&self, user: &User) -> laravel::Result<()> {
        if self.user_id == user.id {
            Ok(())
        } else {
            Err(forbidden())
        }
    }
}
