use laravel::db::{self, AnyQuery};
use serde_json::Value;

/// Laravel PHP stores timestamps as UTC, cut to whole seconds.
pub(crate) const NOW: &str = "date_trunc('second', timezone('utc', now()))";

/// SQL assembled from this codebase's own fragments; values go through `bind`.
pub(crate) fn query(sql: String) -> laravel::Result<AnyQuery<'static>> {
    Ok(db::default_connection()?.query(db::sqlx::AssertSqlSafe(sql)))
}

/// Carbon's `toISOString()`.
pub(crate) fn iso(column: &str) -> String {
    format!(r#"to_char({column}, 'YYYY-MM-DD"T"HH24:MI:SS".000000Z"')"#)
}

/// A value bound to a query built at run time.
#[derive(Debug, Clone)]
pub(crate) enum Bind {
    Int(i64),
    Float(f64),
    Text(String),
}

pub(crate) fn bind_all(mut query: AnyQuery<'static>, binds: &[Bind]) -> AnyQuery<'static> {
    for bind in binds {
        query = match bind {
            Bind::Int(value) => query.bind(*value),
            Bind::Float(value) => query.bind(*value),
            Bind::Text(value) => query.bind(value.clone()),
        };
    }
    query
}

/// The single JSON column of the first row.
pub(crate) async fn one(query: AnyQuery<'static>) -> laravel::Result<Option<Value>> {
    Ok(query.select_as::<Value>().await?.into_iter().next())
}
