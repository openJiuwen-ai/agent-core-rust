//! awareness 域错误面。
//!
//! Java 侧的异常层次在此收敛为两个 enum：契约校验失败（各 record 紧凑构造器
//! 抛出的 `IllegalArgumentException` / `NullPointerException`）→
//! [`AwarenessError::InvalidContract`]；触发器存储层错误
//! （`TriggerStoreException` / `TriggerRevisionConflictException`）→
//! [`AwarenessError::Store`]（内部 [`TriggerStoreError`]）。
//! checked 异常全数映射为 `Result`，不再有异常控制流。

use std::fmt;

/// awareness 契约/运行期错误。
#[derive(Clone, Debug, PartialEq)]
pub enum AwarenessError {
    /// 契约校验失败——Java record 紧凑构造器的
    /// `IllegalArgumentException` / `NullPointerException` 对应物。
    /// 语义上是调用方 bug，不应重试。
    InvalidContract(String),
    /// 触发器存储层错误（持久化 / 物化 / 锁）。
    Store(TriggerStoreError),
}

impl fmt::Display for AwarenessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AwarenessError::InvalidContract(msg) => write!(f, "invalid contract: {msg}"),
            AwarenessError::Store(err) => write!(f, "trigger store error: {err}"),
        }
    }
}

impl std::error::Error for AwarenessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AwarenessError::InvalidContract(_) => None,
            AwarenessError::Store(err) => Some(err),
        }
    }
}

impl From<TriggerStoreError> for AwarenessError {
    fn from(err: TriggerStoreError) -> Self {
        AwarenessError::Store(err)
    }
}

/// 触发器存储层错误（Java `TriggerStoreException` 族收敛为变体）。
#[derive(Clone, Debug, PartialEq)]
pub enum TriggerStoreError {
    /// 底层 SQL / IO 失败（Java `TriggerStoreException(message[, cause])`）。
    Backend(String),
    /// 乐观锁冲突：update 携带的 revision 落后于库内当前值
    /// （Java `TriggerRevisionConflictException`——`TriggerStoreException`
    /// 的 final 子类，物化为独立变体以支持调用方的冲突分支）。
    RevisionConflict(String),
    /// 行内 JSON 编解码失败（Java 侧 jackson 异常的对应物）。
    Codec(String),
}

impl fmt::Display for TriggerStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TriggerStoreError::Backend(msg) => write!(f, "trigger store backend: {msg}"),
            TriggerStoreError::RevisionConflict(msg) => write!(f, "revision conflict: {msg}"),
            TriggerStoreError::Codec(msg) => write!(f, "codec: {msg}"),
        }
    }
}

impl std::error::Error for TriggerStoreError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_messages_are_distinguishable() {
        let cases = [
            (
                AwarenessError::InvalidContract("bad shape".into()),
                "invalid contract: bad shape",
            ),
            (
                AwarenessError::Store(TriggerStoreError::RevisionConflict("rev 3".into())),
                "trigger store error: revision conflict: rev 3",
            ),
        ];
        for (err, expected) in cases {
            assert_eq!(err.to_string(), expected);
        }
    }

    #[test]
    fn store_error_converts_into_awareness_error() {
        let err: AwarenessError = TriggerStoreError::Backend("io".into()).into();
        assert!(matches!(err, AwarenessError::Store(_)));
    }
}
