//! 求值结果（Java `CompositeEvaluation`）。

use chrono::{DateTime, Utc};
use std::collections::HashSet;

/// 三值逻辑（Java `CompositeEvaluation.Truth`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Truth {
    /// 所有叶子满足。
    True,
    /// 至少一个叶子确定为假。
    False,
    /// 至少一个叶子不可判定（事实缺失/过期、能力未知）且无假叶子。
    Unknown,
}

impl Truth {
    /// Java 枚举常量名（诊断 reason 用：`AnyOf: TRUE` / `[TRUE] …`）。
    pub(crate) fn java_name(self) -> &'static str {
        match self {
            Truth::True => "TRUE",
            Truth::False => "FALSE",
            Truth::Unknown => "UNKNOWN",
        }
    }
}

/// 组合条件求值结果（Java `CompositeEvaluation` record）。
///
/// 求值纯函数化：不改写任何输入、不越出事实集。`FALSE` 叶子支配——
/// 一旦有叶子为假，整表达式即为假，不受 UNKNOWN 影响（缺失证据不会把
/// 确定否定静默转成未知）。
///
/// - `matched_leaf_ids`：判为 TRUE 的叶子稳定标识集合，**无论整体真值
///   如何都填充**（某叶 FALSE 时其余叶可能仍满足，暴露它们有助调试）。
/// - `true_since`：全部叶子同时满足的起始时刻（匹配叶 `observedAt` 的
///   最大值），仅整体 TRUE 时存在。`AggregateEdgeState`（T07）消费它
///   计算持续上升沿，但求值器自身不维护任何边沿/冷却状态。
/// - `reasons`：按条件中叶子顺序逐叶的人类可读解释（AnyOf 额外在前
///   插入一行总括）；仅供日志/调试 UI，运行时不解析。
#[derive(Clone, Debug, PartialEq)]
pub struct CompositeEvaluation {
    truth: Truth,
    matched_leaf_ids: HashSet<String>,
    true_since: Option<DateTime<Utc>>,
    reasons: Vec<String>,
}

impl CompositeEvaluation {
    /// Java 紧凑构造器不变式：TRUE 必带 `true_since`，非 TRUE 必为空
    /// （求值器内部保证；违约 = 开发 bug，照 Java 抛 IAE 语义直接 panic）。
    pub fn new(
        truth: Truth,
        matched_leaf_ids: HashSet<String>,
        true_since: Option<DateTime<Utc>>,
        reasons: Vec<String>,
    ) -> Self {
        assert!(
            truth != Truth::True || true_since.is_some(),
            "trueSince must be present when truth is TRUE",
        );
        assert!(
            truth == Truth::True || true_since.is_none(),
            "trueSince must be empty when truth is {}",
            truth.java_name(),
        );
        Self {
            truth,
            matched_leaf_ids,
            true_since,
            reasons,
        }
    }

    pub fn truth(&self) -> Truth {
        self.truth
    }

    pub fn matched_leaf_ids(&self) -> &HashSet<String> {
        &self.matched_leaf_ids
    }

    pub fn true_since(&self) -> Option<DateTime<Utc>> {
        self.true_since
    }

    pub fn reasons(&self) -> &[String] {
        &self.reasons
    }
}
