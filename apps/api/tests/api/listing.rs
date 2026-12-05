use crate::common::{landlord, new_listing, room_of, student};
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn search_filters_sorts_and_pages(app: Application) {
    app.get("/api/listings?per_page=5&page=2")
        .await
        .assert_ok()
        .assert_json_count_at("data", 5)
        .assert_json(json!({ "meta": { "current_page": 2, "per_page": 5, "total": 22, "last_page": 5 } }));

    let prices = app.get("/api/listings?sort=price_asc&per_page=50").await.json();
    let prices: Vec<i64> = prices["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["price"].as_i64().unwrap())
        .collect();
    assert!(prices.is_sorted());

    for query in [
        "sort=distance&school_id=1",
        "max_km=5&school_id=1",
        "sort=distance&school_id=1&max_km=5",
    ] {
        app.get(format!("/api/listings?{query}")).await.assert_ok();
    }
    app.get("/api/listings?amenity_ids[]=1&amenity_ids[]=2&type=room&q=100%25_")
        .await
        .assert_ok();
    app.get("/api/listings?city_id=1&price_min=1&price_max=99999999&sort=rating")
        .await
        .assert_ok()
        .assert_json_path("data.0.ward.city.id", 1);
}

#[laravel::test]
async fn search_rejects_bad_filters(app: Application) {
    for (query, field, message) in [
        (
            "max_km=3",
            "school_id",
            "Cần cung cấp school_id khi dùng max_km hoặc sort=distance.",
        ),
        (
            "price_min=5&price_max=1",
            "price_max",
            "Giá tối đa phải lớn hơn hoặc bằng giá tối thiểu.",
        ),
        ("type=zzz", "type", "Loại tin không hợp lệ."),
        ("ward_id=9999", "ward_id", "Quận không tồn tại."),
    ] {
        app.get(format!("/api/listings?{query}"))
            .await
            .assert_status(422)
            .assert_json_path(&format!("errors.{field}.0"), message);
    }
}

#[laravel::test]
async fn details_show_the_phone_only_to_members(app: Application) {
    let (owner, student) = (landlord(0).await, student(0).await);
    let room = room_of(&owner).await;
    let url = format!("/api/listings/{room}");
    app.get(&url)
        .await
        .assert_ok()
        .assert_json_path("data.landlord.phone", json!(null))
        .assert_json_path("data.can_review", false)
        .assert_json_structure(json!({ "data": [
            "id", "title", "type", "price", "area_m2", "address", "latitude", "longitude", "status",
            { "ward": ["id", "name", "city"] }, "cover_image", "avg_rating", "reviews_count", "distance_km",
            "is_favorited", "description", "created_at", "images", "amenities",
            { "landlord": ["id", "name", "avatar", "phone"] },
            { "ratings": ["listing_avg", "landlord_avg", "area_avg"] }, "my_conversation_id", "can_review",
        ] }));
    app.get(&url)
        .token(&student.token)
        .await
        .assert_json_path_where("data.landlord.phone", |phone: String| !phone.is_empty());
}

#[laravel::test]
async fn landlords_manage_their_own_rooms(app: Application) {
    let (owner, other, student) = (landlord(0).await, landlord(1).await, student(0).await);
    app.post("/api/listings").json(new_listing()).await.assert_status(401);
    app.post("/api/listings")
        .token(&student.token)
        .json(new_listing())
        .await
        .assert_status(403);

    let created = app.post("/api/listings").token(&owner.token).json(new_listing()).await;
    let created = created
        .assert_created()
        .assert_json(
            json!({ "data": { "price": 2_500_000, "area_m2": 25.3, "latitude": 10.776_912_3, "longitude": 106.7,
            "status": "available", "ward": { "id": 1 }, "avg_rating": null, "description": null } }),
        )
        .assert_json_path_where("data.ward.city.name", |city: String| !city.is_empty())
        .assert_json_count_at("data.amenities", 2)
        .json();
    let id = created["data"]["id"].as_i64().unwrap();
    let url = format!("/api/listings/{id}");

    app.put(&url)
        .token(&other.token)
        .json(json!({ "title": "Chiếm phòng" }))
        .await
        .assert_status(403);
    // Every field in one update, each with a distinct value: catches swapped columns.
    let change = json!({
        "title": "Tên khác hẳn", "type": "house", "price": 3_210_000, "area_m2": 44.4, "address": "Số 9 khác",
        "latitude": 11.5, "longitude": 105.5, "ward_id": 2, "description": "Mô tả khác", "status": "rented",
        "amenity_ids": [3],
    });
    app.put(&url)
        .token(&owner.token)
        .json(&change)
        .await
        .assert_ok()
        .assert_json(json!({ "data": {
        "title": "Tên khác hẳn", "type": "house", "price": 3_210_000, "area_m2": 44.4, "address": "Số 9 khác",
        "latitude": 11.5, "longitude": 105.5, "ward": { "id": 2 }, "description": "Mô tả khác", "status": "rented",
        "amenities": [{ "id": 3 }],
    } }));
    // A partial update keeps the rest; a null description clears it.
    app.put(&url)
        .token(&owner.token)
        .json(json!({ "description": null, "status": "hidden" }))
        .await
        .assert_ok()
        .assert_json(json!({ "data": { "title": "Tên khác hẳn", "description": null, "amenities": [{ "id": 3 }] } }));

    app.get(&url).await.assert_status(404);
    app.get(&url).token(&student.token).await.assert_status(404);
    app.get(&url).token(&owner.token).await.assert_ok();
    app.put(format!("/api/favorites/{id}"))
        .token(&student.token)
        .await
        .assert_status(404);
    app.get("/api/my/listings?status=hidden")
        .token(&owner.token)
        .await
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", id);

    app.delete(&url).token(&other.token).await.assert_status(403);
    app.delete(&url).token(&owner.token).await.assert_ok();
    app.assert_database_missing("listings", json!({ "id": id })).await;
}

#[laravel::test]
async fn photos_are_checked_limited_and_removed(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let (owner, other) = (landlord(0).await, landlord(1).await);
    let created = app
        .post("/api/listings")
        .token(&owner.token)
        .json(new_listing())
        .await
        .json();
    let url = format!("/api/listings/{}/images", created["data"]["id"]);
    let photo = || Attachment::fake_image("a.png", 2, 2);

    app.post(&url)
        .token(&owner.token)
        .json(json!({}))
        .await
        .assert_status(422)
        .assert_json_path("errors.images.0", "Cần cung cấp Ảnh.");
    app.post(&url)
        .token(&owner.token)
        .attach("images[]", Attachment::from_data(b"hello".to_vec(), "a.png"))
        .await
        .assert_status(422)
        .assert_json(json!({ "message": "Trường Ảnh phải là ảnh. (and 1 more error)" }));
    app.post(&url)
        .token(&other.token)
        .attach("images[]", photo())
        .await
        .assert_status(403);

    let mut request = app.post(&url).token(&owner.token);
    for _ in 0..4 {
        request = request.attach("images[]", photo());
    }
    let saved = request.await.assert_ok().assert_json_count_at("data", 4).json();
    app.post(&url)
        .token(&owner.token)
        .attach("images[]", photo())
        .attach("images[]", photo())
        .await
        .assert_status(422)
        .assert_json_path("errors.images.0", "Tin đăng chỉ có tối đa 5 ảnh (hiện có 4).");

    let path = saved["data"][0]["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://localhost:8000/storage/")
        .unwrap()
        .to_owned();
    disk.assert_exists(&path).await;
    app.delete(format!("{url}/{}", saved["data"][0]["id"]))
        .token(&owner.token)
        .await
        .assert_ok();
    disk.assert_missing(&path).await;
    Ok(())
}

#[laravel::test]
async fn favorites_belong_to_students(app: Application) {
    let (owner, student) = (landlord(0).await, student(0).await);
    let room = room_of(&owner).await;
    let url = format!("/api/favorites/{room}");
    for _ in 0..2 {
        app.put(&url)
            .token(&student.token)
            .await
            .assert_ok()
            .assert_json_path("data.is_favorited", true);
    }
    app.get("/api/favorites")
        .token(&student.token)
        .await
        .assert_json_path("data.0.id", room)
        .assert_json_path("data.0.is_favorited", true);
    app.get(format!("/api/listings/{room}"))
        .token(&student.token)
        .await
        .assert_json_path("data.is_favorited", true);
    app.get(format!("/api/listings/{room}"))
        .await
        .assert_json_path("data.is_favorited", false);
    app.delete(&url)
        .token(&student.token)
        .await
        .assert_ok()
        .assert_json_path("data.is_favorited", false);
    app.put(&url).token(&owner.token).await.assert_status(403);
    app.put("/api/favorites/99999")
        .token(&student.token)
        .await
        .assert_status(404);
}

#[laravel::test]
async fn reviews_need_a_chat_and_happen_once(app: Application) {
    let (owner, me) = (landlord(0).await, student(1).await);
    let room = room_of(&owner).await;
    laravel::db::query!("DELETE FROM reviews").delete().await.unwrap();
    laravel::db::query!("DELETE FROM conversations").delete().await.unwrap();
    let url = format!("/api/listings/{room}/reviews");
    let form = json!({ "listing_rating": "5", "landlord_rating": 4, "comment": "Tốt" });

    app.post(&url)
        .token(&me.token)
        .json(&form)
        .await
        .assert_status(403)
        .assert_json_path("message", "Bạn cần nhắn tin với chủ nhà trước khi đánh giá.");
    app.post("/api/conversations")
        .token(&me.token)
        .json(json!({ "listing_id": room }))
        .await
        .assert_created();
    app.get(format!("/api/listings/{room}"))
        .token(&me.token)
        .await
        .assert_json_path("data.can_review", true);
    app.post(&url)
        .token(&me.token)
        .json(&form)
        .await
        .assert_created()
        .assert_json_path("data.student.id", me.id);
    app.post(&url)
        .token(&me.token)
        .json(&form)
        .await
        .assert_status(422)
        .assert_json_path("errors.listing_id.0", "Bạn đã đánh giá tin này rồi.");
    app.get(&url)
        .await
        .assert_json_path("meta.total", 1)
        .assert_json_path("data.0.comment", "Tốt");
    app.get(format!("/api/listings/{room}"))
        .token(&me.token)
        .await
        .assert_json(
            json!({ "data": { "avg_rating": 5, "reviews_count": 1, "can_review": false,
            "ratings": { "listing_avg": 5, "landlord_avg": 4, "area_avg": 5 } } }),
        );
}

#[laravel::test]
async fn one_chat_allows_reviewing_every_room_of_the_landlord(app: Application) {
    let (owner, me) = (landlord(0).await, student(1).await);
    laravel::db::query!("DELETE FROM reviews").delete().await.unwrap();
    laravel::db::query!("DELETE FROM conversations").delete().await.unwrap();
    let first = room_of(&owner).await;
    let created = app.post("/api/listings").token(&owner.token).json(new_listing()).await;
    let second = created.assert_created().json()["data"]["id"].as_i64().unwrap();
    for room in [first, second] {
        app.post("/api/conversations")
            .token(&me.token)
            .json(json!({ "listing_id": room }))
            .await;
    }
    for room in [first, second] {
        app.get(format!("/api/listings/{room}"))
            .token(&me.token)
            .await
            .assert_json_path("data.can_review", true);
    }
}

#[laravel::test]
async fn an_expired_token_is_a_guest_on_public_pages(app: Application) {
    let (owner, me) = (landlord(0).await, student(0).await);
    let room = room_of(&owner).await;
    let id = me.id;
    laravel::db::query!(
        "UPDATE personal_access_tokens SET expires_at = now() - interval '1 day' WHERE tokenable_id = {id}"
    )
    .update()
    .await
    .unwrap();
    app.get(format!("/api/listings/{room}"))
        .token(&me.token)
        .await
        .assert_ok()
        .assert_json_path("data.landlord.phone", json!(null));
}

#[laravel::test]
async fn many_or_repeated_ids_are_fine(app: Application) {
    let owner = landlord(0).await;
    app.get("/api/listings?amenity_ids[]=1&amenity_ids[]=1&amenity_ids[]=1")
        .await
        .assert_ok();
    let mut form = new_listing();
    form["amenity_ids"] = json!((1_000_000..1_005_000).collect::<Vec<i64>>());
    app.post("/api/listings")
        .token(&owner.token)
        .json(form)
        .await
        .assert_status(422)
        .assert_json_path_where("errors", |errors: serde_json::Value| {
            errors.as_object().unwrap().len() == 5000
        });
}

#[laravel::test]
async fn search_lists_only_free_rooms_and_matches_literally(app: Application) {
    laravel::db::query!(
        "UPDATE listings SET status = CASE id WHEN (SELECT min(id) FROM listings) THEN 'rented' ELSE 'hidden' END
         WHERE id IN (SELECT id FROM listings ORDER BY id LIMIT 2)"
    )
    .update()
    .await
    .unwrap();
    app.get("/api/listings").await.assert_json_path("meta.total", 20);

    laravel::db::query!("UPDATE listings SET title = 'Phòng 100% mới' WHERE id = (SELECT max(id) FROM listings)")
        .update()
        .await
        .unwrap();
    app.get("/api/listings?q=100%25")
        .await
        .assert_json_path("meta.total", 1);
    app.get("/api/listings?q=_").await.assert_json_path("meta.total", 0);

    // Every asked-for amenity must be there, not just one of them.
    let both = laravel::db::query!(
        "SELECT count(*) FROM listings l WHERE status = 'available'
         AND (SELECT count(DISTINCT amenity_id) FROM amenity_listing a WHERE a.listing_id = l.id AND amenity_id IN (1, 2)) = 2"
    )
    .scalar::<i64>()
    .await
    .unwrap()
    .unwrap();
    app.get("/api/listings?amenity_ids[]=1&amenity_ids[]=2&per_page=50")
        .await
        .assert_json_path("meta.total", both);
}

#[laravel::test]
async fn distance_and_rating_order_the_results(app: Application) {
    let rows = |body: serde_json::Value| body["data"].as_array().unwrap().clone();
    let near = rows(
        app.get("/api/listings?school_id=1&max_km=2&sort=distance&per_page=50")
            .await
            .assert_ok()
            .json(),
    );
    let km: Vec<f64> = near.iter().map(|row| row["distance_km"].as_f64().unwrap()).collect();
    assert!(km.is_sorted() && km.iter().all(|km| *km <= 2.0), "{km:?}");
    app.get("/api/listings")
        .await
        .assert_json_path("data.0.distance_km", json!(null));

    let room = laravel::db::query!("SELECT max(id) FROM listings")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap();
    laravel::db::query!("DELETE FROM reviews").delete().await.unwrap();
    laravel::db::query!(
        "INSERT INTO reviews (listing_id, student_id, listing_rating, landlord_rating, created_at, updated_at)
         SELECT {room}, min(id), 4, 4, now(), now() FROM users WHERE role = 'student'"
    )
    .insert()
    .await
    .unwrap();
    let rated = rows(app.get("/api/listings?sort=rating&per_page=50").await.json());
    assert_eq!(rated[0]["id"], room);
    assert!(rated[1..].iter().all(|row| row["avg_rating"].is_null()));

    for (query, field) in [("sort=random", "sort"), ("per_page=999", "per_page")] {
        app.get(format!("/api/listings?{query}"))
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
}

#[laravel::test]
async fn details_and_reviews_of_hidden_rooms(app: Application) {
    let (owner, other, student) = (landlord(0).await, landlord(1).await, student(0).await);
    let room = room_of(&owner).await;
    laravel::db::query!("UPDATE listings SET status = 'rented' WHERE id = {room}")
        .update()
        .await
        .unwrap();
    app.get(format!("/api/listings/{room}")).await.assert_ok();
    app.get("/api/listings/abc").await.assert_status(404);

    laravel::db::query!("UPDATE listings SET status = 'hidden' WHERE id = {room}")
        .update()
        .await
        .unwrap();
    let reviews = format!("/api/listings/{room}/reviews");
    app.get(&reviews).await.assert_status(404);
    app.get(&reviews).token(&other.token).await.assert_status(404);
    app.get(&reviews).token(&owner.token).await.assert_ok();

    // Only students write reviews, and the numbers must be 1 to 5.
    let open = room_of(&other).await;
    let url = format!("/api/listings/{open}/reviews");
    app.post(&url).json(json!({})).await.assert_status(401);
    app.post(&url)
        .token(&other.token)
        .json(json!({}))
        .await
        .assert_status(403);
    app.post("/api/conversations")
        .token(&student.token)
        .json(json!({ "listing_id": open }))
        .await;
    for form in [json!({ "listing_rating": 6, "landlord_rating": 0 }), json!({})] {
        app.post(&url)
            .token(&student.token)
            .json(form)
            .await
            .assert_status(422)
            .assert_invalid(&["listing_rating", "landlord_rating"]);
    }
}

#[laravel::test]
async fn landlord_forms_are_checked(app: Application) {
    let (owner, student) = (landlord(0).await, student(0).await);
    for (field, value) in [
        ("price", json!(99_000)),
        ("latitude", json!(95)),
        ("title", json!("abc")),
    ] {
        let mut form = new_listing();
        form[field] = value;
        app.post("/api/listings")
            .token(&owner.token)
            .json(form)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
    let room = room_of(&owner).await;
    app.put(format!("/api/listings/{room}"))
        .token(&owner.token)
        .json(json!({ "status": "sold" }))
        .await
        .assert_status(422)
        .assert_invalid(&["status"]);
    app.get("/api/my/listings")
        .token(&student.token)
        .await
        .assert_status(403);
    app.get("/api/favorites").await.assert_status(401);
    app.delete("/api/favorites/99999")
        .token(&student.token)
        .await
        .assert_status(404);
}

#[laravel::test]
async fn deleting_a_room_keeps_its_chat(app: Application) {
    let (owner, student) = (landlord(0).await, student(0).await);
    laravel::db::query!("DELETE FROM conversations").delete().await.unwrap();
    let room = room_of(&owner).await;
    let chat = app
        .post("/api/conversations")
        .token(&student.token)
        .json(json!({ "listing_id": room }))
        .await
        .assert_created()
        .json();
    app.delete(format!("/api/listings/{room}"))
        .token(&owner.token)
        .await
        .assert_ok();
    app.assert_database_has("conversations", json!({ "id": chat["data"]["id"], "listing_id": null }))
        .await;
    app.get("/api/conversations")
        .token(&student.token)
        .await
        .assert_json_path("data.0.last_message.body", format!("/rooms/{room}"));
}

#[laravel::test]
async fn photos_belong_to_their_own_room(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("public")?;
    let (owner, other, student) = (landlord(0).await, landlord(1).await, student(0).await);
    let mine = room_of(&owner).await;
    let url = format!("/api/listings/{mine}/images");
    app.post(&url)
        .token(&student.token)
        .attach("images[]", Attachment::fake_image("a.png", 2, 2))
        .await
        .assert_status(403);

    let other_id = other.id;
    let image = laravel::db::query!(
        "SELECT min(i.id) FROM listing_images i JOIN listings l ON l.id = i.listing_id WHERE l.user_id = {other_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    // Another room's photo through my room's URL is not found, and stays.
    app.delete(format!("{url}/{image}"))
        .token(&owner.token)
        .await
        .assert_status(404);
    app.delete(format!("{url}/abc"))
        .token(&owner.token)
        .await
        .assert_status(404);
    app.assert_database_has("listing_images", json!({ "id": image })).await;

    // The cover is the photo with the smallest id, and moves on when it is removed.
    let theirs = room_of(&other).await;
    let first = laravel::db::query!("SELECT min(id) FROM listing_images WHERE listing_id = {theirs}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let cover = |body: serde_json::Value| body["data"]["cover_image"].as_str().unwrap().to_owned();
    let before = cover(app.get(format!("/api/listings/{theirs}")).await.json());
    app.delete(format!("/api/listings/{theirs}/images/{first}"))
        .token(&other.token)
        .await
        .assert_ok();
    assert_ne!(before, cover(app.get(format!("/api/listings/{theirs}")).await.json()));
    Ok(())
}
