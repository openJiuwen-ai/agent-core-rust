use super::values::{after, Config, Strategy, Time};
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MergeWindow {
    pub(super) cycle: u64,
    pub(super) latest_turn: u64,
    pub(super) start: Time,
    pub(super) until: Time,
    pub(super) extended: bool,
}
pub(super) struct Missing<'a> {
    pub(super) call_id: &'a str,
    pub(super) turn: u64,
    pub(super) policy: Option<&'a Strategy>,
}
impl MergeWindow {
    pub(super) fn open(cycle: u64, turn: u64, now: Time, wait_ms: u64) -> Self {
        Self {
            cycle,
            latest_turn: turn,
            start: now,
            until: after(now, wait_ms),
            extended: false,
        }
    }
    pub(super) fn eligible(config: &Config, source: &str, strategy: &Strategy) -> bool {
        !config.da && config.merge && source == "U" && strategy.policy.window_eligible
    }
    pub(super) fn at_boundary(
        &self,
        missing: Vec<Missing<'_>>,
        extend_ms: u64,
        partial: bool,
    ) -> (Option<Self>, Vec<String>) {
        let eligible = missing
            .into_iter()
            .filter(|m| m.policy.is_some_and(|s| s.policy.window_eligible));
        let mut placeholders = Vec::new();
        for m in eligible {
            if !self.extended && extend_ms > 0 && m.turn == self.latest_turn {
                return (
                    Some(Self {
                        until: after(self.until, extend_ms),
                        extended: true,
                        ..*self
                    }),
                    Vec::new(),
                );
            }
            if partial && m.policy.is_some_and(|s| s.policy.progress_allowed) {
                placeholders.push(m.call_id.into());
            }
        }
        (None, placeholders)
    }
    pub(super) fn progress(sent: bool, dispatching: bool) -> &'static str {
        if sent {
            "正在执行中"
        } else if dispatching {
            "正在处理"
        } else {
            "等待执行"
        }
    }
}
