//! UA turn-sequence metadata helpers shared by scheduler / react without
//! depending on root assembly. Mirrors Java `UaTurnSeqSupport`.

use serde_json::Value;

use crate::controller::schema::event::Event;
use crate::controller::task::Task;

/// Metadata key for the UA turn sequence number.
pub const UA_TURN_SEQ_METADATA_KEY: &str = "ua_turn_seq";

/// Resolve the UA turn sequence stamped on an event (`-1` if absent) -
/// mirrors Java `resolveUaTurnSeq(Event)`.
pub fn resolve_ua_turn_seq_event(event: &Event) -> i32 {
    resolve_from_metadata(event.metadata.as_ref())
}

/// Resolve the UA turn sequence stamped on a task (`-1` if absent) - mirrors
/// Java `resolveUaTurnSeq(Task)`.
pub fn resolve_ua_turn_seq_task(task: &Task) -> i32 {
    resolve_from_metadata(task.metadata.as_ref())
}

/// Stamp the UA turn sequence onto an event (no-op when `ua_turn_seq < 0`) -
/// mirrors Java `stampUaTurnSeq(Event, int)`.
pub fn stamp_ua_turn_seq_event(event: &mut Event, ua_turn_seq: i32) {
    if ua_turn_seq >= 0 {
        stamp_metadata(&mut event.metadata, ua_turn_seq);
    }
}

/// Stamp the UA turn sequence onto a task (no-op when `ua_turn_seq < 0`) -
/// mirrors Java `stampUaTurnSeq(Task, int)`.
pub fn stamp_ua_turn_seq_task(task: &mut Task, ua_turn_seq: i32) {
    if ua_turn_seq >= 0 {
        stamp_metadata(&mut task.metadata, ua_turn_seq);
    }
}

fn resolve_from_metadata(metadata: Option<&Value>) -> i32 {
    // Java `Number.intValue()` truncates floats (3.7 -> 3).
    metadata
        .and_then(|m| m.as_object())
        .and_then(|o| o.get(UA_TURN_SEQ_METADATA_KEY))
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .map(|n| n as i32)
        .unwrap_or(-1)
}

fn stamp_metadata(metadata: &mut Option<Value>, ua_turn_seq: i32) {
    let mut map = metadata
        .as_ref()
        .and_then(|m| m.as_object())
        .cloned()
        .unwrap_or_default();
    map.insert(
        UA_TURN_SEQ_METADATA_KEY.to_string(),
        Value::from(ua_turn_seq),
    );
    *metadata = Some(Value::Object(map));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::{Event, EventType};

    #[test]
    fn stamp_and_resolve_event() {
        let mut e = Event::new(EventType::Input);
        assert_eq!(resolve_ua_turn_seq_event(&e), -1);
        stamp_ua_turn_seq_event(&mut e, 3);
        assert_eq!(resolve_ua_turn_seq_event(&e), 3);
        stamp_ua_turn_seq_event(&mut e, -1); // no-op
        assert_eq!(resolve_ua_turn_seq_event(&e), 3);
    }
}
