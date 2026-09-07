//! Key constants stamped onto chat messages by the message stamper.
//! Mirrors Java `MessageMetadataKeys` (final class holding
//! `public static final String` constants), ported as a unit struct exposing
//! associated `&str` constants.

/// Key constants stamped onto chat messages by
/// [`crate::duplexagent::schema::message_stamper`].
/// Mirrors Java `MessageMetadataKeys`.
pub struct MessageMetadataKeys;
impl MessageMetadataKeys {
    pub const TASK_REF_KEY: &str = "task_ref";
    pub const UATA_TAG_KEY: &str = "uata_tag";
    pub const UA_TURN_SEQ_KEY: &str = "ua_turn_seq";
    pub const MODEL_CALL_EPHEMERAL_KEY: &str = "model_call_ephemeral";
    pub const METADATA_BACKGROUND_COMPLETION: &str = "background_completion";
    pub const METADATA_EVENT_ID: &str = "event_id";
}
