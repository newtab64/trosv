use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

use super::detail::favorites_of;
use super::{Search, TYPES};
use crate::modules::auth::viewer;
use crate::shared::input;
use crate::shared::paginate::Page;
use crate::shared::sql::Bind;
use crate::shared::validation::{
    Input,
    Rule::{Array, Exists, In, Int, Max, Min, NotBelow, Nullable, Num, Str},
    Validator, invalid, to_ids, to_int, to_num,
};

/// Great-circle distance in SQL, as PHP's `GeoQuery`. Literals, so the count query can share the binds.
fn distance(lat: f64, lng: f64) -> String {
    format!(
        "6371 * ACOS(LEAST(1, COS(RADIANS({lat}::float8)) * COS(RADIANS(l.latitude)) * \
         COS(RADIANS(l.longitude) - RADIANS({lng}::float8)) + \
         SIN(RADIANS({lat}::float8)) * SIN(RADIANS(l.latitude))))"
    )
}

async fn validated(request: &Request) -> laravel::Result<Input> {
    Validator::new(
        &input::all(request)?,
        vec![
            ("price_min", vec![Nullable, Int, Min(0.0)]),
            (
                "price_max",
                vec![
                    Nullable,
                    Int,
                    Min(0.0),
                    NotBelow("price_min", "Giá tối đa phải lớn hơn hoặc bằng giá tối thiểu."),
                ],
            ),
            ("ward_id", vec![Nullable, Int, Exists("wards")]),
            ("city_id", vec![Nullable, Int, Exists("cities")]),
            ("type", vec![Nullable, In(TYPES)]),
            ("amenity_ids", vec![Nullable, Array]),
            ("amenity_ids.*", vec![Int, Exists("amenities")]),
            ("max_km", vec![Nullable, Num, Min(0.0), Max(500.0)]),
            (
                "sort",
                vec![
                    Nullable,
                    In(&["newest", "price_asc", "price_desc", "distance", "rating"]),
                ],
            ),
            ("page", vec![Nullable, Int, Min(1.0)]),
            ("per_page", vec![Nullable, Int, Min(1.0), Max(50.0)]),
            ("q", vec![Nullable, Str, Max(200.0)]),
            ("school_id", vec![Nullable, Int, Exists("schools")]),
        ],
    )
    .messages(&[
        ("integer", ":attribute phải là số nguyên."),
        ("numeric", ":attribute phải là số."),
        ("string", ":attribute phải là chuỗi."),
        ("array", ":attribute phải là một mảng."),
        ("exists", ":attribute không tồn tại."),
        ("in", ":attribute không hợp lệ."),
    ])
    .attributes(&[
        ("price_min", "Giá tối thiểu"),
        ("price_max", "Giá tối đa"),
        ("ward_id", "Quận"),
        ("type", "Loại tin"),
        ("amenity_ids", "Tiện ích"),
        ("max_km", "Bán kính (km)"),
        ("sort", "Sắp xếp"),
        ("page", "Trang"),
        ("per_page", "Số tin mỗi trang"),
        ("q", "Từ khóa"),
        ("school_id", "Trường"),
    ])
    .validate()
    .await
}

pub(crate) async fn index(request: Request) -> laravel::Result<Json<Value>> {
    let data = validated(&request).await?;

    let int = |key: &str| data.get(key).and_then(to_int);
    let text = |key: &str| data.get(key).and_then(Value::as_str);
    let max_km = data.get("max_km").and_then(to_num);
    let school = int("school_id");
    let sort = text("sort").unwrap_or("newest");
    if (max_km.is_some() || sort == "distance") && school.is_none() {
        return Err(invalid(
            "school_id",
            "Cần cung cấp school_id khi dùng max_km hoặc sort=distance.",
        ));
    }

    let user = viewer(&request).await?;
    let mut binds = vec![Bind::Int(favorites_of(user.as_ref()))];
    let mut push = |bind: Bind| {
        binds.push(bind);
        format!("${}", binds.len())
    };

    let mut filters = vec!["l.status = 'available'".to_owned()];
    if let Some(q) = text("q").filter(|q| *q != "0") {
        let escaped = q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let p = push(Bind::Text(format!("%{escaped}%")));
        filters.push(format!("(l.title ILIKE {p} OR l.address ILIKE {p})"));
    }
    for (key, clause) in [
        ("price_min", "l.price >="),
        ("price_max", "l.price <="),
        ("ward_id", "l.ward_id ="),
        ("city_id", "w.city_id ="),
    ] {
        if let Some(value) = int(key) {
            filters.push(format!("{clause} {}", push(Bind::Int(value))));
        }
    }
    if let Some(kind) = text("type") {
        filters.push(format!("l.type = {}", push(Bind::Text(kind.to_owned()))));
    }
    let mut amenities = to_ids(data.get("amenity_ids")).unwrap_or_default();
    amenities.sort_unstable();
    amenities.dedup();
    for id in amenities {
        filters.push(format!(
            "EXISTS (SELECT 1 FROM amenity_listing al WHERE al.listing_id = l.id AND al.amenity_id = {})",
            push(Bind::Int(id))
        ));
    }
    let mut km = None;
    if let Some(school) = school {
        let row =
            db::query!("SELECT latitude::float8 AS lat, longitude::float8 AS lng FROM schools WHERE id = {school}")
                .select_as::<(f64, f64)>()
                .await?;
        if let Some((lat, lng)) = row.into_iter().next() {
            let expression = distance(lat, lng);
            if let Some(max) = max_km {
                filters.push(format!("{expression} <= {}", push(Bind::Float(max))));
            }
            km = Some(expression);
        }
    }
    let order = match sort {
        "price_asc" => "l.price, ".to_owned(),
        "price_desc" => "l.price DESC, ".to_owned(),
        "distance" => km.as_ref().map(|km| format!("{km}, ")).unwrap_or_default(),
        "rating" => {
            "(SELECT avg(r.listing_rating) FROM reviews r WHERE r.listing_id = l.id) DESC NULLS LAST, ".to_owned()
        }
        _ => String::new(),
    };

    let page = Page {
        number: int("page").unwrap_or(1),
        size: int("per_page").unwrap_or(12),
    };
    Search {
        binds,
        distance: km,
        joins: "",
        filter: filters.join(" AND "),
        order: format!("{order}l.id DESC"),
    }
    .page(&page)
    .await
}
