use app::User;
use laravel::db;
use laravel_sanctum::HasApiTokens;
use serde_json::Value;

pub(crate) struct Person {
    pub(crate) id: i64,
    pub(crate) token: String,
}

async fn person(id: i64) -> Person {
    let user = User::find_or_fail(id).await.unwrap();
    let token = user.create_token("test").await.unwrap().plain_text_token;
    Person { id, token }
}

/// The nth seeded student.
pub(crate) async fn student(nth: i64) -> Person {
    let id = db::query!("SELECT id FROM users WHERE role = 'student' ORDER BY id OFFSET {nth} LIMIT 1");
    person(id.scalar::<i64>().await.unwrap().unwrap()).await
}

/// The nth seeded landlord.
pub(crate) async fn landlord(nth: i64) -> Person {
    let id = db::query!("SELECT id FROM users WHERE role = 'landlord' ORDER BY id OFFSET {nth} LIMIT 1");
    person(id.scalar::<i64>().await.unwrap().unwrap()).await
}

/// A room of this landlord.
pub(crate) async fn room_of(owner: &Person) -> i64 {
    let owner = owner.id;
    db::query!("SELECT min(id) FROM listings WHERE user_id = {owner} AND status = 'available'")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap()
}

pub(crate) fn new_listing() -> Value {
    serde_json::json!({
        "title": "Phòng thử nghiệm", "type": "room", "price": "2500000", "area_m2": 25.25, "address": "1 Lê Lợi",
        "latitude": 10.776_912_345_67, "longitude": "106.7", "ward_id": 1, "amenity_ids": [2, 1, 2],
    })
}
