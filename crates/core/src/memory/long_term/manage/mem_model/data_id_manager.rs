//! `DataIdManager` — the port of
//! `openjiuwen/core/memory/manage/mem_model/data_id_manager.py`.
//!
//! Upstream's whole file is one method that mints an id for a memory item. The
//! engine builds the manager once and hands it to the extractor
//! (`long_term_memory.py:303`, `:311`), which calls it per extracted fragment
//! and summary (`process/extract/generation.py:216`, `:245`).
//!
//! # Layout (unchanged from upstream, `:11-17`)
//!
//! ```text
//! 6 bytes   millisecond timestamp, low 48 bits, big-endian
//! 3 bytes   OS randomness
//! 3 bytes   low 24 bits of a hash of user_id, big-endian
//! ```
//!
//! Twelve bytes, hex-encoded to 24 characters. The layout is preserved because
//! the parts are what make the id usable: the timestamp orders ids minted in
//! one run, the random middle keeps two ids minted in the same millisecond
//! apart, and the user suffix ties an id to the user it was minted for.
//!
//! # Divergences (documented)
//!
//! 1. **`generate_next_id` is not `async`.** Upstream's `async def` awaits
//!    nothing — `secrets` and `struct` are both synchronous — so the port drops
//!    the `await` the call sites would otherwise carry. It is otherwise
//!    unchanged, and infallible (divergence 4).
//! 2. **`hash(user_id)` becomes FNV-1a.** Python salts `hash()` of a `str` per
//!    process (`PYTHONHASHSEED`), so upstream's ids are *not* reproducible
//!    across runs anyway; the port substitutes a fixed FNV-1a-64 over the UTF-8
//!    bytes and masks it to 24 bits, which makes the user suffix deterministic
//!    (and therefore testable).
//! 3. **The randomness comes from `OsRng`, reached through `aes_gcm`.** It is
//!    upstream's `secrets.token_bytes(3)` — the OS entropy source.
//!    [`aes_gcm::aead`] re-exports `rand_core`'s `OsRng`, and the crate already
//!    depends on `aes_gcm` for the storage codec (D9), so the port reaches it
//!    there rather than adding a second dependency that carries the same source.
//! 4. **No error channel.** Upstream's `secrets.token_bytes` raises only if the
//!    OS entropy source fails, and the port's `OsRng::fill_bytes` has the same
//!    failure mode with the same consequence (it panics, as the codec's
//!    nonce generation already does). [`DataIdManager::generate_next_id`] is
//!    therefore infallible.

use aes_gcm::aead::OsRng;
use aes_gcm::aead::rand_core::RngCore;
use chrono::Utc;

/// Python `DataIdManager` (`data_id_manager.py:8`).
///
/// Stateless — the class exists upstream only as the injection point the
/// extractor holds (`generation.py:27`), and the port keeps that shape.
#[derive(Clone, Copy, Debug, Default)]
pub struct DataIdManager;

impl DataIdManager {
    /// `DataIdManager()` — the constructor takes nothing (`:8`).
    pub fn new() -> Self {
        Self
    }

    /// `generate_next_id` (`:10-17`) — a 12-byte, 24-hex-character id.
    pub fn generate_next_id(&self, user_id: &str) -> String {
        // `int(time.time() * 1000) & 0xFFFFFFFFFFFF` — milliseconds, low 48
        // bits (`:11`).
        let millis = Utc::now().timestamp_millis() as u64;
        let timestamp = millis & 0xFFFF_FFFF_FFFF;

        // `secrets.token_bytes(3)` (`:12`).
        let mut random = [0u8; 3];
        OsRng.fill_bytes(&mut random);

        // `hash(user_id) & 0xFFFFFF` (`:13`) — FNV-1a instead of the salted
        // builtin (divergence 2).
        let hashed = fnv1a_64(user_id.as_bytes()) as u32 & 0x00FF_FFFF;

        // `struct.pack(">Q", t)[2:] + r + struct.pack(">I", h)[1:]` (`:14-16`)
        // — the low 6 bytes of the timestamp, then 3 random bytes, then the low
        // 3 bytes of the hash.
        let mut raw = Vec::with_capacity(12);
        raw.extend_from_slice(&timestamp.to_be_bytes()[2..]);
        raw.extend_from_slice(&random);
        raw.extend_from_slice(&hashed.to_be_bytes()[1..]);

        // `raw.hex()` (`:17`).
        raw.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// FNV-1a, 64-bit — the deterministic stand-in for Python's salted `hash()`
/// (divergence 2).
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first 12 hex characters, as the millisecond timestamp the id was
    /// minted at.
    fn timestamp_of(id: &str) -> u64 {
        u64::from_str_radix(&id[..12], 16).expect("hex") & 0xFFFF_FFFF_FFFF
    }

    #[test]
    fn an_id_is_twenty_four_hex_characters() {
        // `:17` — 12 bytes hex-encoded.
        let id = DataIdManager::new().generate_next_id("user-1");
        assert_eq!(id.len(), 24);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(
            id.chars().all(|c| !c.is_ascii_uppercase()),
            "Python's `bytes.hex()` is lower-case"
        );
    }

    #[test]
    fn the_first_six_bytes_are_the_millisecond() {
        // `:11` + `:14` — the low 48 bits of `time.time() * 1000`.
        let id = DataIdManager::new().generate_next_id("user-1");
        let now = Utc::now().timestamp_millis() as u64 & 0xFFFF_FFFF_FFFF;
        assert!(
            now.abs_diff(timestamp_of(&id)) < 60_000,
            "id timestamp {} is not near now {now}",
            timestamp_of(&id)
        );
    }

    #[test]
    fn the_user_suffix_is_deterministic_and_user_dependent() {
        // `:13` + `:16` — the last 6 hex characters are the masked hash
        // (divergence 2 makes this assertable).
        let manager = DataIdManager::new();
        let first = manager.generate_next_id("user-1");
        let second = manager.generate_next_id("user-1");
        let other = manager.generate_next_id("user-2");

        assert_eq!(&first[18..], &second[18..], "one user, one suffix");
        assert_ne!(&first[18..], &other[18..], "different users differ");
    }

    #[test]
    fn the_middle_bytes_keep_same_millisecond_ids_apart() {
        // `:12` — three random bytes, so two ids minted back to back do not
        // collide (they usually share a millisecond).
        let manager = DataIdManager::new();
        assert_ne!(
            manager.generate_next_id("user-1"),
            manager.generate_next_id("user-1")
        );
    }

    #[test]
    fn the_default_manager_mints_ids_too() {
        assert_eq!(DataIdManager::default().generate_next_id("u").len(), 24);
    }

    #[test]
    fn fnv1a_matches_the_reference_vectors() {
        // The FNV-1a-64 test vectors, so the substitution is pinned to the
        // published algorithm rather than to this implementation.
        assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a_64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
    }
}
