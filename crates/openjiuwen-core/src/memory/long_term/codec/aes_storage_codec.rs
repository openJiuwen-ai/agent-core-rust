//! `AesStorageCodec` — the port of `openjiuwen/core/memory/codec/aes_storage_codec.py`.
//!
//! The engine installs one on the memory index
//! ([`crate::memory::storage::memory_index::MemoryIndex::set_storage_codec`],
//! `long_term_memory.py:300`) to transparently encrypt each memory document's
//! `text` field. The wire format is upstream's, byte for byte:
//!
//! ```text
//! hex(nonce[12]) + hex(tag[16]) + hex(ciphertext)
//! ```
//!
//! # Divergences (documented)
//!
//! 1. **The crypt is called directly (D9).** Upstream looks the primitive up in
//!    a `CryptUtils` registry (`CryptUtils.get_crypt("aes_gcm")`) and bails out
//!    with a passthrough if the lookup misses;
//!    `openjiuwen-core`'s `common/security.rs` has no crypt registry, so this
//!    is a real AES-256-GCM call against the `aes-gcm` crate. The "crypt not
//!    registered" branch disappears — it could never fire upstream either, since
//!    `crypt_utils.py:114` registers the AES-GCM crypt at import time.
//! 2. **`encode` / `decode` never return `Err`.** Upstream wraps the whole body
//!    in `try/except`, logging a warning and returning the input unchanged; the
//!    port keeps exactly that, including for a malformed key or a corrupted
//!    ciphertext. The fallible signature comes from the shared
//!    [`StorageCodec`] trait (other codecs may fail); this one does not, so a
//!    document that cannot be decrypted is stored/searched as-is rather than
//!    breaking the read — upstream's deliberate behaviour, preserved.
//! 3. **The nonce comes from `OsRng`.** Upstream uses
//!    `secrets.token_bytes(12)`; [`aes_gcm::aead::OsRng`] is the crate's
//!    equivalent CSPRNG (both are the OS entropy source).
//! 4. **The key length is validated inside, not at construction.** Upstream's
//!    `AesGcmCrypt._validate_key` raises `COMMON_ENCRYPTION_ERROR`; here the
//!    check runs in [`AesStorageCodec::encrypt`], whose error is logged and
//!    swallowed (divergence 2). The engine's config validator
//!    ([`crate::memory::long_term::config::MemoryEngineConfig::validate`])
//!    is what actually rejects a bad key, before a codec is built.
//! 5. **Hex is hand-rolled.** `aes-gcm` brings no hex codec and the crate has
//!    no `hex` dependency; the two small helpers below reproduce Python's
//!    `bytes.hex()` / `bytes.fromhex()` for the (lower-case, ASCII) format.

use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::common::security::AES_KEY_LENGTH;
use crate::memory::storage::memory_index::StorageCodec;

/// Python `NONCE_LENGTH` (`common/security/crypt_utils.py:15`).
const NONCE_LENGTH: usize = 12;
/// Python `TAG_LENGTH` (`common/security/crypt_utils.py:17`).
const TAG_LENGTH: usize = 16;

/// Python `AesStorageCodec` (`codec/aes_storage_codec.py:9`).
pub struct AesStorageCodec {
    key: Vec<u8>,
}

impl AesStorageCodec {
    /// `AesStorageCodec(key)` — an empty key turns encryption off
    /// (`aes_storage_codec.py:23-24`).
    pub fn new(key: Vec<u8>) -> Self {
        Self { key }
    }

    /// Whether this codec passes text through untouched.
    pub fn is_passthrough(&self) -> bool {
        self.key.is_empty()
    }

    /// The AES-256-GCM cipher, or `COMMON_ENCRYPTION_ERROR` for a wrong key
    /// length (divergence 4).
    fn cipher(&self) -> Result<Aes256Gcm, BaseError> {
        if self.key.len() != AES_KEY_LENGTH {
            return Err(encryption_error(format!(
                "Key must be {AES_KEY_LENGTH} bytes, got {}",
                self.key.len()
            )));
        }
        Aes256Gcm::new_from_slice(&self.key).map_err(|e| encryption_error(e.to_string()))
    }

    /// `AesGcmCrypt.encrypt` (`crypt_utils.py:44-49`) — `nonce|tag|ciphertext`,
    /// each hex, in that order.
    fn encrypt(&self, text: &str) -> Result<String, BaseError> {
        let cipher = self.cipher()?;
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);

        // `Aead::encrypt` appends the tag, so split it back off to lay the
        // fields out in upstream's order.
        let mut sealed = cipher
            .encrypt(&nonce, text.as_bytes())
            .map_err(|e| encryption_error(e.to_string()))?;
        let tag = sealed.split_off(sealed.len() - TAG_LENGTH);
        let ciphertext = sealed;

        Ok(format!(
            "{}{}{}",
            hex_encode(&nonce),
            hex_encode(&tag),
            hex_encode(&ciphertext)
        ))
    }

    /// `AesGcmCrypt.decrypt` (`crypt_utils.py:51-84`).
    fn decrypt(&self, data: &str) -> Result<String, BaseError> {
        let cipher = self.cipher()?;

        let min_len = (NONCE_LENGTH + TAG_LENGTH) * 2;
        let bytes = data.as_bytes();
        if bytes.len() < min_len {
            return Err(decryption_error(format!(
                "Ciphertext too short: expected at least {min_len} chars, got {}",
                bytes.len()
            )));
        }

        let nonce = hex_decode(&bytes[..NONCE_LENGTH * 2])?;
        let tag = hex_decode(&bytes[NONCE_LENGTH * 2..min_len])?;
        let ciphertext = hex_decode(&bytes[min_len..])?;

        let mut sealed = ciphertext;
        sealed.extend_from_slice(&tag);
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce), sealed.as_ref())
            .map_err(|e| decryption_error(e.to_string()))?;

        String::from_utf8(plaintext).map_err(|e| decryption_error(e.to_string()))
    }
}

impl StorageCodec for AesStorageCodec {
    /// `encode` (`aes_storage_codec.py:23`). An empty key or empty text passes
    /// through; any crypt failure is logged and the text is returned unchanged
    /// (divergence 2).
    fn encode(&self, text: &str) -> Result<String, BaseError> {
        if self.key.is_empty() || text.is_empty() {
            return Ok(text.to_string());
        }

        match self.encrypt(text) {
            Ok(encoded) => Ok(encoded),
            Err(err) => {
                log::warn!("[memory] Encrypt error via crypt: {err}");
                Ok(text.to_string())
            }
        }
    }

    /// `decode` (`aes_storage_codec.py:41`) — the same passthrough contract as
    /// [`Self::encode`].
    fn decode(&self, data: &str) -> Result<String, BaseError> {
        if self.key.is_empty() || data.is_empty() {
            return Ok(data.to_string());
        }

        match self.decrypt(data) {
            Ok(plaintext) => Ok(plaintext),
            Err(err) => {
                log::warn!("[memory] Decrypt error via crypt: {err}");
                Ok(data.to_string())
            }
        }
    }
}

/// `COMMON_ENCRYPTION_ERROR` (188006).
fn encryption_error(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::CommonEncryptionError)
        .with("error_msg", serde_json::Value::from(error_msg))
        .build("encryption failed")
}

/// `COMMON_DECRYPTION_ERROR` (188007).
fn decryption_error(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::CommonDecryptionError)
        .with("error_msg", serde_json::Value::from(error_msg))
        .build("decryption failed")
}

/// Python `bytes.hex()`.
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit((byte >> 4) as u32, 16).expect("nibble"));
        out.push(char::from_digit((byte & 0x0f) as u32, 16).expect("nibble"));
    }
    out
}

/// Python `bytes.fromhex()` — lower- or upper-case, nothing else (upstream's
/// inputs are all `bytes.hex()` output).
fn hex_decode(hex: &[u8]) -> Result<Vec<u8>, BaseError> {
    if !hex.len().is_multiple_of(2) {
        return Err(decryption_error(format!(
            "non-hexadecimal number found: odd length {}",
            hex.len()
        )));
    }

    let mut out = Vec::with_capacity(hex.len() / 2);
    for pair in hex.chunks(2) {
        let hi = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| decryption_error(format!("non-hexadecimal digit: {:?}", pair[0])))?;
        let lo = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| decryption_error(format!("non-hexadecimal digit: {:?}", pair[1])))?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Vec<u8> {
        vec![0x42u8; AES_KEY_LENGTH]
    }

    #[test]
    fn an_empty_key_passes_text_through() {
        // aes_storage_codec.py:23-24 — `not self._key` returns the input.
        let codec = AesStorageCodec::new(Vec::new());
        assert!(codec.is_passthrough());
        assert_eq!(codec.encode("hello").unwrap(), "hello");
        assert_eq!(codec.decode("hello").unwrap(), "hello");
    }

    #[test]
    fn empty_text_passes_through_even_with_a_key() {
        // aes_storage_codec.py:23 — `not text` is the other passthrough arm.
        let codec = AesStorageCodec::new(key());
        assert_eq!(codec.encode("").unwrap(), "");
        assert_eq!(codec.decode("").unwrap(), "");
    }

    #[test]
    fn round_trip_returns_the_original_text() {
        let codec = AesStorageCodec::new(key());
        for text in ["hello", "用户记忆", "a longer memory document with spaces"] {
            let encrypted = codec.encode(text).unwrap();
            assert_ne!(encrypted, text, "text should have been encrypted");
            assert_eq!(codec.decode(&encrypted).unwrap(), text);
        }
    }

    #[test]
    fn the_wire_format_is_nonce_then_tag_then_ciphertext() {
        // crypt_utils.py:49 — `f"{nonce.hex()}{tag.hex()}{cipher_text.hex()}"`.
        let codec = AesStorageCodec::new(key());
        let text = "abcdef";
        let encrypted = codec.encode(text).unwrap();

        // 12-byte nonce + 16-byte tag + 6-byte ciphertext, all hex.
        assert_eq!(
            encrypted.len(),
            (NONCE_LENGTH + TAG_LENGTH + text.len()) * 2
        );
        assert!(encrypted.chars().all(|c| c.is_ascii_hexdigit()));

        // Only the ciphertext differs between two encryptions of one text (the
        // nonce and tag are recomputed), so the round trip must still hold.
        let again = codec.encode(text).unwrap();
        assert_ne!(encrypted, again, "the nonce must be fresh per call");
        assert_eq!(codec.decode(&again).unwrap(), text);
    }

    #[test]
    fn a_tampered_ciphertext_decodes_to_itself() {
        // aes_storage_codec.py:49-57 — the failure is logged, not raised.
        let codec = AesStorageCodec::new(key());
        let encrypted = codec.encode("hello world").unwrap();
        let mut tampered = encrypted.clone();
        // Flip a ciphertext nibble (past nonce+tag).
        let idx = (NONCE_LENGTH + TAG_LENGTH) * 2;
        let flipped = if &tampered[idx..idx + 1] == "0" {
            "1"
        } else {
            "0"
        };
        tampered.replace_range(idx..idx + 1, flipped);

        assert_eq!(codec.decode(&tampered).unwrap(), tampered);
    }

    #[test]
    fn a_too_short_ciphertext_decodes_to_itself() {
        // aes_storage_codec.py:56-63 — shorter than nonce+tag.
        let codec = AesStorageCodec::new(key());
        assert_eq!(codec.decode("abc").unwrap(), "abc");
        // Exactly nonce+tag is long enough to parse but fails the tag check.
        let short = "a".repeat((NONCE_LENGTH + TAG_LENGTH) * 2);
        assert_eq!(codec.decode(&short).unwrap(), short);
    }

    #[test]
    fn a_wrong_length_key_falls_back_to_the_input() {
        // Divergence 4: the crypt raises, the codec swallows it.
        let codec = AesStorageCodec::new(vec![0u8; 16]);
        assert_eq!(codec.encode("hello").unwrap(), "hello");
        assert_eq!(codec.decode("deadbeef").unwrap(), "deadbeef");
    }

    #[test]
    fn a_different_key_decodes_to_the_ciphertext() {
        // `test_encrypt_decrypt_with_different_keys_fails` — upstream's
        // `crypt.decrypt` raises an authentication error; the codec's
        // `try/except` answers the ciphertext unchanged (divergence 2), so the
        // document survives the read instead of breaking it.
        let codec = AesStorageCodec::new(key());
        let other = AesStorageCodec::new(vec![0x24u8; AES_KEY_LENGTH]);

        let encrypted = codec.encode("secret").unwrap();
        assert_eq!(other.decode(&encrypted).unwrap(), encrypted);
    }

    #[test]
    fn hex_helpers_match_pythons() {
        assert_eq!(hex_encode(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
        assert_eq!(
            hex_decode(b"000fa5ff").unwrap(),
            vec![0x00, 0x0f, 0xa5, 0xff]
        );
        assert_eq!(hex_decode(b"ABCD").unwrap(), vec![0xab, 0xcd]);
        assert!(hex_decode(b"abc").is_err(), "odd length");
        assert!(hex_decode(b"zz").is_err(), "non-hex digit");
    }

    #[test]
    fn encoding_uses_a_fresh_nonce_each_time() {
        // crypt_utils.py:46 — `secrets.token_bytes(NONCE_LENGTH)`.
        let codec = AesStorageCodec::new(key());
        let first = codec.encode("same text").unwrap();
        let second = codec.encode("same text").unwrap();
        assert_ne!(
            &first[..NONCE_LENGTH * 2],
            &second[..NONCE_LENGTH * 2],
            "the nonce must differ"
        );
        // ... while the ciphertext body is identical GCM output for one key +
        // plaintext, modulo the nonce-derived keystream, so just check both
        // round-trip.
        assert_eq!(codec.decode(&first).unwrap(), "same text");
        assert_eq!(codec.decode(&second).unwrap(), "same text");
    }
}
