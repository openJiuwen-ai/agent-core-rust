//! 重试策略（Java `RetryPolicy` record）。
//!
//! 纯数据（Java record 无构造校验）：`timeout` 是单次执行的截止预算
//! （worker 换算 `deadline = now + timeout` 交网关执行），`backoff_base`
//! 是指数退避基数（worker 计算 `backoffBase * 2^(attempt-1)`）。三个工厂
//! 对应 Java 的三个静态工厂；**非幂等不重试**（design §4.5，产品语义）：
//! `non_idempotent_tool` 的 `retry_on_failure = false` + `max_retries = 0`
//! 让 worker 的重试闸永不开启。

use chrono::Duration;

/// 重试策略（Java `RetryPolicy` record：timeout / maxRetries /
/// backoffBase / retryOnFailure / idempotent）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    timeout: Duration,
    max_retries: i32,
    backoff_base: Duration,
    retry_on_failure: bool,
    idempotent: bool,
}

impl RetryPolicy {
    /// Java canonical 构造器（record 全参形态）。
    pub fn new(
        timeout: Duration,
        max_retries: i32,
        backoff_base: Duration,
        retry_on_failure: bool,
        idempotent: bool,
    ) -> Self {
        Self {
            timeout,
            max_retries,
            backoff_base,
            retry_on_failure,
            idempotent,
        }
    }

    /// Java `RetryPolicy.agent(timeout, maxRetries, backoffBase)`——
    /// agent 动作：瞬时失败可重试，但非幂等。
    pub fn agent(timeout: Duration, max_retries: i32, backoff_base: Duration) -> Self {
        Self::new(timeout, max_retries, backoff_base, true, false)
    }

    /// Java `RetryPolicy.idempotentTool(timeout, maxRetries, backoffBase)`——
    /// 幂等工具：可重试。
    pub fn idempotent_tool(timeout: Duration, max_retries: i32, backoff_base: Duration) -> Self {
        Self::new(timeout, max_retries, backoff_base, true, true)
    }

    /// Java `RetryPolicy.nonIdempotentTool(timeout, backoffBase)`——
    /// 非幂等工具：**不重试**（`retryOnFailure = false`、`maxRetries = 0`）。
    pub fn non_idempotent_tool(timeout: Duration, backoff_base: Duration) -> Self {
        Self::new(timeout, 0, backoff_base, false, false)
    }

    /// 单次执行截止预算。
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// 重试预算（worker 判据：`attempt <= maxRetries` 才排程重试）。
    pub fn max_retries(&self) -> i32 {
        self.max_retries
    }

    /// 指数退避基数。
    pub fn backoff_base(&self) -> Duration {
        self.backoff_base
    }

    /// 失败是否重试。
    pub fn retry_on_failure(&self) -> bool {
        self.retry_on_failure
    }

    /// 动作是否幂等。
    pub fn idempotent(&self) -> bool {
        self.idempotent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------- Java RetryPolicyTest（3 用例逐条对齐） ----------

    #[test]
    fn agent_retries_transient_failures_and_is_not_idempotent() {
        // Java: agentRetriesTransientFailuresAndIsNotIdempotent
        let policy = RetryPolicy::agent(Duration::seconds(30), 3, Duration::seconds(2));

        assert!(policy.retry_on_failure());
        assert_eq!(policy.max_retries(), 3);
        assert!(!policy.idempotent());
    }

    #[test]
    fn idempotent_tool_retries_and_is_idempotent() {
        // Java: idempotentToolRetriesAndIsIdempotent
        let policy = RetryPolicy::idempotent_tool(Duration::seconds(30), 3, Duration::seconds(2));

        assert!(policy.retry_on_failure());
        assert_eq!(policy.max_retries(), 3);
        assert!(policy.idempotent());
    }

    #[test]
    fn non_idempotent_tool_does_not_retry() {
        // Java: nonIdempotentToolDoesNotRetry——design §4.5 的产品语义。
        let policy = RetryPolicy::non_idempotent_tool(Duration::seconds(30), Duration::seconds(2));

        assert!(!policy.retry_on_failure());
        assert_eq!(policy.max_retries(), 0);
        assert!(!policy.idempotent());
    }
}
