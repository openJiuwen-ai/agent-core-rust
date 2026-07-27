//! JSON-line wire protocol (Java `MessageProtocol`).
//!
//! `serialize_message_to_stream` writes a `Message` as one JSON object + a
//! newline + flush. `deserialize_message_from_stream` reads lines, skipping
//! non-JSON lines (the child's stdout may contain stray log lines), and
//! returns `None` at EOF - matching Java's `MessageProtocol`.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::sync::Mutex;

use serde_json::Value;

use super::message::{Message, MessageType};

/// `MessageProtocol` is a namespace of free functions over a buffered stream
/// (Java marks it `final` with a private ctor). Rust mirrors it as a unit
/// struct with associated fns so callers can write
/// `MessageProtocol::serialize_message_to_stream(...)`.
pub struct MessageProtocol;

impl MessageProtocol {
    /// Serialize `message` to `writer` as JSON + newline + flush (Java
    /// `serializeMessageToStream`). The caller holds any synchronization
    /// (Java uses an `ioLock` / `writerLock`); here we only do the write.
    /// Accepts any `Write` (a `BufWriter<ChildStdin>` in the handle, a
    /// `BufWriter<Vec<u8>>` in tests).
    pub fn serialize_message_to_stream(
        message: &Message,
        writer: &mut impl Write,
    ) -> std::io::Result<()> {
        let line = serde_json::to_string(message)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        writer.write_all(line.as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()
    }

    /// Read the next protocol `Message` from `reader`, skipping non-JSON lines
    /// (Java `deserializeMessageFromStream`). Returns `None` at EOF. Accepts
    /// any `BufRead` (a `BufReader<ChildStdout>` in the handle, a
    /// `BufReader<Cursor<_>>` in tests).
    pub fn deserialize_message_from_stream(
        reader: &mut impl BufRead,
    ) -> std::io::Result<Option<Message>> {
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 {
                return Ok(None); // EOF
            }
            let trimmed = line.trim_end_matches(['\n', '\r']);
            if trimmed.is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(v) => match Message::from_value_obj(&v) {
                    Some(m) => return Ok(Some(m)),
                    None => continue, // valid JSON but not a spawn message
                },
                Err(_) => continue, // non-JSON log line - skip (matches Java)
            }
        }
    }

    /// Serialize a message to a owned JSON line (no trailing newline) - used
    /// by the JNI bridge where the writer is held on the java side.
    pub fn serialize_to_string(message: &Message) -> std::io::Result<String> {
        serde_json::to_string(message)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

impl Message {
    /// Reconstruct a `Message` from a parsed JSON value, tolerating unknown
    /// `type` strings (treated as a non-message - returns `None` so the caller
    /// skips the line, matching Java's skip-non-JSON behavior).
    pub(crate) fn from_value_obj(v: &Value) -> Option<Message> {
        let type_str = v.get("type")?.as_str()?;
        let message_type = MessageType::from_value(type_str)?;
        let payload = v.get("payload").cloned();
        let timestamp = v
            .get("timestamp")
            .and_then(|t| t.as_str())
            .map(|s| s.to_string());
        let message_id = v
            .get("message_id")
            .and_then(|t| t.as_str())
            .map(|s| s.to_string());
        Some(Message {
            message_type,
            payload,
            timestamp,
            message_id,
        })
    }
}

/// A `Send + Sync` line writer wrapping a `BufWriter` so a background drain
/// thread (stdout/stderr readers in [`super::handle::SpawnedProcessHandle`])
/// can feed lines into the parent without exposing the raw writer.
pub type LineWriter = Mutex<BufWriter<Box<dyn Write + Send>>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::spawn::config::SpawnConfig;
    use std::io::Cursor;

    #[test]
    fn serialize_deserialize_roundtrip() {
        let msg = Message::with_id(
            MessageType::Input,
            serde_json::json!({"agent_config": {}, "inputs": {}}),
            "abc-123",
        );
        let buf: Vec<u8> = Vec::new();
        let mut writer = BufWriter::new(buf);
        MessageProtocol::serialize_message_to_stream(&msg, &mut writer).unwrap();
        let buf = writer.into_inner().unwrap();
        let s = String::from_utf8(buf).unwrap();
        assert!(s.ends_with('\n'));
        assert!(s.contains("\"message_id\":\"abc-123\""));

        let mut reader = BufReader::new(Cursor::new(s.into_bytes()));
        let back = MessageProtocol::deserialize_message_from_stream(&mut reader)
            .unwrap()
            .unwrap();
        assert_eq!(back.message_type, MessageType::Input);
        assert_eq!(back.message_id(), "abc-123");
    }

    #[test]
    fn deserialize_skips_non_json_lines() {
        let raw = "this is a log line\n{\"type\":\"DONE\",\"payload\":{},\"message_id\":\"m1\"}\nalso not json\n";
        let mut reader = BufReader::new(Cursor::new(raw.as_bytes().to_vec()));
        let msg = MessageProtocol::deserialize_message_from_stream(&mut reader)
            .unwrap()
            .unwrap();
        assert_eq!(msg.message_type, MessageType::Done);
        assert_eq!(msg.message_id(), "m1");
    }

    #[test]
    fn deserialize_eof_returns_none() {
        let mut reader = BufReader::new(Cursor::new(Vec::new()));
        assert!(MessageProtocol::deserialize_message_from_stream(&mut reader)
            .unwrap()
            .is_none());
    }

    #[test]
    fn spawn_config_serializes_camel_case_keys() {
        let c = SpawnConfig::default();
        let v: Value = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(v["healthCheckInterval"], 5.0);
        assert_eq!(v["shutdownTimeout"], 10.0);
        assert_eq!(v["healthCheckTimeout"], 3.0);
    }
}
