//! The JSON Schema subset Folio uses for constrained output, and a validator for it.
//!
//! llama-server turns a schema into a grammar so the model can only produce matching text, but
//! model output is untrusted (Stage 1): every answer is parsed and validated here too. Schemas are
//! limited to a subset that both sides understand the same way; anything else is refused before a
//! request is sent, so the grammar and the check can never disagree about what is allowed.
//!
//! Supported: `type` (object, array, string, integer, number, boolean, null), `properties`,
//! `required`, `additionalProperties: false`, `items`, `enum` (of strings), `minItems`,
//! `maxItems`, `minLength`, `maxLength`, `minimum`, `maximum`, `description`.

use serde_json::Value;

const KEYS: &[&str] = &[
    "type",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "enum",
    "minItems",
    "maxItems",
    "minLength",
    "maxLength",
    "minimum",
    "maximum",
    "description",
];

/// Check that `schema` stays within the supported subset.
pub fn check_schema(schema: &Value) -> Result<(), String> {
    check_at(schema, "$", 0)
}

fn check_at(s: &Value, at: &str, depth: u32) -> Result<(), String> {
    if depth > 16 {
        return Err(format!("{at}: nested too deeply"));
    }
    let o = s
        .as_object()
        .ok_or_else(|| format!("{at}: a schema must be an object"))?;
    for k in o.keys() {
        if !KEYS.contains(&k.as_str()) {
            return Err(format!("{at}: \"{k}\" is not supported"));
        }
    }
    let ty = o
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{at}: needs a single \"type\""))?;
    match ty {
        "object" => {
            if o.get("additionalProperties") != Some(&Value::Bool(false)) {
                return Err(format!("{at}: objects must set \"additionalProperties\": false"));
            }
            let props = o
                .get("properties")
                .and_then(Value::as_object)
                .ok_or_else(|| format!("{at}: objects need \"properties\""))?;
            for (k, v) in props {
                check_at(v, &format!("{at}.{k}"), depth + 1)?;
            }
            if let Some(req) = o.get("required") {
                let req = req
                    .as_array()
                    .ok_or_else(|| format!("{at}: \"required\" must be a list"))?;
                for r in req {
                    let r = r
                        .as_str()
                        .ok_or_else(|| format!("{at}: \"required\" lists names"))?;
                    if !props.contains_key(r) {
                        return Err(format!("{at}: \"{r}\" is required but not described"));
                    }
                }
            }
        }
        "array" => check_at(
            o.get("items")
                .ok_or_else(|| format!("{at}: arrays need \"items\""))?,
            &format!("{at}[]"),
            depth + 1,
        )?,
        "string" => {
            if let Some(e) = o.get("enum") {
                let e = e
                    .as_array()
                    .ok_or_else(|| format!("{at}: \"enum\" must be a list"))?;
                if e.is_empty() || !e.iter().all(Value::is_string) {
                    return Err(format!("{at}: \"enum\" lists strings"));
                }
            }
        }
        "integer" | "number" | "boolean" | "null" => {}
        t => return Err(format!("{at}: type \"{t}\" is not supported")),
    }
    if o.contains_key("enum") && ty != "string" {
        return Err(format!("{at}: \"enum\" is only supported on strings"));
    }
    Ok(())
}

/// Validate `v` against `schema` (which passed [`check_schema`]). The first problem is returned.
pub fn validate(schema: &Value, v: &Value) -> Result<(), String> {
    validate_at(schema, v, "$")
}

fn num(o: &serde_json::Map<String, Value>, k: &str) -> Option<f64> {
    o.get(k).and_then(Value::as_f64)
}

fn validate_at(s: &Value, v: &Value, at: &str) -> Result<(), String> {
    let o = s.as_object().ok_or_else(|| format!("{at}: bad schema"))?;
    let ty = o.get("type").and_then(Value::as_str).unwrap_or("");
    match (ty, v) {
        ("object", Value::Object(m)) => {
            let props = o
                .get("properties")
                .and_then(Value::as_object)
                .ok_or_else(|| format!("{at}: bad schema"))?;
            for k in m.keys() {
                if !props.contains_key(k) {
                    return Err(format!("{at}: unexpected field \"{k}\""));
                }
            }
            for r in o.get("required").and_then(Value::as_array).into_iter().flatten() {
                if let Some(r) = r.as_str() {
                    if !m.contains_key(r) {
                        return Err(format!("{at}: missing \"{r}\""));
                    }
                }
            }
            for (k, sub) in props {
                if let Some(x) = m.get(k) {
                    validate_at(sub, x, &format!("{at}.{k}"))?;
                }
            }
        }
        ("array", Value::Array(a)) => {
            let n = a.len() as f64;
            if num(o, "minItems").is_some_and(|m| n < m) || num(o, "maxItems").is_some_and(|m| n > m) {
                return Err(format!("{at}: {} items is outside the allowed range", a.len()));
            }
            let items = o.get("items").ok_or_else(|| format!("{at}: bad schema"))?;
            for (i, x) in a.iter().enumerate() {
                validate_at(items, x, &format!("{at}[{i}]"))?;
            }
        }
        ("string", Value::String(s)) => {
            let n = s.chars().count() as f64;
            if num(o, "minLength").is_some_and(|m| n < m) || num(o, "maxLength").is_some_and(|m| n > m) {
                return Err(format!("{at}: length {n} is outside the allowed range"));
            }
            if let Some(e) = o.get("enum").and_then(Value::as_array) {
                if !e.iter().any(|x| x.as_str() == Some(s)) {
                    return Err(format!("{at}: \"{s}\" is not one of the allowed values"));
                }
            }
        }
        ("integer", Value::Number(n)) if n.is_i64() || n.is_u64() => range(o, n.as_f64(), at)?,
        ("number", Value::Number(n)) => range(o, n.as_f64(), at)?,
        ("boolean", Value::Bool(_)) | ("null", Value::Null) => {}
        _ => return Err(format!("{at}: expected {ty}")),
    }
    Ok(())
}

fn range(o: &serde_json::Map<String, Value>, x: Option<f64>, at: &str) -> Result<(), String> {
    let x = x.ok_or_else(|| format!("{at}: not a number"))?;
    if num(o, "minimum").is_some_and(|m| x < m) || num(o, "maximum").is_some_and(|m| x > m) {
        return Err(format!("{at}: {x} is outside the allowed range"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn finding() -> Value {
        json!({
            "type": "object", "additionalProperties": false, "required": ["claim", "quotes", "confidence"],
            "properties": {
                "claim": {"type": "string", "minLength": 1, "maxLength": 300},
                "quotes": {"type": "array", "maxItems": 3, "items": {"type": "string"}},
                "confidence": {"type": "string", "enum": ["low", "medium", "high"]},
                "page": {"type": "integer", "minimum": 1}
            }
        })
    }

    #[test]
    fn the_subset_is_checked() {
        check_schema(&finding()).expect("supported");
        assert!(
            check_schema(&json!({"type": "object", "properties": {}})).is_err(),
            "open objects refused"
        );
        assert!(
            check_schema(&json!({"type": "string", "pattern": "a+"})).is_err(),
            "pattern unsupported"
        );
        assert!(
            check_schema(&json!({"type": ["string", "null"]})).is_err(),
            "type unions unsupported"
        );
        assert!(check_schema(
            &json!({"type": "object", "additionalProperties": false, "properties": {}, "required": ["x"]})
        )
        .is_err());
    }

    #[test]
    fn values_are_validated() {
        let s = finding();
        validate(&s, &json!({"claim": "c", "quotes": ["q"], "confidence": "low"})).expect("ok");
        validate(
            &s,
            &json!({"claim": "c", "quotes": [], "confidence": "high", "page": 3}),
        )
        .expect("ok");
        for bad in [
            json!({"claim": "c", "quotes": [], "confidence": "certain"}),
            json!({"claim": "", "quotes": [], "confidence": "low"}),
            json!({"claim": "c", "quotes": ["a", "b", "c", "d"], "confidence": "low"}),
            json!({"claim": "c", "confidence": "low"}),
            json!({"claim": "c", "quotes": [], "confidence": "low", "extra": 1}),
            json!({"claim": "c", "quotes": [], "confidence": "low", "page": 0}),
            json!({"claim": "c", "quotes": [], "confidence": "low", "page": 1.5}),
            json!([1, 2]),
        ] {
            assert!(validate(&s, &bad).is_err(), "{bad}");
        }
    }
}
