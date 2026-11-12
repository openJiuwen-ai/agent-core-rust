//! 信号查询契约（Java `QueryRequest` + `QueryResult`）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::awareness::errors::AwarenessError;

/// 信号查询请求（Java `QueryRequest` record）。
///
/// 校验：`device_id` 非空非 blank；`signal_uris` 非空且每项非空非 blank；
/// `request_id` 可缺省。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
    device_id: String,
    signal_uris: Vec<String>,
}

impl QueryRequest {
    pub fn new(
        request_id: Option<String>,
        device_id: &str,
        signal_uris: Vec<String>,
    ) -> Result<Self, AwarenessError> {
        if device_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "deviceId must be non-blank".into(),
            ));
        }
        if signal_uris.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "signalUris must be non-empty".into(),
            ));
        }
        if signal_uris.iter().any(|uri| uri.trim().is_empty()) {
            return Err(AwarenessError::InvalidContract(
                "each signal uri must be non-blank".into(),
            ));
        }
        Ok(Self {
            request_id,
            device_id: device_id.to_owned(),
            signal_uris,
        })
    }

    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn signal_uris(&self) -> &[String] {
        &self.signal_uris
    }
}

/// 信号查询结果（Java `QueryResult` record）。
///
/// 校验：`observed_at` 必填（Rust 非 Option 类型直接承载该约束）；
/// `values` / `errors` 允许缺省（空集）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    values: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    errors: HashMap<String, String>,
    observed_at: DateTime<Utc>,
}

impl QueryResult {
    pub fn new(
        request_id: Option<String>,
        values: HashMap<String, serde_json::Value>,
        errors: HashMap<String, String>,
        observed_at: DateTime<Utc>,
    ) -> Self {
        Self {
            request_id,
            values,
            errors,
            observed_at,
        }
    }

    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    pub fn values(&self) -> &HashMap<String, serde_json::Value> {
        &self.values
    }

    pub fn errors(&self) -> &HashMap<String, String> {
        &self.errors
    }

    pub fn observed_at(&self) -> &DateTime<Utc> {
        &self.observed_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn blank_device_id_is_rejected() {
        assert!(QueryRequest::new(None, "", vec!["uri".into()]).is_err());
        assert!(QueryRequest::new(None, "  ", vec!["uri".into()]).is_err());
    }

    #[test]
    fn empty_or_blank_signal_uris_are_rejected() {
        assert!(QueryRequest::new(None, "dev", vec![]).is_err());
        assert!(QueryRequest::new(None, "dev", vec!["uri".into(), "".into()]).is_err());
    }

    #[test]
    fn value_semantics_isolates_caller_uri_list() {
        // Java: signalUrisAreImmutableCopy
        let uris = vec!["uri1".to_owned()];
        let req = QueryRequest::new(None, "dev", uris).expect("valid request");
        assert!(!req.signal_uris().iter().any(|u| u == "uri2"));
    }

    #[test]
    fn request_id_may_be_absent() {
        // Java: requestIdMayBeNull
        let req = QueryRequest::new(None, "dev", vec!["uri".into()]).expect("valid request");
        assert!(req.request_id().is_none());
    }

    #[test]
    fn null_maps_behave_like_java_null_to_empty() {
        // Java: nullMapsBecomeEmptyImmutable —— observed_at 必填由类型系统承载。
        let result = QueryResult::new(
            None,
            HashMap::new(),
            HashMap::new(),
            Utc.timestamp_opt(0, 0).unwrap(),
        );
        assert!(result.values().is_empty());
        assert!(result.errors().is_empty());
    }
}
