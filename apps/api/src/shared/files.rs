use laravel::storage;

/// The address of a file on the public disk.
pub(crate) fn public_url(path: &str) -> String {
    format!("{}/storage/{path}", laravel::config().app.url.trim_end_matches('/'))
}

/// Best effort: the row is already changed, so a leftover file only costs disk space.
pub(crate) async fn remove(disk: &str, path: &str) {
    let removed = match storage::disk(disk) {
        Ok(disk) => disk.delete(path).await,
        Err(error) => Err(error),
    };
    if let Err(error) = removed {
        tracing::warn!(%error, path, "stored file was not removed");
    }
}
