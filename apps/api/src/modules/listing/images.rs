use laravel::db;
use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::storage;
use serde_json::{Value, json};

use super::find;
use crate::modules::auth::{LANDLORD, User};
use crate::shared::errors::{Failure, not_found};
use crate::shared::validation::Errors;
use crate::shared::{files, input};

const MAX_IMAGES: i64 = 5;

pub(super) async fn list(listing: i64) -> laravel::Result<Vec<Value>> {
    let rows = db::query!("SELECT id, path FROM listing_images WHERE listing_id = {listing} ORDER BY id")
        .select_as::<(i64, String)>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, path)| json!({ "id": id, "url": files::public_url(&path) }))
        .collect())
}

#[laravel::input]
#[validate(anyone)]
struct ImageForm {
    #[serde(default)]
    images: Vec<UploadedFile>,
}

async fn uploads(request: &Request) -> laravel::Result<Vec<UploadedFile>> {
    let mut errors = Errors::default();
    let form = input::files::<ImageForm>(request).await?;
    let files = form.map(|form| form.images).unwrap_or_default();
    if files.is_empty() {
        match input::all(request)?.get("images") {
            Some(Value::Array(items)) if !items.is_empty() => {
                for index in 0..items.len() {
                    errors.add(&format!("images.{index}"), "Trường Ảnh phải là ảnh.");
                    errors.add(
                        &format!("images.{index}"),
                        "Trường Ảnh phải là tệp loại: jpg, jpeg, png, webp.",
                    );
                }
            }
            Some(Value::String(_)) => errors.add("images", "Ảnh phải là một mảng."),
            _ => errors.add("images", "Cần cung cấp Ảnh."),
        }
    }
    for (index, file) in files.iter().enumerate() {
        let field = format!("images.{index}");
        let extension = file.extension().unwrap_or_default();
        if !["jpg", "jpeg", "png", "gif", "bmp", "webp"].contains(&extension) {
            errors.add(&field, "Trường Ảnh phải là ảnh.");
        }
        if !["jpg", "jpeg", "png", "webp"].contains(&extension) {
            errors.add(&field, "Trường Ảnh phải là tệp loại: jpg, jpeg, png, webp.");
        }
        if file.size() > 5120 * 1024 {
            errors.add(&field, "Trường Ảnh không được vượt quá 5120 kilobyte.");
        }
    }
    errors.into_result()?;
    Ok(files)
}

pub(crate) async fn upload_images(
    Params(id): Params<i64>,
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let listing = find(id).await?;
    user.require(LANDLORD)?;
    let files = uploads(&request).await?;
    listing.owned_by(&user)?;

    let mut stored: Vec<String> = Vec::new();
    let saved = db::transaction(async |_tx| {
        // Locks the listing so parallel uploads cannot pass the limit together.
        db::query!("SELECT id FROM listings WHERE id = {id} FOR UPDATE")
            .select()
            .await?;
        let existing = db::query!("SELECT count(*) FROM listing_images WHERE listing_id = {id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        if existing.saturating_add(i64::try_from(files.len()).unwrap_or(i64::MAX)) > MAX_IMAGES {
            return Err(Failure::Invalid(json!({
                "message": "Tin đăng chỉ có tối đa 5 ảnh.",
                "errors": { "images": [format!("Tin đăng chỉ có tối đa 5 ảnh (hiện có {existing}).")] },
            }))
            .into());
        }
        for file in &files {
            let path = format!(
                "listings/{}.{}",
                laravel::str::uuid(),
                file.extension().unwrap_or("jpg")
            );
            storage::disk("public")?.put(&path, file.bytes().await?).await?;
            stored.push(path.clone());
            db::query!("INSERT INTO listing_images (listing_id, path) VALUES ({id}, {path})")
                .insert()
                .await?;
        }
        Ok(())
    })
    .await;
    if let Err(error) = saved {
        for path in &stored {
            files::remove("public", path).await;
        }
        return Err(error);
    }
    Ok(Json(json!({ "data": list(id).await? })))
}

pub(crate) async fn delete_image(
    Params((id, image)): Params<(i64, i64)>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Json<Value>> {
    let listing = find(id).await?;
    let (path, image_of) = db::query!("SELECT path, listing_id FROM listing_images WHERE id = {image}")
        .select_as::<(String, i64)>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(not_found)?;
    user.require(LANDLORD)?;
    listing.owned_by(&user)?;
    if image_of != id {
        return Err(not_found());
    }
    db::query!("DELETE FROM listing_images WHERE id = {image}")
        .delete()
        .await?;
    files::remove("public", &path).await;
    Ok(Json(json!({ "data": null })))
}
