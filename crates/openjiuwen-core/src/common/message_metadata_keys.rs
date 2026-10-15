//! Key constants stamped onto chat messages by the message stamper.
//! Mirrors Java `MessageMetadataKeys` (final class holding
//! `public static final String` constants), ported as a unit struct exposing
//! associated `&str` constants.
//!
//! 2026-10-10：自 `duplexagent::schema` 下沉至此（纯常量、零依赖），与同批
//! 下沉的 `in_flight_delegation_keys` 一起，供 `single_agent::rail_writeback`
//! 在不下行命名 `duplexagent` 的前提下读同一组 key。写入方仍在
//! `duplexagent::schema::message_stamper`。

/// Key constants stamped onto chat messages by the duplex message stamper.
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
