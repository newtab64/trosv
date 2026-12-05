use crate::common::{Person, landlord, room_of, student};
use laravel::broadcast;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;

struct Chat {
    student: Person,
    landlord: Person,
    outsider: Person,
    id: i64,
    url: String,
}

/// A fresh chat about a room: two automatic messages, nothing else.
async fn chat(app: &Application) -> Chat {
    laravel::db::query!("DELETE FROM conversations").delete().await.unwrap();
    let (student, landlord, outsider) = (student(0).await, landlord(0).await, student(1).await);
    let room = room_of(&landlord).await;
    let body = app
        .post("/api/conversations")
        .token(&student.token)
        .json(json!({ "listing_id": room }))
        .await
        .assert_created()
        .json();
    let id = body["data"]["id"].as_i64().unwrap();
    Chat {
        student,
        landlord,
        outsider,
        id,
        url: format!("/api/conversations/{id}/messages"),
    }
}

async fn say(app: &Application, chat: &Chat, body: &str) -> i64 {
    let sent = app
        .post(&chat.url)
        .token(&chat.student.token)
        .json(json!({ "body": body }))
        .await;
    sent.assert_created().json()["data"]["id"].as_i64().unwrap()
}

#[laravel::test]
async fn one_chat_per_pair_with_one_room_link(app: Application) {
    let chat = chat(&app).await;
    let room = room_of(&chat.landlord).await;
    app.post("/api/conversations")
        .token(&chat.student.token)
        .json(json!({ "listing_id": room }))
        .await
        .assert_ok()
        .assert_json_path("data.id", chat.id);
    app.get(&chat.url)
        .token(&chat.student.token)
        .await
        .assert_json_count_at("data", 2)
        .assert_json_path("data.1.body", format!("/rooms/{room}"));
    app.get("/api/conversations")
        .token(&chat.landlord.token)
        .await
        .assert_json_path("data.0.unread_count", 2)
        .assert_json_path("data.0.other_user.id", chat.student.id)
        .assert_json_path("data.0.listing.id", room)
        .assert_json_path("data.0.last_message.body", format!("/rooms/{room}"));
    app.post("/api/conversations")
        .token(&chat.landlord.token)
        .json(json!({ "listing_id": room }))
        .await
        .assert_status(403);
}

#[laravel::test]
async fn students_write_to_students_only(app: Application) {
    let (a, b, owner) = (student(0).await, student(1).await, landlord(0).await);
    laravel::db::query!("DELETE FROM conversations").delete().await.unwrap();
    let url = |id: i64| format!("/api/users/{id}/message");
    app.post(url(b.id)).token(&a.token).await.assert_created();
    app.post(url(a.id)).token(&b.token).await.assert_ok(); // the same chat
    for id in [a.id, owner.id] {
        app.post(url(id))
            .token(&a.token)
            .await
            .assert_status(404)
            .assert_json_path("message", "Chỉ có thể nhắn tin cho sinh viên khác.");
    }
}

#[laravel::test]
async fn outsiders_see_nothing(app: Application) {
    let chat = chat(&app).await;
    let message = say(&app, &chat, "riêng tư").await;
    let token = &chat.outsider.token;
    app.get(&chat.url).token(token).await.assert_status(404);
    app.post(&chat.url)
        .token(token)
        .json(json!({ "body": "x" }))
        .await
        .assert_status(404);
    app.post(format!("/api/conversations/{}/read", chat.id))
        .token(token)
        .await
        .assert_status(404);
    app.delete(format!("/api/messages/{message}"))
        .token(token)
        .await
        .assert_status(404);
    app.put(format!("/api/messages/{message}/reactions"))
        .token(token)
        .json(json!({ "emoji": "👍" }))
        .await
        .assert_status(404);
}

#[laravel::test]
async fn sending_stores_broadcasts_and_marks_read(app: Application) {
    let chat = chat(&app).await;
    let sent = broadcast::fake();
    let id = say(&app, &chat, " xin chào ").await;
    let records = sent.broadcast_named("message.sent");
    assert!(!records.is_empty());
    assert_eq!(records[0].payload["message"]["id"], id);
    assert_eq!(records[0].payload["message"]["body"], "xin chào");
    assert!(records[0].payload["message"].get("is_mine").is_none());
    let mut channels: Vec<String> = records.iter().flat_map(|record| record.channels.clone()).collect();
    channels.sort();
    assert_eq!(channels.len(), 3);
    assert!(channels.contains(&format!("private-conversation.{}", chat.id)));

    app.get(format!("{}?after_id={}", chat.url, id - 1))
        .token(&chat.landlord.token)
        .await
        .assert_json_count_at("data", 1)
        .assert_json(json!({ "data": [{ "id": id, "is_mine": false, "seen_at": null, "reactions": {} }] }));
    app.post(format!("/api/conversations/{}/read", chat.id))
        .token(&chat.landlord.token)
        .await
        .assert_ok();
    app.get("/api/conversations")
        .token(&chat.landlord.token)
        .await
        .assert_json_path("data.0.unread_count", 0);
    app.get(format!("{}?after_id={}", chat.url, id - 1))
        .token(&chat.student.token)
        .await
        .assert_json_path_where("data.0.seen_at", |seen: String| seen.ends_with(".000000Z"));
    assert!(!sent.broadcast_named("message.seen").is_empty());

    for (body, message) in [
        (json!({}), "Nội dung tin nhắn là bắt buộc."),
        (
            json!({ "body": "x".repeat(1001) }),
            "Nội dung tin nhắn tối đa 1000 ký tự.",
        ),
    ] {
        app.post(&chat.url)
            .token(&chat.student.token)
            .json(body)
            .await
            .assert_status(422)
            .assert_json_path("errors.body.0", message);
    }
}

#[laravel::test]
async fn attachments_open_only_with_their_signed_link(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let chat = chat(&app).await;
    let send = |file: Attachment| app.post(&chat.url).token(&chat.student.token).attach("file", file);

    send(Attachment::from_data(b"hello".to_vec(), "a.pdf"))
        .await
        .assert_status(422)
        .assert_json_path("errors.file.0", "Tệp phải là pdf, jpg, png hoặc docx.");
    let mut big = b"%PDF-1.4\n".to_vec();
    big.resize(5 * 1024 * 1024 + 1024, b' ');
    big.extend_from_slice(b"\n%%EOF");
    send(Attachment::from_data(big, "lon.pdf"))
        .await
        .assert_status(422)
        .assert_invalid(&["file"]);
    let word = [b"PK\x03\x04".as_slice(), b"[Content_Types].xml word/document.xml"].concat();
    send(Attachment::from_data(word, "a.docx")).await.assert_created();

    let body = send(Attachment::from_data(b"%PDF-1.4\n%%EOF".to_vec(), "don.pdf"))
        .await
        .assert_created()
        .assert_json_path("data.body", "")
        .assert_json_path("data.attachment_name", "don.pdf")
        .json();
    let link = body["data"]["attachment_url"].as_str().unwrap().to_owned();
    app.get(&link)
        .await
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_header_contains("content-security-policy", "default-src 'none'");
    for bad in [
        format!("{link}0"),
        link.replace("expires=1", "expires=2"),
        link.split('?').next().unwrap().to_owned(),
    ] {
        app.get(bad).await.assert_status(403);
    }

    // Unsending removes the file, and its link dies with it.
    let path = laravel::db::query!("SELECT attachment_path FROM messages ORDER BY id DESC LIMIT 1")
        .scalar::<String>()
        .await?
        .unwrap();
    disk.assert_exists(&path).await;
    app.delete(format!("/api/messages/{}", body["data"]["id"]))
        .token(&chat.student.token)
        .json(json!({ "scope": "unsent" }))
        .await
        .assert_ok();
    disk.assert_missing(&path).await;
    app.get(&link).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn unsending_and_hiding(app: Application) {
    let chat = chat(&app).await;
    let id = say(&app, &chat, "lỡ tay").await;
    let url = format!("/api/messages/{id}");
    let sent = broadcast::fake();

    app.delete(&url)
        .token(&chat.landlord.token)
        .json(json!({ "scope": "unsent" }))
        .await
        .assert_status(403)
        .assert_json_path("message", "Chỉ người gửi mới thu hồi được tin nhắn.");
    app.delete(&url).token(&chat.landlord.token).await.assert_ok();
    app.get(&chat.url)
        .token(&chat.landlord.token)
        .await
        .assert_json_count_at("data", 2);
    app.get(&chat.url)
        .token(&chat.student.token)
        .await
        .assert_json_count_at("data", 3);
    assert_eq!(
        sent.broadcast_named("message.deleted")[0].payload["deleted_for"],
        json!([chat.landlord.id])
    );

    app.delete(format!("{url}?scope=unsent"))
        .token(&chat.student.token)
        .await
        .assert_ok();
    app.get(&chat.url)
        .token(&chat.student.token)
        .await
        .assert_json(json!({ "data": [{}, {}, { "is_unsent": true, "body": null }] }));
    app.get("/api/conversations")
        .token(&chat.student.token)
        .await
        .assert_json_path("data.0.last_message.body", "Tin nhắn đã được thu hồi");

    let late = say(&app, &chat, "muộn").await;
    laravel::db::query!("UPDATE messages SET created_at = created_at - interval '61 minutes' WHERE id = {late}")
        .update()
        .await
        .unwrap();
    app.delete(format!("/api/messages/{late}?scope=unsent"))
        .token(&chat.student.token)
        .await
        .assert_status(422)
        .assert_json_path("message", "Đã quá thời gian cho phép thu hồi tin nhắn.");
}

#[laravel::test]
async fn reactions_keep_who_reacted(app: Application) {
    let chat = chat(&app).await;
    let id = say(&app, &chat, "vui").await;
    let url = format!("/api/messages/{id}/reactions");
    let (me, them) = (chat.student.id.to_string(), chat.landlord.id.to_string());

    app.put(&url)
        .token(&chat.student.token)
        .json(json!({ "emoji": "x" }))
        .await
        .assert_status(422);
    app.put(&url)
        .token(&chat.student.token)
        .json(json!({ "emoji": "👍" }))
        .await
        .assert_ok();
    app.put(&url)
        .token(&chat.landlord.token)
        .json(json!({ "emoji": "😂" }))
        .await
        .assert_ok();
    let all = app.get(&chat.url).token(&chat.student.token).await.json();
    assert_eq!(
        all["data"][2]["reactions"],
        json!({ me.as_str(): "👍", them.as_str(): "😂" })
    );

    // The same emoji again takes it back.
    app.put(&url)
        .token(&chat.student.token)
        .json(json!({ "emoji": "👍" }))
        .await
        .assert_ok();
    let left = app.delete(&url).token(&chat.landlord.token).await.assert_ok().json();
    assert_eq!(left["data"]["reactions"], json!({}));
}

#[laravel::test]
async fn channels_admit_only_their_people(app: Application) {
    let chat = chat(&app).await;
    let join = |token: &str, channel: String| {
        app.post("/broadcasting/auth")
            .token(token)
            .json(json!({ "socket_id": "1234.5678", "channel_name": channel }))
    };
    let room = format!("private-conversation.{}", chat.id);
    join(&chat.outsider.token, room.clone()).await.assert_status(403);
    join(&chat.outsider.token, "private-conversation.99999".into())
        .await
        .assert_status(403);
    join(
        &chat.student.token,
        format!("private-App.Models.User.{}", chat.landlord.id),
    )
    .await
    .assert_status(403);
    app.post("/broadcasting/auth")
        .json(json!({ "socket_id": "1234.5678", "channel_name": room }))
        .await
        .assert_status(401);
}

#[laravel::test]
async fn unsending_succeeds_even_if_the_file_cannot_be_removed(app: Application) {
    let chat = chat(&app).await;
    let id = say(&app, &chat, "tệp").await;
    // The disk refuses a path outside its folder.
    laravel::db::query!("UPDATE messages SET attachment_path = '../outside.pdf' WHERE id = {id}")
        .update()
        .await
        .unwrap();
    let sent = broadcast::fake();
    app.delete(format!("/api/messages/{id}?scope=unsent"))
        .token(&chat.student.token)
        .await
        .assert_ok();
    assert!(!sent.broadcast_named("message.deleted").is_empty());
}

#[laravel::test]
async fn unsending_changes_the_preview_only_for_the_last_message(app: Application) {
    let chat = chat(&app).await;
    let sent_ids = [say(&app, &chat, "một").await, say(&app, &chat, "hai").await];
    let sent = broadcast::fake();
    for id in sent_ids {
        app.delete(format!("/api/messages/{id}?scope=unsent"))
            .token(&chat.student.token)
            .await
            .assert_ok();
    }
    let previews: Vec<_> = sent
        .broadcast_named("message.deleted")
        .iter()
        .map(|event| event.payload["conversation"]["last_message"]["body"].clone())
        .collect();
    assert_eq!(previews.iter().filter(|body| body.is_null()).count(), 3);
    assert_eq!(
        previews
            .iter()
            .filter(|body| *body == "Tin nhắn đã được thu hồi")
            .count(),
        3
    );
}

#[laravel::test]
async fn reopening_a_chat_counts_what_is_unread(app: Application) {
    let chat = chat(&app).await;
    app.post(&chat.url)
        .token(&chat.landlord.token)
        .json(json!({ "body": "còn phòng" }))
        .await
        .assert_created();
    let room = room_of(&chat.landlord).await;
    app.post("/api/conversations")
        .token(&chat.student.token)
        .json(json!({ "listing_id": room }))
        .await
        .assert_ok()
        .assert_json_path("data.unread_count", 1);
}

#[laravel::test]
async fn sending_moves_the_chat_to_the_top(app: Application) {
    let chat = chat(&app).await;
    let id = chat.id;
    laravel::db::query!("UPDATE conversations SET updated_at = '2020-01-01' WHERE id = {id}")
        .update()
        .await
        .unwrap();
    say(&app, &chat, "mới").await;
    let moved = laravel::db::query!("SELECT updated_at > '2021-01-01' FROM conversations WHERE id = {id}")
        .scalar::<bool>()
        .await
        .unwrap();
    assert_eq!(moved, Some(true));
}

#[laravel::test]
async fn chats_start_only_about_open_rooms(app: Application) {
    laravel::db::query!("DELETE FROM conversations").delete().await.unwrap();
    let (me, owner) = (student(0).await, landlord(0).await);
    let room = room_of(&owner).await;
    let start = |listing: i64| {
        app.post("/api/conversations")
            .token(&me.token)
            .json(json!({ "listing_id": listing }))
    };
    start(99_999).await.assert_status(422).assert_invalid(&["listing_id"]);
    laravel::db::query!("UPDATE listings SET status = 'hidden' WHERE id = {room}")
        .update()
        .await
        .unwrap();
    start(room).await.assert_status(404);
    app.assert_database_count("conversations", 0).await;
}

#[laravel::test]
async fn guests_are_turned_away(app: Application) {
    let chat = chat(&app).await;
    let message = format!("/api/messages/{}", chat.id);
    for request in [
        app.get("/api/conversations"),
        app.post("/api/conversations"),
        app.get(&chat.url),
        app.post(&chat.url),
        app.post(format!("/api/conversations/{}/read", chat.id)),
        app.delete(&message),
        app.put(format!("{message}/reactions")),
        app.post(format!("/api/users/{}/message", chat.outsider.id)),
    ] {
        request.await.assert_status(401);
    }
}

#[laravel::test]
async fn reading_marks_only_what_the_other_side_sent(app: Application) {
    let chat = chat(&app).await;
    let theirs = say(&app, &chat, "của sinh viên").await;
    let mine = app
        .post(&chat.url)
        .token(&chat.landlord.token)
        .json(json!({ "body": "của chủ nhà" }))
        .await
        .assert_created()
        .json()["data"]["id"]
        .as_i64()
        .unwrap();
    for _ in 0..2 {
        app.post(format!("/api/conversations/{}/read", chat.id))
            .token(&chat.landlord.token)
            .await
            .assert_ok();
    }
    let seen = |id: i64| async move {
        laravel::db::query!("SELECT seen_at IS NOT NULL FROM messages WHERE id = {id}")
            .scalar::<bool>()
            .await
            .unwrap()
    };
    assert_eq!(seen(theirs).await, Some(true));
    assert_eq!(seen(mine).await, Some(false));

    // A message taken back is not waiting to be read.
    app.delete(format!("/api/messages/{mine}?scope=unsent"))
        .token(&chat.landlord.token)
        .await
        .assert_ok();
    app.get("/api/conversations")
        .token(&chat.student.token)
        .await
        .assert_json_path("data.0.unread_count", 0);
}

#[laravel::test]
async fn history_shows_the_latest_500_oldest_first(app: Application) {
    let chat = chat(&app).await;
    let (id, sender) = (chat.id, chat.landlord.id);
    laravel::db::query!(
        "INSERT INTO messages (conversation_id, sender_id, body, created_at, updated_at)
         SELECT {id}, {sender}, 'tin ' || n, now(), now() FROM generate_series(1, 501) n"
    )
    .insert()
    .await
    .unwrap();
    let body = app.get(&chat.url).token(&chat.student.token).await.assert_ok().json();
    let ids: Vec<i64> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_i64().unwrap())
        .collect();
    let last = laravel::db::query!("SELECT max(id) FROM messages")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(ids.len(), 500);
    assert_eq!(ids.last().copied(), last);
    assert!(ids.is_sorted());
    app.get(format!("{}?after_id=abc", chat.url))
        .token(&chat.student.token)
        .await
        .assert_status(422)
        .assert_invalid(&["after_id"]);
}

#[laravel::test]
async fn sending_is_limited_per_person_across_chats(app: Application) {
    let chat = chat(&app).await;
    for n in 0..30 {
        say(&app, &chat, &format!("tin {n}")).await;
    }
    let other = app
        .post(format!("/api/users/{}/message", chat.outsider.id))
        .token(&chat.student.token)
        .await
        .json();
    app.post(format!("/api/conversations/{}/messages", other["data"]["id"]))
        .token(&chat.student.token)
        .json(json!({ "body": "tin 31" }))
        .await
        .assert_status(429);
}
