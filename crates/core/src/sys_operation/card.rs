use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::common::schema::BaseCard;

/// Operation mode — local or sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OperationMode {
    Local,
    Sandbox,
}

/// SysOperation card — metadata for system operation configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SysOperationCard {
    pub id: String,
    pub mode: OperationMode,
    pub work_config: serde_json::Value,
}

impl SysOperationCard {
    pub fn new(mode: OperationMode, work_config: serde_json::Value) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            mode,
            work_config,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sys_operation_card_new_local() {
        let card = SysOperationCard::new(
            OperationMode::Local,
            serde_json::json!({"work_dir": "/tmp"}),
        );
        assert_eq!(card.mode, OperationMode::Local);
        assert!(!card.id.is_empty());
        assert_eq!(card.work_config["work_dir"], "/tmp");
    }

    #[test]
    fn sys_operation_card_new_sandbox() {
        let card = SysOperationCard::new(OperationMode::Sandbox, serde_json::json!({}));
        assert_eq!(card.mode, OperationMode::Sandbox);
    }

    #[test]
    fn operation_mode_equality() {
        assert_eq!(OperationMode::Local, OperationMode::Local);
        assert_ne!(OperationMode::Local, OperationMode::Sandbox);
    }

    #[test]
    fn sys_operation_card_serde_roundtrip() {
        let card = SysOperationCard::new(
            OperationMode::Local,
            serde_json::json!({"work_dir": "/tmp"}),
        );
        let json = serde_json::to_string(&card).unwrap();
        let back: SysOperationCard = serde_json::from_str(&json).unwrap();
        assert_eq!(card.id, back.id);
        assert_eq!(card.mode, back.mode);
    }
}
