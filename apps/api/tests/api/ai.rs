use crate::common::{landlord, student};
use laravel::http::client;
use laravel::testing::prelude::*;

const GEMINI: &str = "generativelanguage.googleapis.com/*";

/// Gemini's reply envelope around the JSON text the model wrote.
fn gemini(answer: &serde_json::Value) -> serde_json::Value {
    json!({ "candidates": [{ "content": { "parts": [{ "text": answer.to_string() }] } }] })
}

#[laravel::test]
async fn chat_uses_gemini_and_falls_back_locally(app: Application) {
    let me = student(0).await;
    let ask = |body: &str| {
        app.post("/api/ai/chat")
            .token(&me.token)
            .json(json!({ "message": body }))
    };
    let http = client::fake().with(GEMINI, gemini(&json!({ "reply": "chào" })));
    ask("hi")
        .await
        .assert_ok()
        .assert_exact_json(json!({ "data": { "reply": "chào" } }));
    http.assert_sent(|request| request.has_header("x-goog-api-key", "test-key"));
    drop(http);

    // Every model failing, or answering nonsense, still gets the local keyword answer.
    for answer in [
        client::response().status(500),
        client::response().json(json!({})),
        client::response().json(gemini(&json!({ "reply": " " }))),
    ] {
        let _http = client::fake().with(GEMINI, answer);
        ask("Tiền cọc bao nhiêu?")
            .await
            .assert_ok()
            .assert_json_path_where("data.reply", |reply: String| {
                reply.starts_with("Thông thường tiền cọc") && reply.ends_with("không thay thế tư vấn pháp lý.")
            });
    }
    let _http = client::fake().with(GEMINI, client::failed_connection());
    ask("hi").await.assert_ok();
    app.post("/api/ai/chat")
        .token(&me.token)
        .json(json!({}))
        .await
        .assert_status(422)
        .assert_json_path("errors.message.0", "Tin nhắn là bắt buộc.");
}

#[laravel::test]
async fn ai_is_limited_per_person(app: Application) {
    let (me, other) = (student(0).await, student(1).await);
    for _ in 0..10 {
        app.post("/api/ai/chat")
            .token(&me.token)
            .json(json!({}))
            .await
            .assert_status(422);
    }
    app.post("/api/ai/chat")
        .token(&me.token)
        .json(json!({}))
        .await
        .assert_status(429);
    app.post("/api/ai/chat")
        .token(&other.token)
        .json(json!({}))
        .await
        .assert_status(422);
}

#[laravel::test]
async fn roles_are_enforced(app: Application) {
    let (student, owner) = (student(0).await, landlord(0).await);
    app.post("/api/ai/description")
        .token(&student.token)
        .await
        .assert_status(403);
    for path in ["roommates", "price-advice", "area-suggestions"] {
        app.post(format!("/api/ai/{path}"))
            .token(&owner.token)
            .json(json!({}))
            .await
            .assert_status(403);
    }
}

#[laravel::test]
async fn area_suggestions_use_our_own_numbers(app: Application) {
    let me = student(0).await;
    let ward = laravel::db::query!("SELECT min(ward_id) FROM listings WHERE status = 'available'")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    let _http = client::fake().with(
        GEMINI,
        gemini(&json!({ "results": [{ "ward_id": 99999, "reason": "bịa" }, { "ward_id": ward, "reason": "gần" }] })),
    );
    laravel::db::query!("UPDATE users SET school_id = NULL")
        .update()
        .await
        .unwrap();
    app.post("/api/ai/area-suggestions")
        .token(&me.token)
        .json(json!({ "budget_min": 0, "budget_max": 100_000_000 }))
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json(
            json!({ "data": [{ "ward_id": ward, "reason": "gần", "stats": { "distance_to_school_km": null } }] }),
        );
}

#[laravel::test]
async fn description_and_roommates(app: Application) {
    let (student, owner) = (student(0).await, landlord(0).await);
    let http = client::fake().with(GEMINI, gemini(&json!({ "description": "Đẹp" })));
    app.post("/api/ai/description")
        .token(&owner.token)
        .json(json!({ "ward_id": 1, "amenity_ids": [1, 2] }))
        .await
        .assert_ok()
        .assert_json_path("data.description", "Đẹp");
    http.assert_sent_count(1);
    let id = student.id;
    laravel::db::query!("UPDATE users SET looking_for_roommate = false WHERE id = {id}")
        .update()
        .await
        .unwrap();
    app.post("/api/ai/roommates")
        .token(&student.token)
        .await
        .assert_status(422)
        .assert_json_path("errors.profile.0", "Hãy hoàn thiện hồ sơ và bật tìm bạn cùng phòng.");
}

#[laravel::test]
async fn roommates_rank_by_shared_interests_and_keep_contacts_private(app: Application) {
    let me = student(0).await;
    // Seeded: student 0 likes music, gym and reading; the 7th student likes the same.
    let twin = laravel::db::query!("SELECT id FROM users WHERE role = 'student' ORDER BY id OFFSET 6 LIMIT 1")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    let rich = student(2).await.id;
    laravel::db::query!("UPDATE users SET budget_min = 8000000, budget_max = 9000000 WHERE id = {rich}")
        .update()
        .await
        .unwrap();
    let http = client::fake().with(
        GEMINI,
        gemini(&json!({ "results": [
            { "id": twin, "reason": "Cùng thích âm nhạc." },
            { "id": 99999, "reason": "bịa" },
            { "id": rich, "reason": "ngoài ngân sách" },
        ] })),
    );
    let body = app.post("/api/ai/roommates").token(&me.token).await.assert_ok().json();
    let rows = body["data"].as_array().unwrap();
    assert!(!rows.is_empty() && rows.len() <= 5);
    assert_eq!(rows[0]["user_id"], twin);
    assert_eq!(rows[0]["reason"], "Cùng thích âm nhạc.");
    assert_eq!(rows[0]["interests_shared"], json!(["music", "gym", "reading"]));
    let shared: Vec<usize> = rows
        .iter()
        .map(|row| row["interests_shared"].as_array().unwrap().len())
        .collect();
    assert!(shared.is_sorted_by(|a, b| a >= b), "{shared:?}");
    for row in rows {
        assert!(row["user_id"] != rich && row["user_id"] != 99999);
        assert!(row.get("phone").is_none() && row.get("email").is_none());
    }
    // Names, emails and phone numbers never leave for the model.
    let people = laravel::db::query!("SELECT string_agg(name || '|' || email || '|' || phone, '|') FROM users")
        .scalar::<String>()
        .await
        .unwrap()
        .unwrap();
    http.assert_sent(|request| {
        let sent = String::from_utf8_lossy(request.body());
        people.split('|').all(|private| !sent.contains(private))
    });
}

#[laravel::test]
async fn price_advice_needs_three_look_alikes_and_widens_to_the_city(app: Application) {
    let me = student(0).await;
    let _http = client::fake().with(GEMINI, client::response().status(500));
    let advise = || {
        app.post("/api/ai/price-advice")
            .token(&me.token)
            .json(json!({ "listing_id": 2 }))
    };
    // Seeded room 2 is alone in its ward; three rooms of a similar size are elsewhere in its city.
    let max = laravel::db::query!("SELECT max(price) FROM listings WHERE id IN (3, 4, 7)")
        .scalar::<i32>()
        .await
        .unwrap();
    advise()
        .await
        .assert_ok()
        .assert_json(json!({ "data": { "stats": { "scope": "city", "count": 3, "max": max } } }));

    laravel::db::query!("UPDATE listings SET ward_id = 2 WHERE id IN (3, 4, 7)")
        .update()
        .await
        .unwrap();
    advise()
        .await
        .assert_json(json!({ "data": { "stats": { "scope": "ward", "count": 3 } } }));

    laravel::db::query!("UPDATE listings SET status = 'hidden' WHERE id = 7")
        .update()
        .await
        .unwrap();
    advise()
        .await
        .assert_status(422)
        .assert_json_path("message", "Chưa đủ tin tương tự để so sánh giá.");
}

#[laravel::test]
async fn area_suggestions_stay_in_the_school_city_and_need_a_budget(app: Application) {
    let me = student(0).await;
    // Other cities first: only the first few valid answers are kept.
    let every_ward: Vec<serde_json::Value> = (1..=60)
        .rev()
        .map(|id| json!({ "ward_id": id, "reason": "x" }))
        .collect();
    let _http = client::fake().with(GEMINI, gemini(&json!({ "results": every_ward })));
    let id = me.id;
    laravel::db::query!("UPDATE users SET school_id = 1 WHERE id = {id}")
        .update()
        .await
        .unwrap();
    laravel::db::query!("UPDATE listings SET status = 'rented' WHERE id = 1")
        .update()
        .await
        .unwrap();
    let body = app
        .post("/api/ai/area-suggestions")
        .token(&me.token)
        .json(json!({ "budget_min": 0, "budget_max": 100_000_000 }))
        .await
        .assert_ok()
        .json();
    assert_ne!(body["data"].as_array().unwrap().len(), 0);
    for row in body["data"].as_array().unwrap() {
        let ward = row["ward_id"].as_i64().unwrap();
        let fits = laravel::db::query!(
            "SELECT bool_or(l.status = 'available' AND w.city_id = (SELECT city_id FROM schools WHERE id = 1))
             FROM wards w JOIN listings l ON l.ward_id = w.id WHERE w.id = {ward}"
        )
        .scalar::<bool>()
        .await
        .unwrap();
        assert_eq!(fits, Some(true), "ward {ward}");
    }

    laravel::db::query!("UPDATE users SET budget_min = NULL, budget_max = NULL WHERE id = {id}")
        .update()
        .await
        .unwrap();
    app.post("/api/ai/area-suggestions")
        .token(&me.token)
        .await
        .assert_status(422)
        .assert_invalid(&["budget_min"]);
}

#[laravel::test]
async fn chat_history_is_bounded_before_anything_is_sent(app: Application) {
    let me = student(0).await;
    let http = client::fake().with(GEMINI, gemini(&json!({ "reply": "ok" })));
    let turn = json!({ "role": "user", "content": "hỏi" });
    for (history, field) in [
        (
            json!([{ "role": "user", "content": "A".repeat(2001) }]),
            "history.0.content",
        ),
        (json!(vec![turn; 11]), "history"),
        (json!([{ "role": "system", "content": "x" }]), "history.0.role"),
    ] {
        app.post("/api/ai/chat")
            .token(&me.token)
            .json(json!({ "message": "hi", "history": history }))
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
    http.assert_sent_count(0);
}
