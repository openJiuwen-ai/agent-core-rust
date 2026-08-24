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
    /// Binary audio data as a base64 string.
    ///
    /// Mirrors java `AudioGenerationResponse.audioData` (`byte[]` with
    /// `@JsonProperty("audio_data")`). Jackson serializes `byte[]` as a
    /// base64 **string** by default; serde would serialize `Vec<u8>` as a
    /// JSON **number array**, which jackson cannot read back into `byte[]`.
    /// Storing base64 text keeps the two sides wire-compatible. Rust callers
    /// that obtain raw bytes must base64-encode before assigning (the
    /// `generate_speech` trait default is not-yet-implemented, so no encode
    /// site exists yet).
    #[serde(default, rename = "audio_data")]
    pub audio_data: String,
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
    /// Binary video data as a base64 string (see `AudioGenerationResponse::
    /// audio_data` for the base64-vs-array rationale; mirrors java `byte[]`).
    #[serde(default, rename = "video_data")]
    pub video_data: String,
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

    #[test]
    fn audio_response_audio_data_is_base64_string_not_array() {
        // jackson serializes java byte[] as a base64 string; serde Vec<u8>
        // would be a JSON number array (incompatible). The rust field is now
        // String so the wire format matches: a JSON string under audio_data.
        let r = AudioGenerationResponse {
            model: "tts-1".to_string(),
            audio_url: String::new(),
            audio_data: "base64-bytes-here".to_string(),
            duration: Some(1.5),
            format: "mp3".to_string(),
        };
        let json = serde_json::to_string(&r).unwrap();
        assert!(
            json.contains("\"audio_data\":\"base64-bytes-here\""),
            "audio_data must serialize as a JSON string: {}",
            json
        );
        let back: AudioGenerationResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back.audio_data, "base64-bytes-here");
    }

    #[test]
    fn video_response_video_data_is_base64_string() {
        let r = VideoGenerationResponse {
            model: "sora".to_string(),
            video_url: String::new(),
            video_data: "video-base64".to_string(),
            duration: None,
            resolution: "1080p".to_string(),
            format: "mp4".to_string(),
        };
        let json = serde_json::to_string(&r).unwrap();
        assert!(
            json.contains("\"video_data\":\"video-base64\""),
            "video_data must be a string: {}",
            json
        );
        let back: VideoGenerationResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back.video_data, "video-base64");
    }
}
