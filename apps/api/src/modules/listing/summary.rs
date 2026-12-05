use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::shared::paginate::Page;
use crate::shared::sql::{self, Bind, bind_all};
use crate::shared::{files, php};

#[derive(db::FromRow)]
pub(crate) struct Summary {
    id: i64,
    title: String,
    kind: String,
    price: i32,
    area_m2: f64,
    address: String,
    latitude: f64,
    longitude: f64,
    status: String,
    ward_id: i64,
    ward: String,
    city_id: i64,
    city: String,
    cover: Option<String>,
    avg_rating: Option<f64>,
    reviews_count: i64,
    distance_km: Option<f64>,
    is_favorited: bool,
}

impl Summary {
    pub(crate) fn resource(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "type": self.kind,
            "price": self.price,
            "area_m2": php::float(self.area_m2),
            "address": self.address,
            "latitude": php::float(self.latitude),
            "longitude": php::float(self.longitude),
            "status": self.status,
            "ward": {
                "id": self.ward_id,
                "name": self.ward,
                "city": { "id": self.city_id, "name": self.city },
            },
            "cover_image": self.cover.as_deref().map(files::public_url),
            "avg_rating": self.avg_rating.map(php::float),
            "reviews_count": self.reviews_count,
            "distance_km": self.distance_km.map(php::float),
            "is_favorited": self.is_favorited,
        })
    }
}

/// What to look for. `$1` is always the student whose favorites show as hearts (0 for none).
#[derive(Debug)]
pub(crate) struct Search {
    pub(crate) binds: Vec<Bind>,
    /// SQL for the distance to the chosen school.
    pub(crate) distance: Option<String>,
    pub(crate) joins: &'static str,
    pub(crate) filter: String,
    pub(crate) order: String,
}

const TABLES: &str = "listings l JOIN wards w ON w.id = l.ward_id JOIN cities c ON c.id = w.city_id";

impl Search {
    fn select(&self) -> String {
        let distance = self.distance.as_deref().unwrap_or("NULL");
        format!(
            "SELECT l.id, l.title, l.type AS kind, l.price, l.area_m2::float8 AS area_m2, l.address,
                l.latitude::float8 AS latitude, l.longitude::float8 AS longitude, l.status,
                w.id AS ward_id, w.name AS ward, c.id AS city_id, c.name AS city,
                (SELECT i.path FROM listing_images i WHERE i.listing_id = l.id ORDER BY i.id LIMIT 1) AS cover,
                (SELECT round(avg(r.listing_rating), 1)::float8 FROM reviews r
                 WHERE r.listing_id = l.id) AS avg_rating,
                (SELECT count(*) FROM reviews r WHERE r.listing_id = l.id) AS reviews_count,
                round(({distance})::numeric, 2)::float8 AS distance_km,
                EXISTS (SELECT 1 FROM favorites f WHERE f.listing_id = l.id AND f.user_id = $1) AS is_favorited
             FROM {TABLES} {} WHERE {}",
            self.joins, self.filter
        )
    }

    /// The count names `$1` too, so both statements take the same binds.
    pub(crate) async fn page(&self, page: &Page) -> laravel::Result<Json<Value>> {
        let count = format!(
            "SELECT count(*) FROM {TABLES} {} WHERE $1::bigint IS NOT NULL AND {}",
            self.joins, self.filter
        );
        let total = bind_all(sql::query(count)?, &self.binds)
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let rows = format!(
            "{} ORDER BY {} LIMIT {} OFFSET {}",
            self.select(),
            self.order,
            page.size,
            page.offset()
        );
        let rows = bind_all(sql::query(rows)?, &self.binds).select_as::<Summary>().await?;
        Ok(Json(page.envelope(
            &rows.iter().map(Summary::resource).collect::<Vec<_>>(),
            total,
        )))
    }
}

pub(crate) async fn find_summary(id: i64, viewer: i64) -> laravel::Result<Option<Summary>> {
    let search = Search {
        binds: vec![Bind::Int(viewer), Bind::Int(id)],
        distance: None,
        joins: "",
        filter: "l.id = $2".to_owned(),
        order: String::new(),
    };
    let rows = bind_all(sql::query(search.select())?, &search.binds);
    Ok(rows.select_as::<Summary>().await?.into_iter().next())
}
