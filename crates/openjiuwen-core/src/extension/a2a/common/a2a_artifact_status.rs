//! DA→SA artifact lifecycle codes — mirrors Java `A2aArtifactStatus`.
//!
//! Carried in artifact / stream `metadata.status` (int). Distinct from A2A
//! TaskState (`working` / `input-required` / `completed`).
//!
//! | code | meaning |
//! |------|---------|
//! | 1 | assistant planned toolCalls (first-round seal) |
//! | 2 | tool execution result body (user-visible payload) |
//! | 3 | tool call started |
//! | 4 | tool call returned (lifecycle observe) |
//! | 5 | cross-DA gated park (wait SA sticky approve) |
//! | 6 | real human input_required (POI pick, confirm, …) |
//! | 7 | mid-flight progress |
//! | 8 | terminal answer / complete |
//! | 9 | error / cancelled |

use serde_json::{Map, Value};

/// Artifact / stream metadata key — Java `A2aArtifactStatus.META_KEY`.
pub const META_KEY: &str = "status";

pub const PLANNED_TOOLS: i64 = 1;
pub const TOOL_RESULT: i64 = 2;
pub const TOOL_CALL_START: i64 = 3;
pub const TOOL_CALL_DONE: i64 = 4;
pub const TOOL_CALL_GATED: i64 = 5;
pub const INPUT_REQUIRED: i64 = 6;
pub const DELEGATION_PROGRESS: i64 = 7;
pub const ANSWER_COMPLETE: i64 = 8;
pub const ERROR_OR_CANCELLED: i64 = 9;

// Pre-existing rust call-site aliases (same values as above).
pub const A2A_ARTIFACT_STATUS_KEY: &str = META_KEY;
pub const A2A_ARTIFACT_STATUS_TOOL_CALL_GATED: i64 = TOOL_CALL_GATED;
pub const A2A_ARTIFACT_STATUS_INPUT_REQUIRED: i64 = INPUT_REQUIRED;
pub const A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS: i64 = DELEGATION_PROGRESS;
pub const A2A_ARTIFACT_STATUS_ANSWER_COMPLETE: i64 = ANSWER_COMPLETE;
pub const A2A_ARTIFACT_STATUS_ERROR_OR_CANCELLED: i64 = ERROR_OR_CANCELLED;

/// Java `A2aArtifactStatus.put`.
pub fn put(metadata: &mut Map<String, Value>, status: i64) {
    metadata.insert(META_KEY.to_string(), Value::from(status));
}

/// Java `A2aArtifactStatus.read`.
pub fn read(metadata: Option<&Map<String, Value>>) -> Option<i64> {
    let raw = metadata?.get(META_KEY)?;
    // Java `value instanceof Number → number.intValue()`: fractional numbers
    // truncate and u64 wraps — any JSON number coerces.
    if let Some(n) = raw.as_i64() {
        return Some(n);
    }
    if let Some(n) = raw.as_u64() {
        return Some(n as i64);
    }
    if let Some(n) = raw.as_f64() {
        return Some(n as i64);
    }
    raw.as_str()
        .and_then(|s| s.trim().parse::<i64>().ok())
}

/// Java `A2aArtifactStatus.isLifecycleNoise` — UI / chat usually hides these.
pub fn is_lifecycle_noise(status: i64) -> bool {
    matches!(
        status,
        PLANNED_TOOLS | TOOL_CALL_START | TOOL_CALL_DONE | TOOL_CALL_GATED | DELEGATION_PROGRESS
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn put_read_round_trip() {
        let mut meta = Map::new();
        put(&mut meta, TOOL_CALL_GATED);
        assert_eq!(read(Some(&meta)), Some(TOOL_CALL_GATED));
        assert_eq!(meta.get(META_KEY), Some(&json!(5)));
    }

    #[test]
    fn lifecycle_noise_matches_java() {
        assert!(is_lifecycle_noise(PLANNED_TOOLS));
        assert!(is_lifecycle_noise(TOOL_CALL_GATED));
        assert!(is_lifecycle_noise(DELEGATION_PROGRESS));
        assert!(!is_lifecycle_noise(TOOL_RESULT));
        assert!(!is_lifecycle_noise(INPUT_REQUIRED));
        assert!(!is_lifecycle_noise(ANSWER_COMPLETE));
    }
}
