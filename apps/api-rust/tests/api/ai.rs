use crate::common::{landlord, student};
use laravel::http::client;
use laravel::testing::prelude::*;

#[laravel::test]
async fn chat_answers_and_hides_outages(app: Application) {
    let me = student(0).await;
    let ask = |body: &str| {
        app.post("/api/ai/chat")
            .token(&me.token)
            .json(json!({ "message": body }))
    };
    let http = client::fake().with("ai.test/chat", json!({ "reply": "chào" }));
    ask("hi")
        .await
        .assert_ok()
        .assert_exact_json(json!({ "data": { "reply": "chào" } }));
    drop(http);

    for answer in [client::response().status(500), client::response().json(json!({}))] {
        let _http = client::fake().with("ai.test/*", answer);
        ask("hi")
            .await
            .assert_status(503)
            .assert_exact_json(json!({ "message": "Dịch vụ AI tạm thời không khả dụng." }));
    }
    let _http = client::fake().with("ai.test/*", client::failed_connection());
    ask("hi").await.assert_status(503);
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
        "ai.test/areas",
        json!({ "results": [{ "ward_id": 99999, "reason": "bịa" }, { "ward_id": ward, "reason": "gần" }] }),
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
    let http = client::fake().with("ai.test/description", json!({ "description": "Đẹp" }));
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
