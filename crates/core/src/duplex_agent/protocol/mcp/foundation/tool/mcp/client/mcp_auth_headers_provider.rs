//! Resolve fresh credentials at transport creation without storing them on the template.
use crate::common::exception::BaseError;
use crate::tools::{create_client, McpClient, McpServerConfig};
use std::{collections::HashMap, sync::Arc};

/// Return None when no dynamic credentials are available for this request.
pub trait McpAuthHeadersProvider {
    /// Resolve headers for the actual scoped server ID and path.
    fn headers_for(&self, server_id: &str, server_path: &str) -> Option<HashMap<String, String>>;
}
impl<F: Fn(&str, &str) -> Option<HashMap<String, String>>> McpAuthHeadersProvider for F {
    fn headers_for(&self, id: &str, path: &str) -> Option<HashMap<String, String>> {
        self(id, path)
    }
}
impl McpServerConfig {
    /// Build a fresh transport configuration. HTTP header names are case insensitive.
    pub fn with_dynamic_headers(
        &self,
        provider: &(impl McpAuthHeadersProvider + ?Sized),
    ) -> Result<Self, BaseError> {
        let mut config = self.clone();
        if let Some(headers) = provider.headers_for(&self.server_id, &self.server_path) {
            for (name, value) in headers {
                config
                    .auth_headers
                    .retain(|k, _| !k.eq_ignore_ascii_case(&name));
                config.auth_headers.insert(name, value);
            }
        }
        super::mcp_dynamic_auth_headers::parse(&config.auth_headers)?;
        Ok(config)
    }
    /// Call for each creation or recreation to pick up token rotation.
    pub fn create_client_with_headers(
        &self,
        provider: &impl McpAuthHeadersProvider,
    ) -> Result<Arc<dyn McpClient>, BaseError> {
        create_client(self.with_dynamic_headers(provider)?)
    }
}
#[test]
fn dynamic_headers_rotate_without_changing_the_template() {
    let template:McpServerConfig=serde_json::from_value(serde_json::json!({
        "server_id":"demo","server_name":"demo","server_path":"url","auth_headers":{"Authorization":"base","other":"keep"}
    })).unwrap();
    let count = std::cell::Cell::new(0);
    let provider = |id: &str, path: &str| {
        assert_eq!((id, path), ("demo", "url"));
        count.set(count.get() + 1);
        Some(HashMap::from([(
            "authorization".into(),
            count.get().to_string(),
        )]))
    };
    let first = template.with_dynamic_headers(&provider).unwrap();
    let next = template.with_dynamic_headers(&provider).unwrap();
    assert_eq!(first.auth_headers.len(), 2);
    assert_eq!(first.auth_headers["authorization"], "1");
    assert_eq!(next.auth_headers["authorization"], "2");
    assert_eq!(template.auth_headers["Authorization"], "base");
    assert!(template
        .with_dynamic_headers(&|_: &str, _: &str| Some(HashMap::from([(
            "bad".into(),
            "x\ny".into()
        )])))
        .is_err());
}
