use serde::{Deserialize, Serialize};

/// Token usage metadata from LLM response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageMetadata {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub total_tokens: u64,
    #[serde(default)]
    pub cache_tokens: u64,
    #[serde(default)]
    pub model_name: String,
}

impl UsageMetadata {
    pub fn new(input: u64, output: u64) -> Self {
        Self {
            input_tokens: input,
            output_tokens: output,
            total_tokens: input + output,
            cache_tokens: 0,
            model_name: String::new(),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "input_tokens": self.input_tokens,
            "output_tokens": self.output_tokens,
            "total_tokens": self.total_tokens,
            "cache_tokens": self.cache_tokens,
            "model_name": self.model_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_metadata_new() {
        let u = UsageMetadata::new(100, 200);
        assert_eq!(u.input_tokens, 100);
        assert_eq!(u.output_tokens, 200);
        assert_eq!(u.total_tokens, 300);
        assert_eq!(u.cache_tokens, 0);
    }

    #[test]
    fn usage_metadata_to_json() {
        let u = UsageMetadata::new(50, 150);
        let json = u.to_json();
        assert_eq!(json["input_tokens"], 50);
        assert_eq!(json["total_tokens"], 200);
    }

    #[test]
    fn usage_metadata_serde_roundtrip() {
        let u = UsageMetadata::new(10, 20);
        let json = serde_json::to_string(&u).unwrap();
        let back: UsageMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(u, back);
    }
}
