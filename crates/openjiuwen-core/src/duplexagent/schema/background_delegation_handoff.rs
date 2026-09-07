//! Background-delegation handoff sentinel.
//! Mirrors Java `BackgroundDelegationHandoff` (1:1 file mirror).

use serde_json::{Map, Value};

/// Background-delegation handoff sentinel - mirrors Java
/// `BackgroundDelegationHandoff`.
pub struct BackgroundDelegationHandoff;
impl BackgroundDelegationHandoff {
    pub const RESULT_TYPE: &str = "background_delegation_handoff";

    /// Map `{result_type: "background_delegation_handoff", _force_finish: true}` -
    /// mirrors Java `forceFinishResult`.
    pub fn force_finish_result() -> Map<String, Value> {
        let mut m = Map::new();
        m.insert(
            "result_type".into(),
            Value::String(Self::RESULT_TYPE.to_string()),
        );
        m.insert("_force_finish".into(), Value::Bool(true));
        m
    }
}
