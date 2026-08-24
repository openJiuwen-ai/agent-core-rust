//! RESTful API tool card — mirrors Java
//! `com.openjiuwen.core.foundation.tool.service_api.RestfulApiCard`.
//!
//! Java `RestfulApiCard extends ToolCard`, adding URL / HTTP method / default
//! headers / queries / paths / timeout / max-response-size. The rust port
//! composes a [`ToolCard`] (for id/name/description/input_params/properties)
//! and adds the same REST-specific fields. A fluent [`RestfulApiCardBuilder`]
//! mirrors the Java `Builder` chain.

use serde_json::Value;

use crate::foundation::tool::tool_card::ToolCard;

/// Supported HTTP methods. Mirrors Java `RestfulApiCard.SUPPORTED_METHODS`.
pub const SUPPORTED_METHODS: &[&str] =
    &["POST", "GET", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];

/// RESTful API tool card. Mirrors Java `RestfulApiCard`.
#[derive(Debug, Clone)]
pub struct RestfulApiCard {
    /// Inherited `ToolCard` (id/name/description/input_params/properties).
    pub card: ToolCard,
    /// Restful API URL, e.g. `/api/v1/users`.
    pub url: String,
    /// HTTP method (default `POST`).
    pub method: String,
    /// Default request headers.
    pub headers: Value,
    /// Default query parameters.
    pub queries: Value,
    /// Path parameters for URL placeholders.
    pub paths: Value,
    /// Request timeout in seconds (default 60.0).
    pub timeout: f64,
    /// Maximum response size in bytes (default 10 MB).
    pub max_response_byte_size: usize,
}

impl RestfulApiCard {
    /// Construct with just a URL — all other fields take defaults. Mirrors
    /// Java `RestfulApiCard(String url)` constructor.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            card: ToolCard::new("", "", ""),
            url: url.into(),
            method: "POST".to_string(),
            headers: Value::Object(serde_json::Map::new()),
            queries: Value::Object(serde_json::Map::new()),
            paths: Value::Object(serde_json::Map::new()),
            timeout: 60.0,
            max_response_byte_size: 10 * 1024 * 1024,
        }
    }

    /// Begin a builder. Mirrors Java `RestfulApiCard.builder()`.
    pub fn builder() -> RestfulApiCardBuilder {
        RestfulApiCardBuilder::default()
    }
}

/// Fluent builder for [`RestfulApiCard`]. Mirrors Java
/// `RestfulApiCard.Builder`.
#[derive(Debug, Default)]
pub struct RestfulApiCardBuilder {
    id: Option<String>,
    name: Option<String>,
    description: Option<String>,
    input_params: Option<Value>,
    properties: Option<Value>,
    url: Option<String>,
    method: Option<String>,
    headers: Option<Value>,
    queries: Option<Value>,
    paths: Option<Value>,
    timeout: Option<f64>,
    max_response_byte_size: Option<usize>,
}

impl RestfulApiCardBuilder {
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
    pub fn input_params(mut self, params: Value) -> Self {
        self.input_params = Some(params);
        self
    }
    pub fn properties(mut self, properties: Value) -> Self {
        self.properties = Some(properties);
        self
    }
    pub fn url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }
    pub fn method(mut self, method: impl Into<String>) -> Self {
        self.method = Some(method.into());
        self
    }
    pub fn headers(mut self, headers: Value) -> Self {
        self.headers = Some(headers);
        self
    }
    pub fn queries(mut self, queries: Value) -> Self {
        self.queries = Some(queries);
        self
    }
    pub fn paths(mut self, paths: Value) -> Self {
        self.paths = Some(paths);
        self
    }
    pub fn timeout(mut self, timeout: f64) -> Self {
        self.timeout = Some(timeout);
        self
    }
    pub fn max_response_byte_size(mut self, max: usize) -> Self {
        self.max_response_byte_size = Some(max);
        self
    }

    /// Finalize. Mirrors Java `Builder.build()`. `url` defaults to empty;
    /// `method` defaults to `POST` when absent or blank.
    pub fn build(self) -> RestfulApiCard {
        let url = self.url.unwrap_or_default();
        let method = self
            .method
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| "POST".to_string());
        let mut card = ToolCard::new(
            self.id.as_deref().unwrap_or(""),
            self.name.as_deref().unwrap_or(""),
            self.description.as_deref().unwrap_or(""),
        );
        if let Some(params) = self.input_params {
            card.input_params = params;
        }
        if let Some(props) = self.properties {
            card.properties = props;
        }
        RestfulApiCard {
            card,
            url,
            method,
            headers: self
                .headers
                .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
            queries: self
                .queries
                .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
            paths: self
                .paths
                .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
            timeout: self.timeout.unwrap_or(60.0),
            max_response_byte_size: self.max_response_byte_size.unwrap_or(10 * 1024 * 1024),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_methods_contains_all_seven() {
        for m in &["POST", "GET", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"] {
            assert!(SUPPORTED_METHODS.contains(m), "missing {}", m);
        }
    }

    #[test]
    fn new_uses_url_and_post_defaults() {
        let c = RestfulApiCard::new("/api/v1/users");
        assert_eq!(c.url, "/api/v1/users");
        assert_eq!(c.method, "POST");
        assert_eq!(c.timeout, 60.0);
        assert_eq!(c.max_response_byte_size, 10 * 1024 * 1024);
        assert!(c.headers.is_object());
        assert!(c.queries.is_object());
        assert!(c.paths.is_object());
    }

    #[test]
    fn builder_sets_all_fields() {
        let c = RestfulApiCard::builder()
            .id("tool-1")
            .name("createUser")
            .description("create a user")
            .url("/users")
            .method("PUT")
            .headers(serde_json::json!({"X-Token": "abc"}))
            .queries(serde_json::json!({"verbose": true}))
            .paths(serde_json::json!({"id": 42}))
            .timeout(30.0)
            .max_response_byte_size(1024)
            .input_params(serde_json::json!({"type": "object"}))
            .build();
        assert_eq!(c.card.base.id, "tool-1");
        assert_eq!(c.card.base.name, "createUser");
        assert_eq!(c.card.base.description, "create a user");
        assert_eq!(c.url, "/users");
        assert_eq!(c.method, "PUT");
        assert_eq!(c.timeout, 30.0);
        assert_eq!(c.max_response_byte_size, 1024);
        assert_eq!(c.card.input_params, serde_json::json!({"type": "object"}));
        assert_eq!(c.headers, serde_json::json!({"X-Token": "abc"}));
    }

    #[test]
    fn builder_blank_method_falls_back_to_post() {
        let c = RestfulApiCard::builder().url("/x").method("  ").build();
        assert_eq!(c.method, "POST");
    }

    #[test]
    fn builder_absent_method_defaults_to_post() {
        let c = RestfulApiCard::builder().url("/x").build();
        assert_eq!(c.method, "POST");
        assert_eq!(c.url, "/x");
    }

    #[test]
    fn builder_absent_url_defaults_empty() {
        let c = RestfulApiCard::builder().name("n").build();
        assert!(c.url.is_empty());
    }
}
