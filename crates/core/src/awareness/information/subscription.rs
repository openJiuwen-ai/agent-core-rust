//! 订阅契约（Java `SubscriptionRequest` + `SubscriptionHandle`）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::awareness::errors::AwarenessError;

/// 订阅请求（Java `SubscriptionRequest` record）。
///
/// 校验：`consumer_id` 非空非 blank；`event_types` 非空集合；
/// `callback_url` 是以小写 `http` / `https` 为 scheme 的绝对 URI
/// （Java `URI.create(...)` + `isAbsolute()` + scheme 精确 equals——
/// 大写 scheme 亦拒，逐点照搬）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionRequest {
    consumer_id: String,
    event_types: HashSet<String>,
    callback_url: String,
}

impl SubscriptionRequest {
    pub fn new(
        consumer_id: &str,
        event_types: HashSet<String>,
        callback_url: &str,
    ) -> Result<Self, AwarenessError> {
        if consumer_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "consumerId must be non-blank".into(),
            ));
        }
        if event_types.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "eventTypes must be non-empty".into(),
            ));
        }
        if !absolute_http_scheme(callback_url) {
            return Err(AwarenessError::InvalidContract(
                "callbackUrl must use http or https scheme".into(),
            ));
        }
        Ok(Self {
            consumer_id: consumer_id.to_owned(),
            event_types,
            callback_url: callback_url.to_owned(),
        })
    }

    pub fn consumer_id(&self) -> &str {
        &self.consumer_id
    }

    pub fn event_types(&self) -> impl Iterator<Item = &str> {
        self.event_types.iter().map(|s| s.as_str())
    }

    pub fn callback_url(&self) -> &str {
        &self.callback_url
    }
}

/// 订阅句柄（Java `SubscriptionHandle` record）。
///
/// 校验：`subscription_id` / `consumer_id` 非空非 blank；
/// `event_types` 非空集合；`created_at` 必填。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionHandle {
    subscription_id: String,
    consumer_id: String,
    event_types: HashSet<String>,
    created_at: DateTime<Utc>,
}

impl SubscriptionHandle {
    pub fn new(
        subscription_id: &str,
        consumer_id: &str,
        event_types: HashSet<String>,
        created_at: DateTime<Utc>,
    ) -> Result<Self, AwarenessError> {
        if subscription_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "subscriptionId must be non-blank".into(),
            ));
        }
        if consumer_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "consumerId must be non-blank".into(),
            ));
        }
        if event_types.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "eventTypes must be non-empty".into(),
            ));
        }
        Ok(Self {
            subscription_id: subscription_id.to_owned(),
            consumer_id: consumer_id.to_owned(),
            event_types,
            created_at,
        })
    }

    pub fn subscription_id(&self) -> &str {
        &self.subscription_id
    }

    pub fn consumer_id(&self) -> &str {
        &self.consumer_id
    }

    pub fn event_types(&self) -> impl Iterator<Item = &str> {
        self.event_types.iter().map(|s| s.as_str())
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }
}

/// Java `URI.create(url).isAbsolute() && scheme ∈ {http, https}` 的等价判定：
/// 冒号前缀精确匹配小写 `http` / `https` 即可（scheme 之后的形态不检查，
/// 与 Java 行为逐点对齐——`http:` 亦过，`not-a-url` / `ftp://...` 拒）。
fn absolute_http_scheme(url: &str) -> bool {
    match url.split_once(':') {
        Some((scheme, _)) => scheme == "http" || scheme == "https",
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn types(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn blank_consumer_id_is_rejected() {
        assert!(SubscriptionRequest::new("", types(&["type"]), "http://localhost/cb").is_err());
    }

    #[test]
    fn empty_event_types_are_rejected() {
        assert!(SubscriptionRequest::new("consumer", types(&[]), "http://localhost/cb").is_err());
    }

    #[test]
    fn callback_url_must_be_absolute_http_or_https() {
        assert!(SubscriptionRequest::new("consumer", types(&["type"]), "not-a-url").is_err());
        assert!(
            SubscriptionRequest::new("consumer", types(&["type"]), "ftp://localhost/cb").is_err()
        );
        assert!(
            SubscriptionRequest::new("consumer", types(&["type"]), "http://localhost/cb").is_ok()
        );
        assert!(
            SubscriptionRequest::new("consumer", types(&["type"]), "https://localhost/cb").is_ok()
        );
    }

    #[test]
    fn value_semantics_isolates_caller_type_set() {
        // Java: eventTypesAreImmutableCopy
        let mut caller = types(&["type1"]);
        let req = SubscriptionRequest::new("consumer", caller.clone(), "http://localhost/cb")
            .expect("valid request");
        caller.insert("type2".to_owned());
        assert!(!req.event_types().any(|t| t == "type2"));
    }

    #[test]
    fn handle_requires_non_blank_id_and_consumer() {
        let now = Utc.timestamp_opt(0, 0).unwrap();
        assert!(SubscriptionHandle::new("", "consumer", types(&["type"]), now).is_err());
        assert!(SubscriptionHandle::new("sub", "", types(&["type"]), now).is_err());
    }

    #[test]
    fn handle_requires_non_empty_event_types() {
        let now = Utc.timestamp_opt(0, 0).unwrap();
        assert!(SubscriptionHandle::new("sub", "consumer", types(&[]), now).is_err());
    }

    #[test]
    fn handle_value_semantics_isolates_caller_type_set() {
        // Java: eventTypesAreImmutableCopy（SubscriptionHandle 组）
        let now = Utc.timestamp_opt(0, 0).unwrap();
        let mut caller = types(&["type1"]);
        let handle =
            SubscriptionHandle::new("sub", "consumer", caller.clone(), now).expect("valid handle");
        caller.insert("type2".to_owned());
        assert!(!handle.event_types().any(|t| t == "type2"));
    }
}
