//! Legacy event model. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.event.Event`.

pub mod event;

pub use event::{
    Event, EventContent, EventContext, EventPriority, EventSource, EventType, SourceType,
};
