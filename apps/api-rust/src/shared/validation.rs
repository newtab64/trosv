//! Laravel PHP's loose validation, so 422 bodies stay byte-identical to apps/api.
//! The framework's typed input rejects "12" for an integer and answers in English.

use std::collections::HashSet;

use laravel::db;
use serde_json::{Map, Value, json};

use super::errors::Failure;
use super::{lang, php};

pub(crate) type Input = Map<String, Value>;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Rule {
    Sometimes,
    Nullable,
    Required,
    Bail,
    Str,
    Int,
    Num,
    Bool,
    Array,
    Email,
    Confirmed,
    Min(f64),
    Max(f64),
    Between(f64, f64),
    In(&'static [&'static str]),
    /// Table whose `id` must exist. Only ever a literal from this codebase.
    Exists(&'static str),
    /// `users.email` must not be taken, ignoring case. Skipped once the field has an error.
    UniqueEmail,
    /// Not below another numeric field; carries its message.
    NotBelow(&'static str, &'static str),
}

use Rule::{
    Array, Bail, Between, Bool, Confirmed, Email, Exists, In, Int, Max, Min, NotBelow, Nullable, Num, Required,
    Sometimes, Str, UniqueEmail,
};

impl Rule {
    const fn name(self) -> &'static str {
        match self {
            Sometimes => "sometimes",
            Nullable => "nullable",
            Required => "required",
            Bail => "bail",
            Str => "string",
            Int => "integer",
            Num => "numeric",
            Bool => "boolean",
            Array => "array",
            Email => "email",
            Confirmed => "confirmed",
            Min(_) => "min",
            Max(_) => "max",
            Between(..) => "between",
            In(_) => "in",
            Exists(_) => "exists",
            UniqueEmail => "unique",
            NotBelow(..) => "not_below",
        }
    }
}

type Pairs = &'static [(&'static str, &'static str)];
pub(crate) type Rules = Vec<(&'static str, Vec<Rule>)>;

/// Ordered field => messages, rendered as Laravel's `{ message, errors }`.
#[derive(Debug, Default)]
pub(crate) struct Errors(Vec<(String, Vec<String>)>);

impl Errors {
    pub(crate) fn add(&mut self, field: &str, message: impl Into<String>) {
        match self.0.iter_mut().find(|(name, _)| name == field) {
            Some((_, messages)) => messages.push(message.into()),
            None => self.0.push((field.to_owned(), vec![message.into()])),
        }
    }

    pub(crate) fn has(&self, field: &str) -> bool {
        self.0.iter().any(|(name, _)| name == field)
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn body(&self) -> Value {
        let mut all = self.0.iter().flat_map(|(_, messages)| messages);
        let mut message = all.next().cloned().unwrap_or_default();
        match all.count() {
            0 => {}
            1 => message.push_str(" (and 1 more error)"),
            more => message = format!("{message} (and {more} more errors)"),
        }
        let errors: Map<String, Value> = self.0.iter().map(|(name, list)| (name.clone(), json!(list))).collect();
        json!({ "message": message, "errors": errors })
    }

    pub(crate) fn into_result(self) -> laravel::Result<()> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(Failure::Invalid(self.body()).into())
        }
    }
}

/// One failed field, as `ValidationException::withMessages`.
pub(crate) fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = Errors::default();
    errors.add(field, message);
    Failure::Invalid(errors.body()).into()
}

#[derive(Debug)]
pub(crate) struct Validator<'a> {
    pub(crate) input: &'a Input,
    pub(crate) rules: Rules,
    pub(crate) messages: Pairs,
    pub(crate) attributes: Pairs,
}

impl<'a> Validator<'a> {
    pub(crate) const fn new(input: &'a Input, rules: Rules) -> Self {
        Self {
            input,
            rules,
            messages: &[],
            attributes: &[],
        }
    }

    pub(crate) const fn messages(mut self, messages: Pairs) -> Self {
        self.messages = messages;
        self
    }

    pub(crate) const fn attributes(mut self, attributes: Pairs) -> Self {
        self.attributes = attributes;
        self
    }

    /// Validate, and return only the fields that have rules and were sent.
    pub(crate) async fn validate(self) -> laravel::Result<Input> {
        let errors = self.errors().await?;
        errors.into_result()?;
        Ok(self
            .rules
            .iter()
            .filter(|(field, _)| !field.contains('*'))
            .filter_map(|(field, _)| Some(((*field).to_owned(), self.input.get(*field)?.clone())))
            .collect())
    }

    pub(crate) async fn errors(&self) -> laravel::Result<Errors> {
        let mut errors = Errors::default();
        let known = self.existing().await?;

        for (pattern, rules) in &self.rules {
            for (path, value) in self.expand(pattern) {
                if value.is_none() && rules.iter().any(|each| matches!(each, Sometimes)) {
                    continue;
                }
                for rule in rules {
                    if !Self::applies(*rule, rules, value, &path, &errors) {
                        continue;
                    }
                    if !self.passes(*rule, rules, value, &path, &known).await? {
                        errors.add(&path, self.message(&path, pattern, *rule, rules));
                        if matches!(rule, Required) {
                            break;
                        }
                    }
                    if rules.iter().any(|each| matches!(each, Bail)) && errors.has(&path) {
                        break;
                    }
                }
            }
        }
        Ok(errors)
    }

    /// The rows that `Exists` rules ask for: one query per rule, however many ids were sent.
    async fn existing(&self) -> laravel::Result<HashSet<(&'static str, i64)>> {
        let mut known = HashSet::new();
        for (pattern, rules) in &self.rules {
            for rule in rules {
                let Exists(table) = *rule else { continue };
                let ids: Vec<i64> = self
                    .expand(pattern)
                    .into_iter()
                    .filter_map(|(_, value)| to_int(value?))
                    .collect();
                if ids.is_empty() {
                    continue;
                }
                let sql = format!(
                    "SELECT id FROM {table} WHERE id IN (SELECT value::bigint FROM jsonb_array_elements_text($1::jsonb))"
                );
                let rows = db::default_connection()?
                    .query(db::sqlx::AssertSqlSafe(sql))
                    .bind(json!(ids))
                    .select_as::<(i64,)>()
                    .await?;
                known.extend(rows.into_iter().map(|(id,)| (table, id)));
            }
        }
        Ok(known)
    }

    /// `history.*.role` => one entry per item. An absent list or a non-list yields nothing.
    fn expand(&self, pattern: &str) -> Vec<(String, Option<&'a Value>)> {
        let Some((head, tail)) = pattern.split_once(".*") else {
            return vec![(pattern.to_owned(), self.input.get(pattern))];
        };
        let entries: Vec<(String, &'a Value)> = match self.input.get(head) {
            Some(Value::Array(items)) => items.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect(),
            Some(Value::Object(items)) => items.iter().map(|(k, v)| (k.clone(), v)).collect(),
            _ => Vec::new(),
        };
        entries
            .into_iter()
            .map(|(key, item)| {
                tail.strip_prefix('.').map_or_else(
                    || (format!("{head}.{key}"), Some(item)),
                    |child| (format!("{head}.{key}.{child}"), item.get(child)),
                )
            })
            .collect()
    }

    fn applies(rule: Rule, rules: &[Rule], value: Option<&Value>, path: &str, errors: &Errors) -> bool {
        match rule {
            Sometimes | Nullable | Bail => return false,
            Required => return true,
            Exists(_) | UniqueEmail if errors.has(path) => return false,
            _ => {}
        }
        match value {
            None => false,
            Some(Value::String(text)) if text.trim().is_empty() => false,
            Some(Value::Null) => !rules.iter().any(|each| matches!(each, Nullable)),
            _ => true,
        }
    }

    async fn passes(
        &self,
        rule: Rule,
        rules: &[Rule],
        value: Option<&Value>,
        path: &str,
        known: &HashSet<(&'static str, i64)>,
    ) -> laravel::Result<bool> {
        let value = value.unwrap_or(&Value::Null);
        Ok(match rule {
            Required => match value {
                Value::Null => false,
                Value::String(text) => !text.trim().is_empty(),
                Value::Array(items) => !items.is_empty(),
                Value::Object(items) => !items.is_empty(),
                _ => true,
            },
            Str => value.is_string(),
            Int => to_int(value).is_some(),
            Num => to_num(value).is_some(),
            Bool => to_bool(value).is_some(),
            Array => value.is_array() || value.is_object(),
            Email => value.as_str().is_some_and(is_email),
            Confirmed => self.input.get(&format!("{path}_confirmation")) == Some(value),
            Min(min) => size(value, rules) >= min,
            Max(max) => size(value, rules) <= max,
            Between(min, max) => (min..=max).contains(&size(value, rules)),
            In(allowed) => scalar(value).is_some_and(|text| allowed.contains(&text.as_str())),
            Exists(table) => to_int(value).is_some_and(|id| known.contains(&(table, id))),
            UniqueEmail => {
                let email = scalar(value).unwrap_or_default().to_lowercase();
                db::query!("SELECT id FROM users WHERE email = {email}")
                    .scalar::<i64>()
                    .await?
                    .is_none()
            }
            NotBelow(other, _) => match (to_num(value), self.input.get(other).and_then(to_num)) {
                (Some(value), Some(min)) => value.trunc() >= min.trunc(),
                _ => true,
            },
            Sometimes | Nullable | Bail => true,
        })
    }

    fn message(&self, path: &str, pattern: &str, rule: Rule, rules: &[Rule]) -> String {
        if let NotBelow(_, message) = rule {
            return message.to_owned();
        }
        let name = rule.name();
        let exact = format!("{path}.{name}");
        let inline = [exact.as_str(), name, path].into_iter().find_map(|key| {
            self.messages
                .iter()
                .find(|(source, _)| wildcard(source, key))
                .map(|(_, text)| *text)
        });

        let template = inline.or_else(|| find(lang::CUSTOM, &exact)).unwrap_or_else(|| {
            let numeric = rules.iter().any(|each| matches!(each, Int | Num));
            let kind = if numeric {
                "numeric"
            } else if rules.iter().any(|each| matches!(each, Array)) {
                "array"
            } else {
                "string"
            };
            find(lang::MESSAGES, &format!("{name}.{kind}"))
                .or_else(|| find(lang::MESSAGES, name))
                .unwrap_or(name)
        });

        let attribute = [path, pattern]
            .into_iter()
            .find_map(|key| find(self.attributes, key))
            .or_else(|| [path, pattern].into_iter().find_map(|key| find(lang::ATTRIBUTES, key)))
            .map_or_else(
                || {
                    if pattern.contains('*') {
                        path.to_owned()
                    } else {
                        path.replace('_', " ")
                    }
                },
                str::to_owned,
            );

        let (min, max) = match rule {
            Min(min) => (min, 0.0),
            Max(max) => (0.0, max),
            Between(min, max) => (min, max),
            _ => (0.0, 0.0),
        };
        template
            .replace(":attribute", &attribute)
            .replace(":min", &min.to_string())
            .replace(":max", &max.to_string())
    }
}

fn find(pairs: Pairs, key: &str) -> Option<&'static str> {
    pairs.iter().find(|(name, _)| *name == key).map(|(_, text)| *text)
}

/// `a.*` matches any one segment after `a.`, a rule name included, as in Laravel.
fn wildcard(source: &str, key: &str) -> bool {
    source.split('.').count() == key.split('.').count()
        && source
            .split('.')
            .zip(key.split('.'))
            .all(|(source, key)| source == "*" || source == key)
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(true) => Some("1".to_owned()),
        Value::Bool(false) | Value::Null => Some(String::new()),
        _ => None,
    }
}

/// A validated list of ids, which PHP also accepts as `a[key]=1`.
pub(crate) fn to_ids(value: Option<&Value>) -> Option<Vec<i64>> {
    match value {
        Some(Value::Array(ids)) => Some(ids.iter().filter_map(to_int).collect()),
        Some(Value::Object(ids)) => Some(ids.values().filter_map(to_int).collect()),
        _ => None,
    }
}

/// `filter_var(FILTER_VALIDATE_INT)`: no leading zeros, no decimals.
pub(crate) fn to_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|float| float.fract().abs() <= 0.0 && float.abs() < 1e15)
                .map(php::whole)
        }),
        Value::Bool(true) => Some(1),
        Value::String(text) => {
            let text = text.trim();
            let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
            if digits.len() > 1 && digits.starts_with('0') {
                return None;
            }
            text.parse().ok()
        }
        _ => None,
    }
}

/// `is_numeric`.
pub(crate) fn to_num(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let text = text.trim();
            let numeric = text
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E'));
            text.parse().ok().filter(|_| numeric)
        }
        _ => None,
    }
}

pub(crate) fn to_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => match number.as_i64() {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
        Value::String(text) => match text.as_str() {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        },
        _ => None,
    }
}

fn count(items: usize) -> f64 {
    u32::try_from(items).map_or(f64::INFINITY, f64::from)
}

fn size(value: &Value, rules: &[Rule]) -> f64 {
    if rules.iter().any(|each| matches!(each, Int | Num))
        && let Some(number) = to_num(value)
    {
        return number;
    }
    match value {
        Value::Array(items) => count(items.len()),
        Value::Object(items) => count(items.len()),
        other => count(scalar(other).unwrap_or_default().chars().count()),
    }
}

/// shortcut: covers the dot-atom addresses people register with, not RFC 5322 quoted
/// local parts or comments; port egulias/email-validator if those must be accepted.
fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.rsplit_once('@') else {
        return false;
    };
    let atom = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| !c.is_ascii() || c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c))
    };
    let label = |part: &str| {
        !part.is_empty()
            && part.len() <= 63
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part
                .chars()
                .all(|c| !c.is_ascii() || c.is_ascii_alphanumeric() || c == '-')
    };
    text.len() <= 254 && local.len() <= 64 && local.split('.').all(atom) && domain.split('.').all(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_match_phps_filter_var() {
        assert_eq!(to_int(&json!("12")), Some(12));
        assert_eq!(to_int(&json!("012")), None);
        assert_eq!(to_int(&json!("1.5")), None);
        assert_eq!(to_int(&json!(1.0)), Some(1));
        assert_eq!(to_int(&json!([1])), None);
    }

    #[test]
    fn emails() {
        assert!(is_email("a.b+c@email.com"));
        assert!(is_email("a@localhost"));
        assert!(!is_email("a..b@email.com"));
        assert!(!is_email("a b@email.com"));
        assert!(!is_email("email.com"));
    }

    #[test]
    fn summary_counts_the_other_messages() {
        let mut errors = Errors::default();
        errors.add("a", "Một");
        errors.add("b", "Hai");
        assert_eq!(errors.body()["message"], "Một (and 1 more error)");
        errors.add("b", "Ba");
        assert_eq!(errors.body()["message"], "Một (and 2 more errors)");
    }
}
