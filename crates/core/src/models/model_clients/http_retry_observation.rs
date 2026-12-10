//! A0004 遗留#4: 4xx retry observation for DashScope / InferenceAffinity.
//!
//! A0003-01 (C2) flipped the default: an unannotated `ModelCallFailed` is now
//! retriable, so a provider **4xx** (permanent client error) that reaches the
//! durable model step is retried until `max_model_retries` is exhausted and is
//! booked into the run ledger `model_retries`. The four HTTP-status
//! construction points in the DashScope / InferenceAffinity clients were
//! deliberately left unclassified ("observation first", discussion §四.5);
//! this module only **counts** 4xx events so real runs can decide later
//! whether those points should be annotated `retriable=false`.
//!
//! Observation-only: counters are monotonic `AtomicU64`s; nothing here changes
//! a request, an error, or a retry decision. Consumers read [`snapshot`] (e.g.
//! into a telemetry sink) whenever they want.
//!
//! Field names (stable):
//! | field | construction point |
//! |---|---|
//! | `dash_scope_body_4xx` | DashScope response body `status_code` in 400..500 |
//! | `dash_scope_http_4xx` | DashScope HTTP status is 4xx |
//! | `inference_invoke_4xx` | InferenceAffinity `invoke_with_config` HTTP 4xx |
//! | `inference_stream_4xx` | InferenceAffinity `stream_with_config` HTTP 4xx |
//! | `total_4xx` | sum of the four fields above |

use std::sync::atomic::{AtomicU64, Ordering};

/// Stable names of the four observed construction points.
pub const DASH_SCOPE_BODY_4XX: &str = "dash_scope_body_4xx";
pub const DASH_SCOPE_HTTP_4XX: &str = "dash_scope_http_4xx";
pub const INFERENCE_INVOKE_4XX: &str = "inference_invoke_4xx";
pub const INFERENCE_STREAM_4XX: &str = "inference_stream_4xx";

/// The four observation points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpStatusPoint {
    /// DashScope body `status_code != 200` (`dash_scope_client.rs`).
    DashScopeBody,
    /// DashScope HTTP response is not success (`dash_scope_client.rs`).
    DashScopeHttp,
    /// InferenceAffinity `invoke_with_config` HTTP error.
    InferenceInvoke,
    /// InferenceAffinity `stream_with_config` HTTP error.
    InferenceStream,
}

impl HttpStatusPoint {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DashScopeBody => DASH_SCOPE_BODY_4XX,
            Self::DashScopeHttp => DASH_SCOPE_HTTP_4XX,
            Self::InferenceInvoke => INFERENCE_INVOKE_4XX,
            Self::InferenceStream => INFERENCE_STREAM_4XX,
        }
    }
}

static DASH_SCOPE_BODY_4XX_COUNT: AtomicU64 = AtomicU64::new(0);
static DASH_SCOPE_HTTP_4XX_COUNT: AtomicU64 = AtomicU64::new(0);
static INFERENCE_INVOKE_4XX_COUNT: AtomicU64 = AtomicU64::new(0);
static INFERENCE_STREAM_4XX_COUNT: AtomicU64 = AtomicU64::new(0);

fn counter(point: HttpStatusPoint) -> &'static AtomicU64 {
    match point {
        HttpStatusPoint::DashScopeBody => &DASH_SCOPE_BODY_4XX_COUNT,
        HttpStatusPoint::DashScopeHttp => &DASH_SCOPE_HTTP_4XX_COUNT,
        HttpStatusPoint::InferenceInvoke => &INFERENCE_INVOKE_4XX_COUNT,
        HttpStatusPoint::InferenceStream => &INFERENCE_STREAM_4XX_COUNT,
    }
}

/// Count one 4xx event. Non-4xx statuses are ignored (5xx is a transient
/// family and is expected to be retried). The counters never overflow in
/// practice; `fetch_add` is relaxed because this is telemetry, not a guard.
pub fn record_4xx(point: HttpStatusPoint, status: u16) {
    if !(400..500).contains(&status) {
        return;
    }
    let total = counter(point).fetch_add(1, Ordering::Relaxed) + 1;
    log::warn!(
        "[4xx-retry-observation] point={} status={} count={}",
        point.as_str(),
        status,
        total
    );
}

/// Current value of one counter.
pub fn count(point: HttpStatusPoint) -> u64 {
    counter(point).load(Ordering::Relaxed)
}

/// Process-wide snapshot of all four counters plus their sum.
pub fn snapshot() -> serde_json::Value {
    let dash_body = count(HttpStatusPoint::DashScopeBody);
    let dash_http = count(HttpStatusPoint::DashScopeHttp);
    let inference_invoke = count(HttpStatusPoint::InferenceInvoke);
    let inference_stream = count(HttpStatusPoint::InferenceStream);
    serde_json::json!({
        DASH_SCOPE_BODY_4XX: dash_body,
        DASH_SCOPE_HTTP_4XX: dash_http,
        INFERENCE_INVOKE_4XX: inference_invoke,
        INFERENCE_STREAM_4XX: inference_stream,
        "total_4xx": dash_body + dash_http + inference_invoke + inference_stream,
    })
}

/// Test-only reset so counter assertions can be exact.
#[cfg(test)]
pub(crate) fn reset_for_test() {
    for point in [
        HttpStatusPoint::DashScopeBody,
        HttpStatusPoint::DashScopeHttp,
        HttpStatusPoint::InferenceInvoke,
        HttpStatusPoint::InferenceStream,
    ] {
        counter(point).store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_4xx_and_exposes_stable_field_names() {
        reset_for_test();
        record_4xx(HttpStatusPoint::DashScopeBody, 429);
        record_4xx(HttpStatusPoint::DashScopeBody, 503); // 5xx ignored
        record_4xx(HttpStatusPoint::DashScopeHttp, 404);
        record_4xx(HttpStatusPoint::InferenceInvoke, 400);
        record_4xx(HttpStatusPoint::InferenceStream, 401);
        record_4xx(HttpStatusPoint::InferenceStream, 200); // success ignored

        assert_eq!(count(HttpStatusPoint::DashScopeBody), 1);
        assert_eq!(count(HttpStatusPoint::DashScopeHttp), 1);
        assert_eq!(count(HttpStatusPoint::InferenceInvoke), 1);
        assert_eq!(count(HttpStatusPoint::InferenceStream), 1);

        let snapshot = snapshot();
        assert_eq!(snapshot[DASH_SCOPE_BODY_4XX], 1);
        assert_eq!(snapshot[DASH_SCOPE_HTTP_4XX], 1);
        assert_eq!(snapshot[INFERENCE_INVOKE_4XX], 1);
        assert_eq!(snapshot[INFERENCE_STREAM_4XX], 1);
        assert_eq!(snapshot["total_4xx"], 4);
        reset_for_test();
    }
}
