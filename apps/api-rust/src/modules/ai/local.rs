//! The answers without a language model: `FAKE_MODE`, and the fallback when Gemini fails.
//! Ported from `apps/ai-service` (Python), which the PHP backend still calls.

use serde_json::{Map, Value, json};

use crate::shared::php;

/// Python's `int(value)` with a default for what it cannot convert.
pub(super) fn int_or(value: Option<&Value>, default: i64) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .unwrap_or_else(|| php::whole(number.as_f64().unwrap_or(0.0))),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(default),
        Some(Value::Bool(flag)) => i64::from(*flag),
        _ => default,
    }
}

fn float_or(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Python's `str(value)`, as the prompts and replies print it.
pub(super) fn text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "None".into(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => (if *flag { "True" } else { "False" }).into(),
        Some(other) => other.to_string(),
    }
}

/// Python's truthiness of a JSON value.
pub(super) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(fields)) => !fields.is_empty(),
    }
}

pub(super) fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().map(|item| text(Some(item))).collect())
        .unwrap_or_default()
}

/// Vietnamese money: 2500000 => "2.500.000đ".
pub(super) fn vnd(amount: i64) -> String {
    let digits = amount.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len().saturating_sub(index)) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("{}{grouped}đ", if amount < 0 { "-" } else { "" })
}

const MARKED: [(char, &str); 6] = [
    ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
    ('e', "èéẻẽẹêềếểễệ"),
    ('i', "ìíỉĩị"),
    ('o', "òóỏõọôồốổỗộơờớởỡợ"),
    ('u', "ùúủũụưừứửữự"),
    ('y', "ỳýỷỹỵ"),
];

/// Lowercase without Vietnamese marks, so "cọc" and "coc" match the same keyword.
/// shortcut: covers Vietnamese letters only, not every accent Unicode has; use a
/// Unicode normalization crate if other languages need keyword matching.
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|letter| !('\u{300}'..='\u{36f}').contains(letter))
        .map(|letter| {
            if letter == 'đ' {
                return 'd';
            }
            MARKED
                .iter()
                .find(|(_, marked)| marked.contains(letter))
                .map_or(letter, |(plain, _)| *plain)
        })
        .collect()
}

/// A keyword matches whole words only ("re" never hits "tro").
fn has_any_word(text: &str, keywords: &[&str]) -> bool {
    let folded = fold(text);
    let words: Vec<&str> = folded
        .split(|letter: char| !(letter.is_alphanumeric() || letter == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    keywords.iter().any(|keyword| {
        let wanted: Vec<&str> = keyword.split(' ').collect();
        words.windows(wanted.len()).any(|window| window == wanted.as_slice())
    })
}

/// Python's `f"{value:g}"` for areas: at most six significant digits, no trailing zeros.
fn short(value: f64) -> String {
    let magnitude = php::whole(value.abs().log10().floor()).clamp(-6, 6);
    let places = usize::try_from(5_i64.saturating_sub(magnitude)).unwrap_or(0);
    let fixed = format!("{value:.places$}");
    if fixed.contains('.') {
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        fixed
    }
}

fn object(value: Option<&Value>) -> Map<String, Value> {
    value.and_then(Value::as_object).cloned().unwrap_or_default()
}

fn limit(payload: &Value, default: i64) -> usize {
    usize::try_from(int_or(payload.get("limit"), default).max(1)).unwrap_or(1)
}

pub(super) const PRIORITY_LABELS: [(&str, &str); 4] = [
    ("cheap", "giá rẻ"),
    ("near_school", "gần trường"),
    ("well_rated", "được đánh giá cao"),
    ("many_options", "nhiều lựa chọn"),
];

/// Areas ranked by budget fit and the student's priorities, best first.
pub(super) fn areas(payload: &Value) -> Value {
    let preferences = object(payload.get("preferences"));
    let budget_max = int_or(preferences.get("budget_max"), 0);
    let budget_min = int_or(preferences.get("budget_min"), 0);
    let priorities = strings(preferences.get("priorities"));
    let wants = |name: &str| priorities.iter().any(|priority| priority == name);

    let mut ranked: Vec<(i64, i64, &Value, String)> = payload
        .get("areas")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|area| {
            let average = int_or(area.get("avg_price"), 0);
            let distance = float_or(area.get("distance_to_school_km"));
            let rating = area.get("avg_rating");
            let mut score: i64 = 50;
            if budget_min != 0 && budget_max != 0 {
                if (budget_min..=budget_max).contains(&average) {
                    score = score.saturating_add(20);
                } else if average > budget_max {
                    score = score.saturating_sub(10);
                }
            }
            let rules = [
                ("cheap", 15, average != 0 && average <= budget_max),
                ("near_school", 15, distance.is_some_and(|km| km <= 3.0)),
                (
                    "well_rated",
                    10,
                    truthy(rating) && float_or(rating).is_some_and(|stars| stars >= 4.0),
                ),
                ("many_options", 10, int_or(area.get("listings_count"), 0) >= 20),
            ];
            for (name, weight, hit) in rules {
                if hit && wants(name) {
                    score = score.saturating_add(weight);
                }
            }

            let mut bits = vec![if average == 0 {
                "Chưa có dữ liệu giá".to_owned()
            } else {
                format!("Giá trung bình {}", vnd(average))
            }];
            if truthy(rating) {
                bits.push(format!("điểm đánh giá {}/5", text(rating)));
            }
            if area.get("distance_to_school_km").is_some_and(|km| !km.is_null()) {
                bits.push(format!("cách trường {} km", text(area.get("distance_to_school_km"))));
            }
            let count = area
                .get("listings_count")
                .map_or_else(|| "0".into(), |count| text(Some(count)));
            bits.push(format!("{count} phòng phù hợp"));
            let ward = int_or(area.get("ward_id"), 0);
            (score.min(100), ward, area, format!("{}.", bits.join("; ")))
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let results: Vec<Value> = ranked
        .into_iter()
        .take(limit(payload, 3))
        .map(|(_, _, area, reason)| json!({ "ward_id": area.get("ward_id"), "reason": reason }))
        .collect();
    json!({ "results": results })
}

pub(super) const LEGAL_TAIL: &str = " Thông tin mang tính tham khảo, không thay thế tư vấn pháp lý.";

/// Keyword replies; deposit and contract answers end with the legal disclaimer.
pub(super) fn chat(payload: &Value) -> Value {
    let message = text(payload.get("message"));
    let listing = payload.get("listing").filter(|listing| truthy(Some(listing)));
    let field = |key: &str| text(listing.and_then(|listing| listing.get(key)));
    let reply =
        if has_any_word(
            &message,
            &["coc", "dat coc", "deposit", "hop dong", "contract", "phap ly"],
        ) {
            format!(
                "Thông thường tiền cọc bằng 1 đến 2 tháng tiền phòng. Bạn nên ký hợp đồng ghi rõ tiền cọc, giá thuê, \
             kỳ hạn và điều kiện hoàn cọc. Trước khi ký, hãy kiểm tra giấy tờ của chủ nhà và đọc kỹ điều khoản về \
             sửa chữa, tăng giá.{LEGAL_TAIL}"
            )
        } else if has_any_word(&message, &["gia", "price", "bao nhieu", "re", "muc gia", "tien phong"]) {
            listing.map_or_else(
            || {
                "Giá phòng trọ gần các trường đại học thường từ 1,5 đến 4 triệu mỗi tháng, tùy diện tích và tiện \
                     ích. Bạn vào trang Tìm phòng, lọc theo khoảng giá và khoảng cách tới trường để xem mức phổ biến \
                     quanh mình.".into()
            },
            |listing| format!(
                "Phòng “{}” có giá {}/tháng cho {} m² tại {}. Bạn có thể dùng Tư vấn giá AI ngay trên trang chi \
                 tiết để so với các phòng tương tự.",
                field("title"),
                vnd(int_or(listing.get("price"), 0)),
                field("area_m2"),
                field("ward"),
            ),
        )
        } else if listing.is_some() {
            format!(
                "Về phòng “{}” tại {}: bạn có thể xem ảnh, tiện ích và đánh giá trên trang chi tiết. Nếu thấy hợp, bấm \
             Nhắn tin để trao đổi trực tiếp với chủ nhà.",
                field("title"),
                field("address"),
            )
        } else {
            "Mình có thể giúp về tìm phòng, giá cả, tiền cọc và hợp đồng thuê trọ. Bạn muốn hỏi điều gì trước?".into()
        };
    json!({ "reply": reply })
}

pub(super) fn type_label(kind: Option<&Value>) -> &'static str {
    match kind.and_then(Value::as_str) {
        Some("apartment") => "Căn hộ",
        Some("house") => "Nhà nguyên căn",
        _ => "Phòng trọ",
    }
}

/// A description built only from the given facts, at most 130 words.
pub(super) fn description(payload: &Value) -> Value {
    let mut parts = vec![format!(
        "{} “{}” đang cho thuê",
        type_label(payload.get("type")),
        text(payload.get("title"))
    )];
    if let Some(area) = float_or(payload.get("area_m2")).filter(|area| *area != 0.0) {
        parts.push(format!("diện tích {} m²", short(area)));
    }
    let place: Vec<String> = ["address", "ward"]
        .iter()
        .filter(|key| truthy(payload.get(**key)))
        .map(|key| text(payload.get(*key)))
        .collect();
    if !place.is_empty() {
        parts.push(format!("vị trí {}", place.join(", ")));
    }
    let amenities = strings(payload.get("amenities"));
    if !amenities.is_empty() {
        parts.push(format!("có sẵn {}", amenities.join(", ")));
    }
    let price = int_or(payload.get("price"), 0);
    if price != 0 {
        parts.push(format!("giá thuê {}/tháng", vnd(price)));
    }
    let body = format!(
        "{}. Không gian thoáng, phù hợp sinh viên hoặc người đi làm muốn ở an toàn, tiện nghi. Liên hệ qua tin nhắn \
         trên trang để hẹn xem phòng và trao đổi chi tiết.",
        parts.join(", ")
    );
    json!({ "description": body.split_whitespace().take(130).collect::<Vec<_>>().join(" ") })
}

/// Verdict and fair range: within ±10% of the market median is fair.
pub(super) fn price_advice(payload: &Value) -> Result<Value, String> {
    let price = int_or(payload.get("listing").and_then(|listing| listing.get("price")), 0);
    let median = int_or(payload.get("stats").and_then(|stats| stats.get("median")), 0);
    if median <= 0 {
        return Err("stats.median thieu".into());
    }
    let middle = php::real(median);
    let (verdict, compare) = if php::real(price) > middle * 1.1 {
        ("high", "cao hơn")
    } else if php::real(price) < middle * 0.9 {
        ("low", "thấp hơn")
    } else {
        ("fair", "tương đương")
    };
    Ok(json!({
        "verdict": verdict,
        "fair_min": php::whole(middle * 0.9),
        "fair_max": php::whole(middle * 1.1),
        "tips": [
            "Hỏi giá khi thuê dài hạn từ 6 tháng trở lên",
            "So sánh với các phòng cùng diện tích trong khu vực",
            "Hỏi rõ tiền điện, nước tính theo đồng hồ hay khoán cố định",
        ],
        "message": format!(
            "Chào anh/chị, em thấy mức giá {} {compare} giá trung bình khu vực (khoảng {}). Anh/chị có thể xem xét \
             lại giá một chút được không ạ?",
            vnd(price),
            vnd(median)
        ),
    }))
}

fn sleep_label(value: Option<&Value>) -> Option<&'static str> {
    match value.and_then(Value::as_str) {
        Some("early") => Some("ngủ sớm"),
        Some("normal") => Some("ngủ bình thường"),
        Some("late") => Some("hay thức khuya"),
        _ => None,
    }
}

fn known<'a>(profile: &'a Value, key: &str) -> Option<&'a Value> {
    profile.get(key).filter(|value| !value.is_null())
}

fn same(a: &Value, b: &Value, key: &str) -> bool {
    a.get(key)
        .is_some_and(|value| !value.is_null() && Some(value) == b.get(key))
}

/// Compatibility 0-100 and a Vietnamese reason for one candidate.
fn score(requester: &Value, candidate: &Value) -> (i64, String) {
    let interests = |profile: &Value| -> Vec<String> {
        strings(profile.get("interests"))
            .iter()
            .map(|item| item.to_lowercase())
            .collect()
    };
    let theirs = interests(candidate);
    let mut shared: Vec<String> = interests(requester)
        .into_iter()
        .filter(|item| theirs.contains(item))
        .collect();
    shared.sort();
    shared.dedup();
    let bound = |profile: &Value, key: &str| int_or(profile.get(key), 0);
    let overlap = bound(requester, "budget_max")
        .min(bound(candidate, "budget_max"))
        .saturating_sub(bound(requester, "budget_min").max(bound(candidate, "budget_min")));
    let close = known(requester, "cleanliness")
        .zip(known(candidate, "cleanliness"))
        .is_some_and(|(a, b)| int_or(Some(a), 0).saturating_sub(int_or(Some(b), 0)).abs() <= 1);
    let sleep = same(requester, candidate, "sleep_schedule");
    let points = [
        (true, 40),
        (
            true,
            10_i64.saturating_mul(i64::try_from(shared.len().min(3)).unwrap_or(3)),
        ),
        (overlap > 0, 20),
        (sleep, 8),
        (close, 8),
        (same(requester, candidate, "smoking"), 8),
    ];
    let total = points
        .iter()
        .filter(|(hit, _)| *hit)
        .fold(0_i64, |sum, (_, add)| sum.saturating_add(*add));

    let mut bits = Vec::new();
    if !shared.is_empty() {
        bits.push(format!("Cùng thích {}", shared.join(", ")));
    }
    bits.push(
        (if overlap > 0 {
            "ngân sách giao nhau"
        } else {
            "ngân sách lệch nhau"
        })
        .to_owned(),
    );
    if sleep {
        bits.push(format!(
            "cùng {}",
            sleep_label(requester.get("sleep_schedule")).unwrap_or("giờ giấc")
        ));
    }
    if same(requester, candidate, "personality") {
        bits.push("tính cách tương đồng".to_owned());
    }
    let sentence = format!("{}.", bits.join(", "));
    let mut letters = sentence.chars();
    let reason = letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    (total.min(100), reason)
}

/// Candidates by score, best first; ties by id so the same profiles give the same order.
pub(super) fn roommates(payload: &Value) -> Value {
    let requester = payload.get("requester").cloned().unwrap_or_else(|| json!({}));
    let mut scored: Vec<(i64, i64, &Value, String)> = payload
        .get("candidates")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|candidate| {
            let (points, reason) = score(&requester, candidate);
            (points, int_or(candidate.get("id"), 0), candidate, reason)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let results: Vec<Value> = scored
        .into_iter()
        .take(limit(payload, 5))
        .map(|(points, _, candidate, reason)| json!({ "id": candidate.get("id"), "score": points, "reason": reason }))
        .collect();
    json!({ "results": results })
}

/// One readable line per profile for the roommate prompt.
pub(super) fn describe_profile(profile: &Value) -> String {
    let personality = match profile.get("personality").and_then(Value::as_str) {
        Some("introvert") => "hướng nội",
        Some("ambivert") => "cân bằng",
        Some("extrovert") => "hướng ngoại",
        _ => "tính cách chưa rõ",
    };
    let interests = strings(profile.get("interests")).join(", ");
    [
        format!(
            "ngân sách {}-{}",
            vnd(int_or(profile.get("budget_min"), 0)),
            vnd(int_or(profile.get("budget_max"), 0))
        ),
        sleep_label(profile.get("sleep_schedule"))
            .unwrap_or("giờ ngủ chưa rõ")
            .to_owned(),
        known(profile, "cleanliness").map_or_else(
            || "độ sạch sẽ chưa rõ".to_owned(),
            |level| format!("sạch sẽ {}/5", text(Some(level))),
        ),
        match profile.get("smoking").filter(|value| !value.is_null()) {
            None => "chưa rõ hút thuốc",
            Some(smoking) if truthy(Some(smoking)) => "có hút thuốc",
            Some(_) => "không hút thuốc",
        }
        .to_owned(),
        personality.to_owned(),
        format!(
            "sở thích: {}",
            if interests.is_empty() { "chưa có" } else { &interests }
        ),
    ]
    .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_words() {
        assert_eq!(vnd(2_500_000), "2.500.000đ");
        assert_eq!(vnd(950), "950đ");
        assert_eq!(vnd(-1500), "-1.500đ");
        assert!(has_any_word("Tiền CỌC bao nhiêu?", &["coc"]));
        assert!(has_any_word("đặt cọc thế nào", &["dat coc"]));
        assert!(!has_any_word("phòng trọ", &["re"]));
        assert_eq!(short(25.0), "25");
        assert_eq!(short(25.3), "25.3");
    }

    #[test]
    fn price_verdict_uses_a_ten_percent_band() {
        let ask =
            |price: i64| price_advice(&json!({ "listing": { "price": price }, "stats": { "median": 2_000_000 } }));
        assert_eq!(ask(2_300_000).unwrap()["verdict"], "high");
        assert_eq!(ask(2_100_000).unwrap()["verdict"], "fair");
        let low = ask(1_700_000).unwrap();
        assert_eq!(
            (low["verdict"].clone(), low["fair_min"].clone(), low["fair_max"].clone()),
            (json!("low"), json!(1_800_000), json!(2_200_000))
        );
        assert!(price_advice(&json!({ "listing": {}, "stats": {} })).is_err());
    }
}
