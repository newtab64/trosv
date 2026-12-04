use laravel::auth::{Authenticatable, Authenticated, RememberToken};
use laravel::hash::{self, PasswordHash};
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_sanctum::{HasApiTokens, PersonalAccessToken};
use serde_json::{Value, json};

use crate::config::trosv::Trosv;
use crate::shared::errors::{forbidden, message};
use crate::shared::input;
use crate::shared::validation::{
    Input, Rule,
    Rule::{
        Between, Bool, Confirmed, Email, Exists, In, Int, Max, Min, Nullable, Required, Sometimes, Str, UniqueEmail,
    },
    Validator, invalid, to_bool, to_int,
};

pub(crate) const STUDENT: &str = "student";
pub(crate) const LANDLORD: &str = "landlord";

/// Keys of the hand-drawn avatars; the web app draws one SVG per key.
pub(crate) const AVATARS: &[&str] = &[
    "cat",
    "plant",
    "house",
    "book",
    "coffee",
    "moon",
    "robot",
    "cloud",
    "sun",
    "backpack",
    "headphones",
    "mushroom",
];
/// Fits the integer column.
const MONEY: f64 = 2_100_000_000.0;
const SLEEP: &[&str] = &["early", "normal", "late"];
const PERSONALITY: &[&str] = &["introvert", "ambivert", "extrovert"];

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub role: String,
    pub phone: Option<String>,
    pub bio: Option<String>,
    pub avatar: Option<String>,
    pub school_id: Option<i64>,
    pub budget_min: Option<i32>,
    pub budget_max: Option<i32>,
    pub sleep_schedule: Option<String>,
    pub cleanliness: Option<i16>,
    pub smoking: Option<bool>,
    pub personality: Option<String>,
    pub interests: Option<String>,
    pub looking_for_roommate: bool,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl HasApiTokens for User {}

fn nth_avatar(number: usize) -> &'static str {
    number
        .checked_rem(AVATARS.len())
        .and_then(|index| AVATARS.get(index))
        .copied()
        .unwrap_or("cat")
}

/// The stored avatar, or a stable one derived from the id for older accounts.
pub(crate) fn avatar_key(id: i64, avatar: Option<&str>) -> &str {
    avatar
        .filter(|key| AVATARS.contains(key))
        .unwrap_or_else(|| nth_avatar(usize::try_from(id).unwrap_or(0)))
}

/// `"music, gym"` gives `music` and `gym`. PHP's `array_filter` also drops "0".
pub(crate) fn interest_list(csv: Option<&str>) -> Vec<&str> {
    csv.unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty() && *item != "0")
        .collect()
}

impl User {
    pub(crate) fn is_student(&self) -> bool {
        self.role == STUDENT
    }

    /// Runs after the 404 checks, as PHP's role middleware does.
    pub(crate) fn require(&self, role: &str) -> laravel::Result<()> {
        if self.role == role { Ok(()) } else { Err(forbidden()) }
    }

    /// Student-only fields are null for landlords whatever is stored.
    pub(crate) fn resource(&self) -> Value {
        let student = self.is_student();
        let only = |value: Value| if student { value } else { Value::Null };
        json!({
            "id": self.id,
            "name": self.name,
            "email": self.email,
            "role": self.role,
            "phone": self.phone,
            "bio": self.bio,
            "avatar": avatar_key(self.id, self.avatar.as_deref()),
            "school_id": only(json!(self.school_id)),
            "budget_min": only(json!(self.budget_min)),
            "budget_max": only(json!(self.budget_max)),
            "sleep_schedule": only(json!(self.sleep_schedule)),
            "cleanliness": only(json!(self.cleanliness)),
            "smoking": only(json!(self.smoking)),
            "personality": only(json!(self.personality)),
            "interests": only(json!(self.interests)),
            "looking_for_roommate": only(json!(self.looking_for_roommate)),
        })
    }
}

/// The bearer token's user on a public route, where a bad token just means a guest.
pub(crate) async fn viewer(request: &Request) -> laravel::Result<Option<User>> {
    let Some(token) = request.bearer_token() else {
        return Ok(None);
    };
    let Some(found) = PersonalAccessToken::find_token(token).await? else {
        return Ok(None);
    };
    let ttl = laravel::config().section::<Trosv>().token_ttl_minutes;
    let ttl = i64::try_from(ttl).unwrap_or(i64::MAX).saturating_mul(60);
    let now = laravel::now().timestamp().as_second();
    if found
        .created_at
        .is_none_or(|created| created.as_second().saturating_add(ttl) <= now)
    {
        return Ok(None);
    }
    found.tokenable::<User>().await
}

async fn token_body(user: &User) -> laravel::Result<Value> {
    let token = user.create_token("web").await?;
    Ok(json!({ "data": { "token": token.plain_text_token, "user": user.resource() } }))
}

fn text(input: &Input, key: &str) -> String {
    input.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

pub(crate) async fn register(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let input = input::all(&request)?;
    let email = text(&input, "email").to_lowercase();
    Validator::new(
        &input,
        vec![
            ("name", vec![Required, Str, Max(100.0)]),
            ("email", vec![Required, Str, Email, Max(255.0), UniqueEmail]),
            ("password", vec![Required, Str, Min(8.0), Confirmed]),
            ("role", vec![Required, In(&[STUDENT, LANDLORD])]),
        ],
    )
    .messages(&[("email.unique", "Email đã được sử dụng.")])
    .validate()
    .await?;

    let avatar = nth_avatar(laravel::str::uuid().as_bytes().iter().copied().map(usize::from).sum());
    let user = create!(User {
        name: text(&input, "name"),
        email: email,
        password: hash::make(&text(&input, "password")).await?,
        role: text(&input, "role"),
        avatar: avatar,
        looking_for_roommate: false,
    })
    .await?;
    Ok((StatusCode::CREATED, Json(token_body(&user).await?)))
}

pub(crate) async fn login(request: Request) -> laravel::Result<Json<Value>> {
    let input = input::all(&request)?;
    Validator::new(
        &input,
        vec![("email", vec![Required, Str, Email]), ("password", vec![Required, Str])],
    )
    .validate()
    .await?;

    let wrong = || invalid("email", "Email hoặc mật khẩu không đúng.");
    let email = text(&input, "email").to_lowercase();
    let user = User::query()
        .filter(User::email.eq(&email))
        .first()
        .await?
        .ok_or_else(wrong)?;
    if !hash::check(&text(&input, "password"), &user.password).await {
        return Err(wrong());
    }
    Ok(Json(token_body(&user).await?))
}

pub(crate) async fn me(user: Authenticated<User>) -> Json<Value> {
    Json(json!({ "data": user.resource() }))
}

pub(crate) async fn logout(user: Authenticated<User>) -> laravel::Result<Json<Value>> {
    if let Some(token) = user.current_access_token() {
        token.delete().await?;
    }
    Ok(Json(json!({ "data": null })))
}

pub(crate) async fn update_profile(
    Authenticated(mut user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let input = input::all(&request)?;
    let mut rules: Vec<(&'static str, Vec<Rule>)> = vec![
        ("name", vec![Sometimes, Str, Max(100.0)]),
        ("phone", vec![Sometimes, Nullable, Str, Max(20.0)]),
        ("bio", vec![Sometimes, Nullable, Str, Max(2000.0)]),
        ("avatar", vec![Sometimes, Str, In(AVATARS)]),
    ];
    if user.is_student() {
        rules.extend([
            ("school_id", vec![Sometimes, Nullable, Int, Exists("schools")]),
            ("budget_min", vec![Sometimes, Nullable, Int, Min(0.0), Max(MONEY)]),
            ("budget_max", vec![Sometimes, Nullable, Int, Min(0.0), Max(MONEY)]),
            ("sleep_schedule", vec![Sometimes, Nullable, In(SLEEP)]),
            ("cleanliness", vec![Sometimes, Nullable, Int, Between(1.0, 5.0)]),
            ("smoking", vec![Sometimes, Nullable, Bool]),
            ("personality", vec![Sometimes, Nullable, In(PERSONALITY)]),
            ("interests", vec![Sometimes, Nullable, Str, Max(255.0)]),
            ("looking_for_roommate", vec![Sometimes, Bool]),
        ]);
    }
    let data = Validator::new(&input, rules).validate().await?;

    // Partial update: the half that was not sent comes from the stored profile.
    let bound = |key: &str, stored: Option<i32>| input.get(key).map_or_else(|| stored.map(i64::from), to_int);
    if let (Some(min), Some(max)) = (
        bound("budget_min", user.budget_min),
        bound("budget_max", user.budget_max),
    ) && max < min
    {
        return Err(invalid(
            "budget_max",
            "Ngân sách tối đa phải lớn hơn hoặc bằng ngân sách tối thiểu.",
        ));
    }

    let string = |value: &Value| value.as_str().map(str::to_owned);
    let mut update = user.update();
    for (key, value) in &data {
        update = match key.as_str() {
            "name" => update.name(string(value).unwrap_or_default()),
            "phone" => update.phone(string(value)),
            "bio" => update.bio(string(value)),
            "avatar" => update.avatar(string(value)),
            "school_id" => update.school_id(to_int(value)),
            "budget_min" => update.budget_min(to_int(value).and_then(|n| i32::try_from(n).ok())),
            "budget_max" => update.budget_max(to_int(value).and_then(|n| i32::try_from(n).ok())),
            "sleep_schedule" => update.sleep_schedule(string(value)),
            "cleanliness" => update.cleanliness(to_int(value).and_then(|n| i16::try_from(n).ok())),
            "smoking" => update.smoking(to_bool(value)),
            "personality" => update.personality(string(value)),
            "interests" => update.interests(string(value)),
            "looking_for_roommate" => update.looking_for_roommate(to_bool(value).unwrap_or(false)),
            _ => update,
        };
    }
    update.await?;
    Ok(Json(json!({ "data": user.resource() })))
}

/// Public student profile: no email, no phone. Landlords have none.
pub(crate) async fn show_public(Params(id): Params<i64>) -> laravel::Result<Json<Value>> {
    let user = User::find_or_fail(id).await?;
    if !user.is_student() {
        return Err(message(404, "Chỉ sinh viên mới có hồ sơ công khai."));
    }
    let school_id = user.school_id;
    let school = laravel::db::query!("SELECT name FROM schools WHERE id = {school_id}")
        .scalar::<String>()
        .await?;
    Ok(Json(json!({ "data": {
        "id": user.id,
        "name": user.name,
        "role": user.role,
        "bio": user.bio,
        "avatar": avatar_key(user.id, user.avatar.as_deref()),
        "school": school,
        "budget_min": user.budget_min,
        "budget_max": user.budget_max,
        "sleep_schedule": user.sleep_schedule,
        "cleanliness": user.cleanliness,
        "smoking": user.smoking,
        "personality": user.personality,
        "interests": interest_list(user.interests.as_deref()),
        "looking_for_roommate": user.looking_for_roommate,
    } })))
}
