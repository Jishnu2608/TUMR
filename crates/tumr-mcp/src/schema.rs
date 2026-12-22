//! CON-013: keeps a structured answer true to its tool's `outputSchema`. Strict clients (Grok
//! Build) throw a whole answer away when one value has another type than promised, so the agent
//! loses the tool. Such a value is left out here; the text answer keeps everything.

use serde_json::Value;

/// Removes what breaks `schema` from `v`; returns the places, for the log. Only the parts of
/// JSON Schema that `tools::output_schema` uses.
pub fn fit(v: &mut Value, schema: &Value) -> Vec<String> {
    let mut left_out = Vec::new();
    keep(v, schema, "", &mut left_out);
    left_out
}

/// Whether `v` fits after its broken parts were taken out.
fn keep(v: &mut Value, schema: &Value, at: &str, left_out: &mut Vec<String>) -> bool {
    if let Some(any) = schema["anyOf"].as_array() {
        // the kind decides; inside, broken parts are taken out as everywhere
        return any
            .iter()
            .find(|s| kind_fits(v, s))
            .is_some_and(|s| keep(v, s, at, left_out));
    }
    if !kind_fits(v, schema) {
        return false;
    }
    if let Some(allowed) = schema["enum"].as_array() {
        if !v.is_null() && !allowed.contains(v) {
            return false;
        }
    }
    match v {
        Value::Object(o) => o.retain(|k, x| {
            let Some(s) = schema["properties"].get(k) else {
                return true; // more fields than the schema names are allowed
            };
            let place = format!("{at}.{k}");
            let ok = keep(x, s, &place, left_out);
            if !ok {
                left_out.push(place);
            }
            ok
        }),
        Value::Array(a) if schema.get("items").is_some() => a.retain_mut(|x| {
            let place = format!("{at}[]");
            let ok = keep(x, &schema["items"], &place, left_out);
            if !ok {
                left_out.push(place);
            }
            ok
        }),
        _ => {}
    }
    true
}

fn kind_fits(v: &Value, schema: &Value) -> bool {
    let one = |t: &Value| match t.as_str() {
        Some("null") => v.is_null(),
        Some("boolean") => v.is_boolean(),
        Some("integer") => v.is_i64() || v.is_u64(),
        Some("number") => v.is_number(),
        Some("string") => v.is_string(),
        Some("array") => v.is_array(),
        Some("object") => v.is_object(),
        _ => true,
    };
    match &schema["type"] {
        Value::Array(types) => types.iter().any(one),
        t => one(t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Real answers of a running app on 2026-12-23, checked with Grok Build 3.35.4.
    #[test]
    fn the_real_answer_of_runtime_status_fits_whole() {
        let schema = crate::tools::output_schema("runtime_status");
        for last in [
            json!("reloaded (full) in 8023 ms"),
            json!("building: :app:compileDebugKotlin"),
            Value::Null,
        ] {
            let mut v = json!({
                "session": { "state": "running" }, "run": { "alive": true },
                "problems": { "total": 0, "new": 0, "top": [] },
                "last_event": last, "cursor": "0.12", "hint": "no new problems",
            });
            let before = v.clone();
            assert_eq!(fit(&mut v, &schema), Vec::<String>::new());
            assert_eq!(v, before);
        }
    }

    #[test]
    fn only_the_broken_value_is_left_out() {
        let schema = json!({ "type": "object", "properties": {
            "a": { "type": "string" }, "n": { "type": ["integer", "null"] },
            "state": { "type": "string", "enum": ["on", "off"] },
            "list": { "type": "array", "items": { "type": "object", "properties": { "x": { "type": "integer" } } } },
            "op": { "anyOf": [{ "type": "object", "properties": { "ok": { "type": "boolean" } } }, { "type": "null" }] },
        } });
        let mut v = json!({ "a": 5, "n": null, "state": "broken", "more": 1,
            "list": [{ "x": 1 }, { "x": "one" }, 7], "op": { "ok": "yes", "id": "1" } });
        let mut left_out = fit(&mut v, &schema);
        left_out.sort(); // the order of the keys depends on serde_json's features
        assert_eq!(
            v,
            json!({ "n": null, "more": 1, "list": [{ "x": 1 }, {}], "op": { "id": "1" } })
        );
        assert_eq!(left_out, [".a", ".list[]", ".list[].x", ".op.ok", ".state"]);
        let mut v = json!({ "op": 3 });
        assert_eq!(fit(&mut v, &schema), [".op"]);
    }
}
