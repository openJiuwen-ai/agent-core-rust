use serde::{Deserialize, Serialize};

/// Base generation response from LLM (mirrors java `GenerationResponse`).
///
/// Carries the model name used for generation. The image / audio / video
/// response types flatten this base so the serde JSON matches the java POJO
/// (java uses lombok `@SuperBuilder` + `extends GenerationResponse`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct GenerationResponse {
    #[serde(default)]
    pub model: String,
}

/// Image generation response (mirrors java `ImageGenerationResponse`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ImageGenerationResponse {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default, rename = "images_base64")]
    pub images_base64: Vec<String>,
    #[serde(default)]
    pub created: Option<i32>,
}

/// Audio / speech generation response (mirrors java `AudioGenerationResponse`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct AudioGenerationResponse {
    #[serde(default)]
    pub model: String,
    #[serde(default, rename = "audio_url")]
    pub audio_url: String,
    /// Binary audio data (java `byte[]`).
    #[serde(default, rename = "audio_data")]
    pub audio_data: Vec<u8>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default = "default_audio_format")]
    pub format: String,
}

fn default_audio_format() -> String {
    "mp3".to_string()
}

/// Video generation response (mirrors java `VideoGenerationResponse`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct VideoGenerationResponse {
    #[serde(default)]
    pub model: String,
    #[serde(default, rename = "video_url")]
    pub video_url: String,
    /// Binary video data (java `byte[]`).
    #[serde(default, rename = "video_data")]
    pub video_data: Vec<u8>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub resolution: String,
    #[serde(default = "default_video_format")]
    pub format: String,
}

fn default_video_format() -> String {
    "mp4".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_response_serde_roundtrip() {
        let r = ImageGenerationResponse {
            model: "dall-e-3".to_string(),
            images: vec!["http://x/a.png".to_string()],
            images_base64: vec![],
            created: Some(1700000000),
        };
        let json = serde_json::to_string(&r).unwrap();
        let back: ImageGenerationResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(r, back);
    }

    #[test]
    fn audio_response_serde_default_format_is_mp3() {
        // serde default applies on deserialization (mirrors java @Builder.Default,
        // which sets format="mp3" at build time, not at no-arg construction).
        let r: AudioGenerationResponse = serde_json::from_str("{}").unwrap();
        assert_eq!(r.format, "mp3");
    }

    #[test]
    fn video_response_serde_default_format_is_mp4() {
        let r: VideoGenerationResponse = serde_json::from_str("{}").unwrap();
        assert_eq!(r.format, "mp4");
    }
}
