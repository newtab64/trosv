use laravel::db::{self, seeder};
use laravel::storage;

/// The PHP seeders' demo data (accounts, 22 rooms and their photos). Runs on every demo boot.
#[seeder(default)]
pub async fn database() -> laravel::Result<()> {
    if db::query!("SELECT id FROM cities LIMIT 1")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Ok(());
    }
    // Photos first: if this stops halfway, the next run starts over.
    let disk = storage::disk("public")?;
    let mut photos = tokio::fs::read_dir("database/seeders/images/listings").await?;
    while let Some(photo) = photos.next_entry().await? {
        let path = format!("listings/{}", photo.file_name().to_string_lossy());
        disk.put(&path, tokio::fs::read(photo.path()).await?).await?;
    }
    db::transaction(async |tx| {
        tx.query(include_str!("demo.sql")).unprepared().await?;
        Ok(())
    })
    .await
}
