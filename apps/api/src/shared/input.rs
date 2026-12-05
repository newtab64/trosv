use laravel::http::Request;
use laravel::validation::{ValidatesRequest, ValidationError};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::validation::Input;

/// PHP's `$request->all()` without files: the query string, overridden by the body.
/// The framework's `parse` reads only the body.
pub(crate) fn all(request: &Request) -> laravel::Result<Input> {
    let mut input = query(request);
    let body = request.parse::<Value>()?;
    if let Value::Object(body) = body {
        input.extend(body);
    }
    Ok(input)
}

/// A form of uploaded files; `None` when the request's fields are not files.
/// A file that could not be read is an error, not a missing file.
pub(crate) async fn files<T: DeserializeOwned + ValidatesRequest + Send>(
    request: &Request,
) -> laravel::Result<Option<T>> {
    match request.validate::<T>().await {
        Ok(form) => Ok(Some(form)),
        Err(ValidationError::Invalid(_)) => Ok(None),
        Err(ValidationError::Failed(error)) => Err(error),
    }
}

/// Trimmed values, blank as null; `a[]=1` is a list and `a[k]=1` an object, one level deep.
pub(crate) fn query(request: &Request) -> Input {
    parse_query(request.uri().query().unwrap_or_default())
}

fn parse_query(query: &str) -> Input {
    let mut input = Input::new();
    for (key, raw) in form_urlencoded::parse(query.as_bytes()) {
        let trimmed = raw.trim();
        let value = if trimmed.is_empty() {
            Value::Null
        } else {
            Value::from(trimmed)
        };
        let Some((name, rest)) = key.split_once('[') else {
            input.insert(key.into_owned(), value);
            continue;
        };
        let slot = input.entry(name).or_insert_with(|| Value::Array(Vec::new()));
        let index = rest.trim_end_matches(']');
        match slot {
            Value::Array(items) if index.is_empty() || index.parse() == Ok(items.len()) => items.push(value),
            Value::Array(items) => {
                let mut object: Input = std::mem::take(items)
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| (i.to_string(), v))
                    .collect();
                object.insert(index.to_owned(), value);
                *slot = Value::Object(object);
            }
            Value::Object(object) => {
                let next = if index.is_empty() {
                    object.len().to_string()
                } else {
                    index.to_owned()
                };
                object.insert(next, value);
            }
            _ => *slot = Value::Array(vec![value]),
        }
    }
    input
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn query_strings_match_php() {
        let input = parse_query("q=+a%20b+&x=&ids[]=1&ids[]=2&m[k]=v&p=1&p=2");
        assert_eq!(
            Value::Object(input),
            json!({"q": "a b", "x": null, "ids": ["1", "2"], "m": {"k": "v"}, "p": "2"})
        );
    }
}
