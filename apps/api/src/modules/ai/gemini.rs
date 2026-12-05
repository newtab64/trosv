//! Gemini over its REST API. Every function returns `None` on any failure, and the
//! caller then falls back to the local answer.

use std::time::Instant;

use laravel::http::client;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::local::{self, LEGAL_TAIL, PRIORITY_LABELS, int_or, strings, text, vnd};
use crate::config::trosv::Trosv;

const FALLBACK_MODELS: [&str; 2] = ["gemini-3.5-flash-lite", "gemini-3.5-flash"];
/// Gemini rejects per-call deadlines under 10 s.
const CALL_SECONDS: i64 = 10;
/// The page waits 15 s in total; a fallback call starting later could outlive it.
const FALLBACK_CUTOFF_SECONDS: u64 = 3;
const KNOWLEDGE: &str = include_str!("../../../resources/knowledge.md");

/// The JSON text of the first model that answers, trying the fallbacks on fast failures.
async fn generate(key: &str, system: &str, contents: Value, schema: Value, temperature: f64) -> Option<String> {
    let configured = laravel::config().section::<Trosv>().gemini_model.clone();
    let mut models = vec![configured.as_str()];
    models.extend(FALLBACK_MODELS.iter().filter(|model| **model != configured));
    let body = json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": contents,
        "generationConfig": {
            "responseMimeType": "application/json",
            "responseSchema": schema,
            "temperature": temperature,
        },
    });
    let started = Instant::now();
    for (index, model) in models.into_iter().enumerate() {
        if index > 0 && started.elapsed().as_secs() >= FALLBACK_CUTOFF_SECONDS {
            break;
        }
        let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent");
        let response = client::post(url)
            .header("x-goog-api-key", key)
            .timeout(CALL_SECONDS.seconds())
            .accept_json()
            .json(&body)
            .await;
        let failure = match response {
            Ok(response) if response.successful() => {
                let answer: String = response
                    .json::<Value>()
                    .ok()
                    .and_then(|data| data.pointer("/candidates/0/content/parts").cloned())
                    .and_then(|parts| parts.as_array().cloned())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect();
                if !answer.is_empty() {
                    return Some(answer);
                }
                "empty answer".to_owned()
            }
            Ok(response) => format!("HTTP {}", response.status()),
            Err(error) => error.to_string(),
        };
        tracing::warn!(model, failure, "Gemini call failed, trying the next model");
    }
    None
}

fn user(message: &str) -> Value {
    json!({ "role": "user", "parts": [{ "text": message }] })
}

fn parsed(answer: Option<String>) -> Option<Value> {
    answer.and_then(|text| serde_json::from_str(&text).ok())
}

fn object(properties: &Value, required: &[&str]) -> Value {
    json!({ "type": "OBJECT", "properties": properties, "required": required })
}

fn reason_rows(id: &str, id_note: &str, reason_note: &str, list_note: &str) -> Value {
    object(
        &json!({ "results": {
            "type": "ARRAY",
            "description": list_note,
            "items": object(
                &json!({
                    id: { "type": "INTEGER", "description": id_note },
                    "reason": { "type": "STRING", "description": reason_note },
                }),
                &[id, "reason"],
            ),
        } }),
        &["results"],
    )
}

pub(super) async fn areas(key: &str, payload: &Value) -> Option<Value> {
    let preferences = payload.get("preferences").cloned().unwrap_or_else(|| json!({}));
    let areas = payload.get("areas").and_then(Value::as_array)?;
    let limit = int_or(payload.get("limit"), 3);
    let budget_max = int_or(preferences.get("budget_max"), 0);
    // The backend sends i64::MAX when the student gave no upper bound.
    let budget_max = if 0 < budget_max && budget_max < 10_000_000_000 {
        vnd(budget_max)
    } else {
        "không giới hạn".into()
    };
    let priorities: Vec<String> = strings(preferences.get("priorities"))
        .into_iter()
        .map(|wanted| {
            PRIORITY_LABELS
                .iter()
                .find(|(name, _)| *name == wanted)
                .map_or(wanted, |(_, label)| (*label).to_owned())
        })
        .collect();
    let school = preferences.get("school").filter(|school| local::truthy(Some(school)));
    let city = preferences.get("city").filter(|city| local::truthy(Some(city)));
    let mut prompt = format!(
        "Đề xuất khu vực thuê trọ phù hợp nhất cho sinh viên:\n- Trường: {}{}\n- Ngân sách: {} - {budget_max}/tháng\n\
         - Ưu tiên của sinh viên: {}\n\nDữ liệu các khu vực (chỉ tính phòng còn trống trong ngân sách):\n",
        school.map_or_else(|| "chưa chọn".to_owned(), |school| text(Some(school))),
        city.map_or_else(String::new, |city| format!(" ({})", text(Some(city)))),
        vnd(int_or(preferences.get("budget_min"), 0)),
        if priorities.is_empty() {
            "giá hợp lý".to_owned()
        } else {
            priorities.join(", ")
        },
    );
    prompt.extend(areas.iter().map(|area| {
        let known = |field: &str, unit: &str, unknown: &str| {
            area.get(field)
                .filter(|value| !value.is_null())
                .map_or_else(|| unknown.to_owned(), |value| format!("{}{unit}", text(Some(value))))
        };
        format!(
            "- ward_id {} ({}): giá TB {}, cách trường {}, điểm TB {}, {} phòng.\n",
            text(area.get("ward_id")),
            text(area.get("name")),
            vnd(int_or(area.get("avg_price"), 0)),
            known("distance_to_school_km", " km", "chưa có khoảng cách"),
            known("avg_rating", "/5", "chưa có đánh giá"),
            area.get("listings_count")
                .map_or_else(|| "0".into(), |count| text(Some(count))),
        )
    }));
    let prompt = format!(
        "{prompt}\nYêu cầu:\n1. Chọn tối đa {} khu vực, xếp từ phù hợp nhất. Ưu tiên của sinh viên quyết định thứ tự.\n\
         2. 'reason': 1 câu tiếng Việt có dấu, xưng 'bạn', nêu con số cụ thể từ dữ liệu (giá, khoảng cách, điểm) liên \
         quan tới ưu tiên. Nếu có điểm yếu đáng kể thì nói ngắn gọn.\n\
         3. Chỉ dùng dữ liệu ở trên, không bịa thêm tiện ích, tuyến xe hay đặc điểm khu vực.\n\
         4. 'ward_id' PHẢI thuộc danh sách các khu vực trên.",
        limit.max(1)
    );
    let answer = generate(
        key,
        "Bạn là chuyên gia tư vấn vị trí thuê trọ cho sinh viên Việt Nam. Cân nhắc hài hòa giữa khoảng cách tới \
         trường, ngân sách, đánh giá và số lựa chọn. Luôn trả về JSON đúng cấu trúc.",
        json!([user(&prompt)]),
        reason_rows(
            "ward_id",
            "ward_id của khu vực",
            "Lý do đề xuất ngắn gọn bằng tiếng Việt",
            "Danh sách khu vực phù hợp nhất",
        ),
        0.2,
    )
    .await;
    let known: Vec<&Value> = areas.iter().filter_map(|area| area.get("ward_id")).collect();
    let results: Vec<Value> = parsed(answer)?
        .get("results")?
        .as_array()?
        .iter()
        .filter(|row| row.get("ward_id").is_some_and(|id| known.contains(&id)))
        .take(usize::try_from(limit).unwrap_or(0))
        .cloned()
        .collect();
    (!results.is_empty()).then(|| json!({ "results": results }))
}

pub(super) async fn chat(key: &str, payload: &Value) -> Option<Value> {
    let mut contents = Vec::new();
    let mut context = vec![format!("=== KIẾN THỨC NỀN TẢNG THUÊ TRỌ ===\n{KNOWLEDGE}")];
    if let Some(listing) = payload.get("listing").filter(|listing| local::truthy(Some(listing))) {
        let field = |name: &str| text(listing.get(name));
        context.push(format!(
            "=== THÔNG TIN PHÒNG TRỌ ĐANG XEM ===\n- Tiêu đề: {}\n- Giá: {} VNĐ/tháng\n- Diện tích: {} m²\n\
             - Địa chỉ: {}, {}\n- Tiện ích: {}\n- Mô tả: {}",
            field("title"),
            field("price"),
            field("area_m2"),
            field("address"),
            field("ward"),
            strings(listing.get("amenities")).join(", "),
            listing
                .get("description")
                .map_or_else(String::new, |value| text(Some(value))),
        ));
    }
    contents.push(user(&context.join("\n\n")));
    contents.push(json!({ "role": "model", "parts": [{ "text":
        "Tôi đã nắm rõ kiến thức nền tảng và thông tin phòng trọ. Tôi sẵn sàng hỗ trợ sinh viên." }] }));
    let history = payload
        .get("history")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for turn in history.iter().skip(history.len().saturating_sub(10)) {
        let said = turn.get("content").map_or_else(String::new, |value| text(Some(value)));
        if !said.trim().is_empty() {
            let role = if turn.get("role").and_then(Value::as_str) == Some("user") {
                "user"
            } else {
                "model"
            };
            contents.push(json!({ "role": role, "parts": [{ "text": said }] }));
        }
    }
    contents.push(user(&text(payload.get("message"))));
    let system = format!(
        "Bạn là trợ lý ảo thân thiện, đáng tin cậy của nền tảng tìm phòng trọ sinh viên TROSV.\n\
         Nhiệm vụ của bạn là giải đáp thắc mắc về tìm phòng, giá thuê, tiền cọc, an toàn và hợp đồng thuê trọ.\n\n\
         QUY TẮC BẮT BUỘC:\n1. Luôn trả lời bằng tiếng Việt lịch sự, dễ hiểu, ấm áp.\n\
         2. Sử dụng thông tin trong KIẾN THỨC NỀN TẢNG THUÊ TRỌ để trả lời.\n\
         3. Nếu câu hỏi liên quan đến hợp đồng, tiền cọc, hoặc pháp lý, BẮT BUỘC kết thúc câu trả lời bằng câu: '{}'\n\
         4. Nếu không có thông tin hoặc không chắc chắn, hãy thành thật nói không biết, không tự bịa đặt.\n\
         5. Tuyệt đối không bịa đặt thêm thông tin sai lệch về phòng trọ đang xem.\n\
         6. Luôn trả về định dạng JSON theo schema đã cho.",
        LEGAL_TAIL.trim()
    );
    let schema = object(
        &json!({ "reply": { "type": "STRING", "description": "Câu trả lời tư vấn cho sinh viên" } }),
        &["reply"],
    );
    let answer = generate(key, &system, json!(contents), schema, 0.3).await;
    let reply = parsed(answer)?.get("reply")?.as_str()?.trim().to_owned();
    (!reply.is_empty()).then(|| json!({ "reply": reply }))
}

pub(super) async fn description(key: &str, payload: &Value) -> Option<Value> {
    let price = int_or(payload.get("price"), 0);
    let given = |name: &str| payload.get(name).filter(|value| local::truthy(Some(value)));
    let place: Vec<String> = ["address", "ward"]
        .iter()
        .filter_map(|name| given(name))
        .map(|value| text(Some(value)))
        .collect();
    let amenities = strings(payload.get("amenities")).join(", ");
    let prompt = format!(
        "Hãy viết mô tả phòng trọ cho tin đăng sau bằng tiếng Việt:\n- Tiêu đề: {}\n- Loại: {}\n- Giá thuê: {}\n\
         - Diện tích: {} m²\n- Địa chỉ: {}\n- Tiện ích: {}\n\nYêu cầu:\n\
         1. Độ dài từ 80 đến 120 từ, giọng điệu thân thiện, rõ ràng, lịch sự.\n\
         2. CHỈ sử dụng các thông tin đã được cung cấp ở trên. Ghi giá đúng định dạng đã cho.\n\
         3. TUYỆT ĐỐI KHÔNG bịa khoảng cách tới trường, tiện ích không có, hay đặc điểm chưa được nêu (tốc độ mạng, an \
         ninh, thoáng mát, yên tĩnh, nội thất...).\n4. Kêu gọi người thuê liên hệ trực tiếp qua tin nhắn để xem phòng.",
        payload.get("title").map_or_else(String::new, |value| text(Some(value))),
        local::type_label(payload.get("type")).to_lowercase(),
        if price == 0 {
            "thỏa thuận".to_owned()
        } else {
            format!("{}/tháng", vnd(price))
        },
        given("area_m2").map_or_else(|| "không rõ".to_owned(), |value| text(Some(value))),
        if place.is_empty() {
            "không ghi".to_owned()
        } else {
            place.join(", ")
        },
        if amenities.is_empty() { "không ghi" } else { &amenities },
    );
    let schema = object(
        &json!({ "description": {
            "type": "STRING",
            "description": "Mô tả tin đăng phòng trọ bằng tiếng Việt dài từ 80 đến 120 từ",
        } }),
        &["description"],
    );
    let answer = generate(
        key,
        "Bạn là trợ lý viết tin đăng phòng trọ sinh viên chuyên nghiệp tại Việt Nam. Luôn trả lời dưới dạng JSON tuân \
         thủ schema được chỉ định.",
        json!([user(&prompt)]),
        schema,
        0.3,
    )
    .await;
    let written = parsed(answer)?.get("description")?.as_str()?.trim().to_owned();
    Some(json!({ "description": written }))
}

/// The verdict and range come from the ±10% rule; Gemini only writes tips and the message.
pub(super) async fn price_advice(key: &str, payload: &Value) -> Option<Value> {
    let mut facts = local::price_advice(payload).ok()?;
    let listing = payload.get("listing")?;
    let stats = payload.get("stats")?;
    let money = |value: Option<&Value>| vnd(int_or(value, 0));
    let amenities = strings(listing.get("amenities")).join(", ");
    let verdict = match facts.get("verdict").and_then(Value::as_str) {
        Some("high") => "cao hơn mặt bằng khu vực",
        Some("low") => "thấp hơn mặt bằng khu vực",
        _ => "hợp lý so với khu vực",
    };
    let prompt = format!(
        "Tin đăng: loại '{}', diện tích {} m², khu vực '{}', tiện ích: {}\n- Giá của tin: {}/tháng\n\
         - Thống kê {} tin tương tự trong cùng {}: thấp nhất {}, trung vị {}, cao nhất {}\n\
         - Kết luận đã tính sẵn (KHÔNG thay đổi): giá {verdict}; khoảng hợp lý {} - {}\n\nYêu cầu:\n\
         1. 'tips': 2-3 gợi ý ngắn, thiết thực cho sinh viên, phù hợp với kết luận trên (giá hợp lý hoặc thấp thì tập \
         trung kiểm tra chi phí phát sinh, không ép giá).\n\
         2. 'message': tin nhắn mẫu lịch sự sinh viên gửi chủ nhà, nêu con số cụ thể, xưng 'em' và gọi 'anh/chị'.\n\
         3. Chỉ dùng dữ liệu ở trên, không bịa thêm.",
        text(listing.get("type")),
        text(listing.get("area_m2")),
        text(listing.get("ward")),
        if amenities.is_empty() { "không ghi" } else { &amenities },
        money(listing.get("price")),
        stats.get("count").map_or_else(|| "0".into(), |count| text(Some(count))),
        if stats.get("scope").and_then(Value::as_str) == Some("city") {
            "thành phố (phường này chưa đủ tin)"
        } else {
            "phường"
        },
        money(stats.get("min")),
        money(stats.get("median")),
        money(stats.get("max")),
        money(facts.get("fair_min")),
        money(facts.get("fair_max")),
    );
    let schema = object(
        &json!({
            "tips": { "type": "ARRAY", "items": { "type": "STRING" }, "description": "2 đến 3 lời khuyên thương lượng giá" },
            "message": { "type": "STRING", "description": "Tin nhắn mẫu lịch sự gửi chủ nhà" },
        }),
        &["tips", "message"],
    );
    let answer = generate(
        key,
        "Bạn là chuyên gia tư vấn giá thuê trọ cho sinh viên Việt Nam. Bảo vệ quyền lợi sinh viên nhưng luôn tôn trọng \
         chủ nhà. Luôn trả về JSON đúng cấu trúc.",
        json!([user(&prompt)]),
        schema,
        0.3,
    )
    .await;
    let written = parsed(answer)?;
    let tips = written.get("tips")?.as_array()?;
    let tips: Vec<&str> = tips.iter().map(Value::as_str).collect::<Option<_>>()?;
    let message = written.get("message")?.as_str()?.trim();
    if tips.is_empty() || message.is_empty() {
        return None;
    }
    let fields = facts.as_object_mut()?;
    fields.insert(
        "tips".into(),
        json!(tips.iter().map(|tip| tip.trim()).take(3).collect::<Vec<_>>()),
    );
    fields.insert("message".into(), json!(message));
    Some(facts)
}

/// The local scores decide the order (same profiles, same order); Gemini only writes reasons.
pub(super) async fn roommates(key: &str, payload: &Value) -> Option<Value> {
    let mut ranked = local::roommates(payload);
    let candidates = payload.get("candidates")?.as_array()?;
    let profile = |id: &Value| candidates.iter().find(|candidate| candidate.get("id") == Some(id));
    let mut prompt = format!(
        "Người tìm bạn cùng phòng: {}\n\nCác ứng viên đã được xếp hạng (điểm 0-100 đã tính sẵn, KHÔNG thay đổi):\n",
        local::describe_profile(payload.get("requester")?)
    );
    let lines: Option<String> = ranked
        .get("results")?
        .as_array()?
        .iter()
        .map(|row| {
            let id = row.get("id")?;
            Some(format!(
                "- ID {} (điểm {}): {}\n",
                text(Some(id)),
                text(row.get("score")),
                local::describe_profile(profile(id)?)
            ))
        })
        .collect();
    prompt.push_str(&lines?);
    prompt.push_str(
        "\nYêu cầu: với MỖI ứng viên ở trên, viết 'reason' 1-2 câu tiếng Việt có dấu, xưng 'bạn', nêu điểm hợp cụ thể \
         nhất (ngân sách, giờ ngủ, sạch sẽ, thuốc lá, sở thích) và nếu có một điểm khác biệt đáng lưu ý thì nói nhẹ \
         nhàng. Chỉ dùng thông tin ở trên, không bịa. 'id' PHẢI thuộc danh sách.",
    );
    let answer = generate(
        key,
        "Bạn là trợ lý ghép bạn cùng phòng cho sinh viên. Viết ngắn, thân thiện, trung thực. Luôn trả về JSON đúng cấu \
         trúc.",
        json!([user(&prompt)]),
        reason_rows(
            "id",
            "ID của ứng viên",
            "Lý do tương thích ngắn gọn bằng tiếng Việt",
            "Lý do cho từng ứng viên",
        ),
        0.4,
    )
    .await;
    let written = parsed(answer)?;
    let reasons: Vec<(&Value, &str)> = written
        .get("results")?
        .as_array()?
        .iter()
        .filter_map(|row| {
            let id = row.get("id").filter(|id| profile(id).is_some())?;
            Some((id, row.get("reason")?.as_str()?.trim()))
        })
        .filter(|(_, reason)| !reason.is_empty())
        .collect();
    if reasons.is_empty() {
        return None;
    }
    for row in ranked.get_mut("results")?.as_array_mut()? {
        let id = row.get("id").cloned();
        let reason = reasons.iter().find(|(wanted, _)| Some(*wanted) == id.as_ref());
        if let (Some((_, reason)), Some(fields)) = (reason, row.as_object_mut()) {
            fields.insert("reason".into(), json!(reason));
        }
    }
    Some(ranked)
}
