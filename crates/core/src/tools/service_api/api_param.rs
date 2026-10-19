//! API parameter location enum + parameter mapper — mirrors Java
//! `com.openjiuwen.core.foundation.tool.service_api.{ApiParamLocation,ApiParamMapper}`.
//!
//! `ApiParamLocation` is the OpenAPI parameter location (query/path/body/
//! header). `ApiParamMapper` distributes input arguments across those
//! locations based on a schema (each property's `location` field), then
//! merges per-location defaults (path/query/header) with inputs winning.

use std::collections::HashMap;

use serde_json::Value;

/// OpenAPI parameter location. Mirrors Java `ApiParamLocation` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiParamLocation {
    /// Query parameters in URL (e.g. `?key=value`).
    Query,
    /// Path parameters in URL (e.g. `/users/{id}`).
    Path,
    /// Request body parameters.
    Body,
    /// HTTP header parameters.
    Header,
}

impl ApiParamLocation {
    /// String value (mirrors Java `getValue()`).
    pub fn value(self) -> &'static str {
        match self {
            ApiParamLocation::Query => "query",
            ApiParamLocation::Path => "path",
            ApiParamLocation::Body => "body",
            ApiParamLocation::Header => "header",
        }
    }

    /// Parse a location string, case-insensitive; defaults to `Body` when
    /// unknown. Mirrors Java `ApiParamLocation.fromString`.
    pub fn from_string(text: &str) -> Self {
        match text.to_ascii_lowercase().as_str() {
            "query" => ApiParamLocation::Query,
            "path" => ApiParamLocation::Path,
            "header" => ApiParamLocation::Header,
            _ => ApiParamLocation::Body,
        }
    }

    /// All variants in declaration order (mirrors Java `values()`).
    pub fn all() -> [ApiParamLocation; 4] {
        [
            ApiParamLocation::Query,
            ApiParamLocation::Path,
            ApiParamLocation::Body,
            ApiParamLocation::Header,
        ]
    }
}

/// Maps input parameters to their API locations. Mirrors Java `ApiParamMapper`.
///
/// Built from a schema (each property may carry a `location` field) and three
/// default maps (queries/headers/paths). [`map`] distributes `inputs` across
/// locations, then merges defaults — input values override defaults.
#[derive(Debug)]
pub struct ApiParamMapper {
    schema: Value,
    defaults: HashMap<ApiParamLocation, Value>,
}

impl ApiParamMapper {
    /// Construct a mapper from a schema + default query/header/path maps.
    /// Mirrors Java `ApiParamMapper(schema, defaultQueries, defaultHeaders,
    /// defaultPaths)`.
    pub fn new(
        schema: Value,
        default_queries: Value,
        default_headers: Value,
        default_paths: Value,
    ) -> Self {
        let mut defaults = HashMap::new();
        // Mirror Java: `default != null ? default : Map.of()` — null defaults
        // become empty objects so the merge step always sees a map.
        let normalize = |v: Value| -> Value {
            if v.is_null() {
                Value::Object(serde_json::Map::new())
            } else {
                v
            }
        };
        defaults.insert(ApiParamLocation::Query, normalize(default_queries));
        defaults.insert(ApiParamLocation::Header, normalize(default_headers));
        defaults.insert(ApiParamLocation::Path, normalize(default_paths));
        Self { schema, defaults }
    }

    /// Map `inputs` to per-location maps. Mirrors Java `map(inputs,
    /// defaultLocation)`. Returns one entry per location; defaults are merged
    /// in for Path/Query/Header (inputs override defaults).
    pub fn map(
        &self,
        inputs: &Value,
        default_location: ApiParamLocation,
    ) -> HashMap<ApiParamLocation, Value> {
        let mut result: HashMap<ApiParamLocation, Value> = HashMap::new();

        if self.schema.is_null() {
            result.insert(
                default_location,
                if inputs.is_null() {
                    Value::Object(serde_json::Map::new())
                } else {
                    inputs.clone()
                },
            );
        } else {
            // Initialize every location with an empty object.
            for loc in ApiParamLocation::all() {
                result.insert(loc, Value::Object(serde_json::Map::new()));
            }
            if let Some(properties) = self.schema.get("properties").and_then(|p| p.as_object()) {
                let inputs_map = inputs.as_object();
                for (param_name, param_schema) in properties {
                    let has_input = inputs_map
                        .map(|m| m.contains_key(param_name))
                        .unwrap_or(false);
                    if !has_input {
                        continue;
                    }
                    let location = param_schema
                        .get("location")
                        .and_then(|l| l.as_str())
                        .map(ApiParamLocation::from_string)
                        .unwrap_or(default_location);
                    let entry = result
                        .get(&location)
                        .cloned()
                        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
                    if let Some(obj) = entry.as_object() {
                        let mut obj = obj.clone();
                        if let Some(val) = inputs_map.and_then(|m| m.get(param_name)) {
                            obj.insert(param_name.clone(), val.clone());
                        }
                        result.insert(location, Value::Object(obj));
                    }
                }
            }
        }

        // Merge defaults for Path/Query/Header; input values override defaults.
        for loc in [
            ApiParamLocation::Path,
            ApiParamLocation::Query,
            ApiParamLocation::Header,
        ] {
            let merged = {
                let mut base = self
                    .defaults
                    .get(&loc)
                    .cloned()
                    .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
                if let Some(base_obj) = base.as_object_mut() {
                    if let Some(result_obj) = result.get(&loc).and_then(|v| v.as_object()) {
                        for (k, v) in result_obj {
                            base_obj.insert(k.clone(), v.clone());
                        }
                    }
                }
                base
            };
            result.insert(loc, merged);
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(pairs: &[(&str, Value)]) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in pairs {
            m.insert(k.to_string(), v.clone());
        }
        Value::Object(m)
    }

    #[test]
    fn api_param_location_value_and_from_string_roundtrip() {
        assert_eq!(ApiParamLocation::Query.value(), "query");
        assert_eq!(ApiParamLocation::Path.value(), "path");
        assert_eq!(ApiParamLocation::Body.value(), "body");
        assert_eq!(ApiParamLocation::Header.value(), "header");
        assert_eq!(
            ApiParamLocation::from_string("QUERY"),
            ApiParamLocation::Query
        );
        assert_eq!(
            ApiParamLocation::from_string("Path"),
            ApiParamLocation::Path
        );
        assert_eq!(
            ApiParamLocation::from_string("header"),
            ApiParamLocation::Header
        );
        // Unknown defaults to Body.
        assert_eq!(
            ApiParamLocation::from_string("bogus"),
            ApiParamLocation::Body
        );
        assert_eq!(ApiParamLocation::from_string(""), ApiParamLocation::Body);
    }

    #[test]
    fn mapper_null_schema_routes_all_to_default_location() {
        let m = ApiParamMapper::new(Value::Null, Value::Null, Value::Null, Value::Null);
        let inputs = obj(&[("a", Value::String("1".into()))]);
        let r = m.map(&inputs, ApiParamLocation::Body);
        assert_eq!(
            r.get(&ApiParamLocation::Body),
            Some(&inputs),
            "default location receives all inputs when schema is null"
        );
    }

    #[test]
    fn mapper_distributes_inputs_by_schema_location() {
        let schema = obj(&[(
            "properties",
            obj(&[
                ("id", obj(&[("location", Value::String("path".into()))])),
                ("q", obj(&[("location", Value::String("query".into()))])),
                (
                    "token",
                    obj(&[("location", Value::String("header".into()))]),
                ),
                ("payload", obj(&[])), // no location → default (Body)
            ]),
        )]);
        let m = ApiParamMapper::new(schema, Value::Null, Value::Null, Value::Null);
        let inputs = obj(&[
            ("id", Value::Number(42.into())),
            ("q", Value::String("hello".into())),
            ("token", Value::String("abc".into())),
            ("payload", Value::String("body-val".into())),
        ]);
        let r = m.map(&inputs, ApiParamLocation::Body);
        assert_eq!(
            r.get(&ApiParamLocation::Path)
                .and_then(|v| v.get("id"))
                .and_then(|v| v.as_i64()),
            Some(42)
        );
        assert_eq!(
            r.get(&ApiParamLocation::Query)
                .and_then(|v| v.get("q"))
                .and_then(|v| v.as_str()),
            Some("hello")
        );
        assert_eq!(
            r.get(&ApiParamLocation::Header)
                .and_then(|v| v.get("token"))
                .and_then(|v| v.as_str()),
            Some("abc")
        );
        assert_eq!(
            r.get(&ApiParamLocation::Body)
                .and_then(|v| v.get("payload"))
                .and_then(|v| v.as_str()),
            Some("body-val")
        );
    }

    #[test]
    fn mapper_merges_defaults_with_inputs_winning() {
        let schema = obj(&[(
            "properties",
            obj(&[("q", obj(&[("location", Value::String("query".into()))]))]),
        )]);
        let default_queries = obj(&[
            ("q", Value::String("default-q".into())),
            ("extra", Value::String("d".into())),
        ]);
        let default_paths = obj(&[("id", Value::String("default-id".into()))]);
        let m = ApiParamMapper::new(schema, default_queries, Value::Null, default_paths);
        let inputs = obj(&[("q", Value::String("input-q".into()))]);
        let r = m.map(&inputs, ApiParamLocation::Body);
        // Input wins over default for "q".
        assert_eq!(
            r.get(&ApiParamLocation::Query)
                .and_then(|v| v.get("q"))
                .and_then(|v| v.as_str()),
            Some("input-q")
        );
        // Default-only key preserved.
        assert_eq!(
            r.get(&ApiParamLocation::Query)
                .and_then(|v| v.get("extra"))
                .and_then(|v| v.as_str()),
            Some("d")
        );
        // Path default preserved (no input).
        assert_eq!(
            r.get(&ApiParamLocation::Path)
                .and_then(|v| v.get("id"))
                .and_then(|v| v.as_str()),
            Some("default-id")
        );
    }

    #[test]
    fn mapper_skips_inputs_not_in_schema_properties() {
        let schema = obj(&[("a", obj(&[("location", Value::String("query".into()))]))]);
        let m = ApiParamMapper::new(schema, Value::Null, Value::Null, Value::Null);
        let inputs = obj(&[
            ("a", Value::String("1".into())),
            ("b", Value::String("ignored".into())), // not in schema
        ]);
        let r = m.map(&inputs, ApiParamLocation::Body);
        assert!(r
            .get(&ApiParamLocation::Query)
            .and_then(|v| v.get("b"))
            .is_none());
    }
}
