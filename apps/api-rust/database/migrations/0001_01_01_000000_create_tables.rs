use laravel::db::{self, AnyTransaction};

/// The final schema of the PHP API's 28 migrations.
pub(crate) async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    db::query!(tx, "CREATE EXTENSION IF NOT EXISTS pg_trgm").statement().await?;
    tx.query(include_str!("../schema.sql")).unprepared().await?;
    Ok(())
}
