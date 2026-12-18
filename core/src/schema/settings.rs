use schemars::generate::SchemaSettings;
use schemars::transform::RecursiveTransform;
use schemars::Schema;
use serde_json::{json, Value};

/// Settings for the JSON Schemas eac publishes: draft 2020-12, without the
/// keywords schemars adds that tell a reader nothing.
pub fn schema_settings() -> SchemaSettings {
    SchemaSettings::draft2020_12().with_transform(RecursiveTransform(tidy))
}

/// Drops Rust number formats like "double" and the `minimum: 0` of unsigned
/// ints, defaults, `additionalProperties: true` on a map, which is the default
/// anyway, and anything beside a `const`. Rejoins descriptions, which keep the doc
/// comments' line breaks, into one line per paragraph.
fn tidy(schema: &mut Schema) {
    let Some(obj) = schema.as_object_mut() else {
        return;
    };
    if obj.contains_key("const") {
        obj.remove("type");
        obj.remove("minimum");
    }
    if obj.get("minimum") == Some(&json!(0)) {
        obj.remove("minimum");
    }
    if obj.get("format").and_then(Value::as_str).is_some_and(|f| f != "date-time") {
        obj.remove("format");
    }
    if obj.get("additionalProperties") == Some(&Value::Bool(true))
        && !obj.contains_key("properties")
    {
        obj.remove("additionalProperties");
    }
    obj.remove("default");
    if let Some(Value::String(text)) = obj.get_mut("description") {
        *text = text
            .split("\n\n")
            .map(|p| p.lines().map(str::trim).collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join("\n\n");
    }
}
