use serde::{Deserialize, Serialize};

/// Local work config — configuration for local system operation mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalWorkConfig {
    #[serde(default)]
    pub work_dir: Option<String>,
}

impl LocalWorkConfig {
    pub fn new(work_dir: Option<&str>) -> Self {
        Self {
            work_dir: work_dir.map(|s| s.to_string()),
        }
    }

    /// Serialize to serde_json::Value for use in SysOperationCard.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_work_config_new_with_dir() {
        let config = LocalWorkConfig::new(Some("/workspace"));
        assert_eq!(config.work_dir, Some("/workspace".to_string()));
    }

    #[test]
    fn local_work_config_new_no_dir() {
        let config = LocalWorkConfig::new(None);
        assert!(config.work_dir.is_none());
    }

    #[test]
    fn local_work_config_to_json() {
        let config = LocalWorkConfig::new(Some("/tmp"));
        let json = config.to_json();
        assert_eq!(json["work_dir"], "/tmp");
    }
}
