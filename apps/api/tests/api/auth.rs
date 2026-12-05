use crate::common::{landlord, student};
use laravel::testing::prelude::*;

#[laravel::test]
async fn register_then_login_then_logout(app: Application) {
    let form = json!({
        "name": "An", "email": "New@Email.com", "password": "password1",
        "password_confirmation": "password1", "role": "student",
    });
    app.post("/api/register")
        .json(&form)
        .await
        .assert_created()
        .assert_json_path("data.user.email", "new@email.com")
        .assert_json_path("data.user.role", "student")
        .assert_json_missing_path("data.user.password");
    app.post("/api/register")
        .json(&form)
        .await
        .assert_status(422)
        .assert_json_path("errors.email.0", "Email đã được sử dụng.");

    let login = app
        .post("/api/login")
        .json(json!({ "email": "NEW@email.com", "password": "password1" }))
        .await
        .assert_ok()
        .json();
    let token = login["data"]["token"].as_str().unwrap().to_owned();
    app.get("/api/me")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.name", "An");
    app.post("/api/logout").token(&token).await.assert_ok();
    app.get("/api/me").token(&token).await.assert_status(401);
}

#[laravel::test]
async fn errors_are_vietnamese_json(app: Application) {
    app.get("/api/nope")
        .await
        .assert_status(404)
        .assert_exact_json(json!({ "message": "Không tìm thấy dữ liệu." }));
    app.get("/api/me")
        .await
        .assert_status(401)
        .assert_exact_json(json!({ "message": "Bạn chưa đăng nhập." }))
        .assert_header("x-frame-options", "DENY");
    app.get("/api/me").token("1|bad").await.assert_status(401);
    app.post("/api/register")
        .json(json!({}))
        .await
        .assert_status(422)
        .assert_json_path("message", "Trường Họ tên là bắt buộc. (and 3 more errors)");
    app.post("/api/login")
        .json(json!({ "email": "student@email.com", "password": "sai" }))
        .await
        .assert_status(422)
        .assert_json_path("errors.email.0", "Email hoặc mật khẩu không đúng.");
}

#[laravel::test]
async fn login_is_limited_per_ip(app: Application) {
    for _ in 0..10 {
        app.post("/api/login")
            .with_ip([203, 0, 113, 7])
            .json(json!({}))
            .await
            .assert_status(422);
    }
    app.post("/api/login")
        .with_ip([203, 0, 113, 7])
        .json(json!({}))
        .await
        .assert_status(429)
        .assert_json_path("message", "Bạn đã gửi quá nhiều yêu cầu. Vui lòng thử lại sau.");
    app.post("/api/login")
        .with_ip([203, 0, 113, 8])
        .json(json!({}))
        .await
        .assert_status(422);
}

#[laravel::test]
async fn profiles_update_only_what_is_sent(app: Application) {
    let me = student(0).await;
    app.put("/api/profile")
        .token(&me.token)
        .json(json!({ "budget_min": "1000", "budget_max": "9000000", "smoking": "1", "bio": " hi " }))
        .await
        .assert_ok()
        .assert_json_path("data.budget_min", 1000)
        .assert_json_path("data.smoking", true)
        .assert_json_path("data.bio", "hi");
    app.put("/api/profile")
        .token(&me.token)
        .json(json!({ "budget_max": 1 }))
        .await
        .assert_status(422)
        .assert_json_path(
            "errors.budget_max.0",
            "Ngân sách tối đa phải lớn hơn hoặc bằng ngân sách tối thiểu.",
        );
    app.put("/api/profile")
        .token(&me.token)
        .json(json!({ "role": "landlord", "email": "x@y.z" }))
        .await
        .assert_ok()
        .assert_json_path("data.role", "student");
}

#[laravel::test]
async fn public_profiles_hide_contacts(app: Application) {
    let (student, landlord) = (student(0).await, landlord(0).await);
    app.get(format!("/api/users/{}", student.id))
        .await
        .assert_ok()
        .assert_json_missing_path("data.email")
        .assert_json_missing_path("data.phone");
    app.get(format!("/api/users/{}", landlord.id))
        .await
        .assert_status(404)
        .assert_json_path("message", "Chỉ sinh viên mới có hồ sơ công khai.");
}

#[laravel::test]
async fn reference_lists_filter_by_city(app: Application) {
    app.get("/api/cities").await.assert_ok().assert_json_count_at("data", 3);
    app.get("/api/wards?city_id=1")
        .await
        .assert_ok()
        .assert_json_path("data.0.city.id", 1);
    app.get("/api/schools?city_id=abc")
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get("/api/health")
        .await
        .assert_ok()
        .assert_json_path("database", "ok");
}
