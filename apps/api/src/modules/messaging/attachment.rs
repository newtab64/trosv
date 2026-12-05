use hmac::{Hmac, KeyInit, Mac};
use laravel::db;
use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::storage;
use sha2::Sha256;

use crate::shared::errors::{forbidden, not_found};
use crate::shared::validation::Errors;

#[laravel::input]
#[validate(anyone)]
pub(super) struct FileForm {
    pub(crate) file: Option<UploadedFile>,
}

/// The framework's sniffing misses Word files whose zip entries come in another order.
async fn is_docx(file: &UploadedFile) -> laravel::Result<bool> {
    let bytes = file.bytes().await?;
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|window| window == needle);
    Ok(bytes.starts_with(b"PK\x03\x04") && has(b"[Content_Types].xml") && has(b"word/"))
}

/// The last path segment without control characters, as PHP's `basename` + filter.
pub(super) fn safe_name(raw: &str) -> String {
    let base = raw.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let name: String = base
        .chars()
        .filter(|c| !matches!(c, '\0'..='\u{1f}' | '\u{7f}'))
        .collect();
    if name.is_empty() || name == "0" {
        "attachment".to_owned()
    } else {
        name
    }
}

const PLAIN: &[&str] = &["pdf", "jpg", "jpeg", "png"];

pub(super) async fn check(file: &UploadedFile, errors: &mut Errors) -> laravel::Result<()> {
    let extension = file.extension().unwrap_or_default();
    if extension != "docx" && !PLAIN.contains(&extension) && !is_docx(file).await? {
        errors.add("file", "Tệp phải là pdf, jpg, png hoặc docx.");
    }
    if file.size() > 5120 * 1024 {
        errors.add("file", "Tệp tối đa 5 MB.");
    }
    Ok(())
}

/// Saves a checked file and returns its path.
pub(super) async fn store(file: &UploadedFile, conversation: i64) -> laravel::Result<String> {
    // Anything sniffed as a plain zip got this far only by being a Word file.
    let extension = file.extension().filter(|found| PLAIN.contains(found)).unwrap_or("docx");
    let name = format!("{}.{extension}", laravel::str::uuid());
    file.store_as(format!("attachments/{conversation}"), name)
        .disk("local")
        .await
}

#[expect(clippy::expect_used, reason = "HMAC takes keys of any length")]
/// PHP signs with the raw `APP_KEY` text, `base64:` prefix included.
fn mac(payload: &str) -> Hmac<Sha256> {
    let key = laravel::config().app.key.as_deref().unwrap_or_default().to_owned();
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC takes keys of any length");
    mac.update(payload.as_bytes());
    mac
}

fn sign(payload: &str) -> String {
    mac(payload)
        .finalize()
        .into_bytes()
        .into_iter()
        .flat_map(|byte| [byte >> 4, byte & 0xf])
        .filter_map(|digit| char::from_digit(digit.into(), 16))
        .collect()
}

/// Constant-time comparison with a hex signature.
fn verify(payload: &str, signature: &str) -> bool {
    let bytes: Option<Vec<u8>> = signature
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    bytes.is_some_and(|bytes| mac(payload).verify_slice(&bytes).is_ok())
}

/// PHP's relative `temporarySignedRoute`, valid for an hour.
pub(super) fn attachment_url(id: i64) -> String {
    let payload = format!(
        "/attachments/{id}?expires={}",
        laravel::now().timestamp().as_second().saturating_add(3600)
    );
    format!("{payload}&signature={}", sign(&payload))
}

pub(crate) async fn attachment(Params(id): Params<i64>, request: Request) -> laravel::Result<Response> {
    let query = request.uri().query().unwrap_or_default();
    let unsigned: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.starts_with("signature="))
        .collect();
    let signature = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("signature="))
        .unwrap_or_default();
    let expires = unsigned
        .iter()
        .find_map(|pair| pair.strip_prefix("expires="))
        .and_then(|value| value.parse::<i64>().ok());
    let payload = format!("{}?{}", request.path(), unsigned.join("&"));
    if !verify(&payload, signature) || expires.is_none_or(|expires| expires < laravel::now().timestamp().as_second()) {
        return Err(forbidden());
    }

    let row = db::query!(
        "SELECT attachment_path, COALESCE(attachment_name, '') FROM messages
         WHERE id = {id} AND deleted_at IS NULL AND attachment_path IS NOT NULL"
    )
    .select_as::<(String, String)>()
    .await?;
    let (path, name) = row.into_iter().next().ok_or_else(not_found)?;
    let disk = storage::disk("local")?;
    if !disk.exists(&path).await? {
        return Err(not_found());
    }
    Ok(disk.response(&path)?.name(safe_name(&name)).into_response())
}

#[cfg(test)]
mod tests {
    use super::safe_name;

    #[test]
    fn attachment_names_cannot_carry_paths_or_headers() {
        assert_eq!(safe_name("../../etc/pa\r\nsswd"), "passwd");
        assert_eq!(safe_name("hợp đồng.pdf"), "hợp đồng.pdf");
        assert_eq!(safe_name(""), "attachment");
    }
}
