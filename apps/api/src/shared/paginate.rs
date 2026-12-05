use serde_json::{Value, json};

use super::validation::{
    Input,
    Rule::{Bail, Int, Max, Min},
    Validator, to_int,
};

#[derive(Debug)]
pub(crate) struct Page {
    pub(crate) number: i64,
    pub(crate) size: i64,
}

impl Page {
    /// `?page=` falls back to 1 like Laravel's paginator; a bad `?per_page=` is a 422.
    pub(crate) async fn from_query(query: &Input) -> laravel::Result<Self> {
        let size = match query.get("per_page") {
            None | Some(Value::Null) => 12,
            Some(value) => {
                Validator::new(query, vec![("per_page", vec![Bail, Int, Min(1.0), Max(50.0)])])
                    .messages(&[
                        ("per_page.integer", ":attribute phải là số nguyên."),
                        ("per_page.min", ":attribute tối thiểu là 1."),
                        ("per_page.max", ":attribute tối đa là 50."),
                    ])
                    .attributes(&[("per_page", "Số tin mỗi trang")])
                    .validate()
                    .await?;
                to_int(value).unwrap_or(12)
            }
        };
        let number = query
            .get("page")
            .and_then(to_int)
            .filter(|page| *page >= 1)
            .unwrap_or(1);
        Ok(Self { number, size })
    }

    pub(crate) const fn offset(&self) -> i64 {
        self.number.saturating_sub(1).saturating_mul(self.size)
    }

    pub(crate) fn envelope(&self, data: &[Value], total: i64) -> Value {
        json!({
            "data": data,
            "meta": {
                "current_page": self.number,
                "last_page": total.saturating_add(self.size.saturating_sub(1)).checked_div(self.size).unwrap_or(1).max(1),
                "per_page": self.size,
                "total": total,
            },
        })
    }
}
