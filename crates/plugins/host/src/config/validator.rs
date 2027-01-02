//! Lightweight JSON Schema subset validator for effective plugin configurations.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Single schema validation failure anchored at a JSONPath-like location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigValidationError {
    /// Path within the configuration document (e.g. `"$"`, `"$.timeout"`).
    pub path: String,
    /// Human-readable description of the constraint violation.
    pub reason: String,
}

impl fmt::Display for ConfigValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.reason)
    }
}

impl std::error::Error for ConfigValidationError {}

/// Validates `value` against a JSON Schema subset supporting `type`, `required`, `enum`,
/// `properties`, `minimum`, `maximum`, `items`, and `additionalProperties: false`.
pub fn validate_config_against_schema(
    value: &Value,
    schema: &Value,
) -> Result<(), Vec<ConfigValidationError>> {
    let mut errors = Vec::new();
    validate_node(value, schema, "$", &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn validate_node(
    value: &Value,
    schema: &Value,
    path: &str,
    errors: &mut Vec<ConfigValidationError>,
) {
    let Some(schema_obj) = schema.as_object() else {
        return;
    };

    if let Some(expected_type) = schema_obj.get("type")
        && !matches_schema_type(value, expected_type)
    {
        errors.push(ConfigValidationError {
            path: path.to_string(),
            reason: format!(
                "expected type {expected_type}, found {}",
                value_type_name(value)
            ),
        });
        return;
    }

    if let Some(Value::Array(allowed_values)) = schema_obj.get("enum")
        && !allowed_values.iter().any(|candidate| candidate == value)
    {
        errors.push(ConfigValidationError {
            path: path.to_string(),
            reason: format!("value {value} is not in allowed enum set"),
        });
    }

    if let Some(number) = value.as_f64() {
        if let Some(min) = schema_obj.get("minimum").and_then(Value::as_f64)
            && number < min
        {
            errors.push(ConfigValidationError {
                path: path.to_string(),
                reason: format!("value {number} is less than minimum {min}"),
            });
        }
        if let Some(max) = schema_obj.get("maximum").and_then(Value::as_f64)
            && number > max
        {
            errors.push(ConfigValidationError {
                path: path.to_string(),
                reason: format!("value {number} is greater than maximum {max}"),
            });
        }
    }

    if let Value::Object(map) = value {
        if let Some(Value::Array(required_keys)) = schema_obj.get("required") {
            for key_val in required_keys {
                if let Some(key) = key_val.as_str()
                    && !map.contains_key(key)
                {
                    errors.push(ConfigValidationError {
                        path: format!("{path}.{key}"),
                        reason: format!("missing required property '{key}'"),
                    });
                }
            }
        }

        let properties = schema_obj.get("properties").and_then(Value::as_object);
        let disallow_additional = schema_obj
            .get("additionalProperties")
            .and_then(Value::as_bool)
            == Some(false);

        for (key, prop_val) in map {
            let child_path = format!("{path}.{key}");
            if let Some(prop_schema) = properties.and_then(|props| props.get(key)) {
                validate_node(prop_val, prop_schema, &child_path, errors);
            } else if disallow_additional {
                errors.push(ConfigValidationError {
                    path: child_path,
                    reason: format!("additional property '{key}' is not allowed"),
                });
            }
        }
    }

    if let Value::Array(items) = value
        && let Some(item_schema) = schema_obj.get("items")
    {
        for (idx, item) in items.iter().enumerate() {
            let item_path = format!("{path}[{idx}]");
            validate_node(item, item_schema, &item_path, errors);
        }
    }
}

fn matches_schema_type(value: &Value, expected: &Value) -> bool {
    match expected {
        Value::String(name) => matches_single_type(value, name),
        Value::Array(names) => names
            .iter()
            .filter_map(Value::as_str)
            .any(|name| matches_single_type(value, name)),
        _ => true,
    }
}

fn matches_single_type(value: &Value, type_name: &str) -> bool {
    match type_name {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        _ => true,
    }
}

fn value_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(num) if num.is_i64() || num.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
