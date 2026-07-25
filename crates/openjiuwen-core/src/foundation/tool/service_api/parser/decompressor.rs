//! Gzip and Deflate decompressors.
//!
//! Mirrors Java `GzipDecompressor` (Java only shipped a gzip class; the
//! registry also references a `DeflateDecompressor` whose source lives in
//! the same package). Both use `flate2` (workspace dep) instead of
//! `java.util.zip`. The gzip path mirrors Java's raw-deflate fallback when
//! the gzip header is missing; the deflate path mirrors Java's
//! zlib-then-raw fallback.

use std::io::Read;

use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::tool::service_api::parser::traits::BaseResponseDecompressor;

/// Read a `flate2` decoder fully into a `Vec<u8>`. The closure form keeps
/// the per-decoder error formatting close to the call site while avoiding
/// duplicated buffer-fill code.
fn read_to_end<R: Read>(mut reader: R) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf)?;
    Ok(buf)
}

/// GZIP decompressor — mirrors Java `GzipDecompressor`.
///
/// Java tries `GZIPInputStream` first, then falls back to raw deflate
/// (`Inflater(nowrap=true)`) when the gzip header is absent. `flate2::GzDecoder`
/// accepts both gzip-framed and raw-deflate streams in practice, but to
/// preserve the Java observable behavior we attempt gzip first and fall back
/// to a raw DeflateDecoder on failure.
pub struct GzipDecompressor;

impl GzipDecompressor {
    pub fn new() -> Self {
        GzipDecompressor
    }
}

impl Default for GzipDecompressor {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseResponseDecompressor for GzipDecompressor {
    fn can_decompress(&self, encoding: &str) -> bool {
        let lower = encoding.to_ascii_lowercase();
        lower == "gzip" || lower == "x-gzip"
    }

    fn decompress(&self, data: &[u8]) -> Result<Vec<u8>, BaseError> {
        // Try gzip-framed first.
        match read_to_end(GzDecoder::new(data)) {
            Ok(out) => Ok(out),
            Err(e) => {
                // Fallback: raw deflate (no gzip header), mirroring Java's
                // `Inflater(nowrap=true)` path.
                match read_to_end(DeflateDecoder::new(data)) {
                    Ok(out) => Ok(out),
                    Err(_e2) => Err(build_error(
                        StatusCode::ToolRestfulApiResponseProcessError,
                        format!("GZIP decompression failed: {}", e),
                    )),
                }
            }
        }
    }
}

/// Deflate decompressor — mirrors Java `DeflateDecompressor` (package peer
/// of `GzipDecompressor`). Tries the zlib-wrapped form first; if that fails,
/// retries with raw deflate (no zlib wrapper).
pub struct DeflateDecompressor;

impl DeflateDecompressor {
    pub fn new() -> Self {
        DeflateDecompressor
    }
}

impl Default for DeflateDecompressor {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseResponseDecompressor for DeflateDecompressor {
    fn can_decompress(&self, encoding: &str) -> bool {
        let lower = encoding.to_ascii_lowercase();
        lower == "deflate"
    }

    fn decompress(&self, data: &[u8]) -> Result<Vec<u8>, BaseError> {
        // Try zlib-wrapped first.
        match read_to_end(ZlibDecoder::new(data)) {
            Ok(out) => Ok(out),
            Err(e) => {
                // Fallback: raw deflate (no zlib wrapper).
                match read_to_end(DeflateDecoder::new(data)) {
                    Ok(out) => Ok(out),
                    Err(_e2) => Err(build_error(
                        StatusCode::ToolRestfulApiResponseProcessError,
                        format!("Deflate decompression failed: {}", e),
                    )),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{
        write::{DeflateEncoder, GzEncoder, ZlibEncoder},
        Compression,
    };
    use std::io::Write;

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut e = GzEncoder::new(Vec::new(), Compression::default());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    fn zlib(bytes: &[u8]) -> Vec<u8> {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    fn raw_deflate(bytes: &[u8]) -> Vec<u8> {
        let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn gzip_can_decompress_recognizes_gzip_and_x_gzip() {
        let d = GzipDecompressor::new();
        assert!(d.can_decompress("gzip"));
        assert!(d.can_decompress("GZIP"));
        assert!(d.can_decompress("x-gzip"));
        assert!(d.can_decompress("X-Gzip"));
        assert!(!d.can_decompress("deflate"));
        assert!(!d.can_decompress(""));
    }

    #[test]
    fn gzip_decompress_round_trip() {
        let d = GzipDecompressor::new();
        let original = b"the quick brown fox jumps over the lazy dog".repeat(5);
        let compressed = gzip(&original);
        let out = d.decompress(&compressed).unwrap();
        assert_eq!(out, original);
    }

    #[test]
    fn gzip_decompress_falls_back_to_raw_deflate() {
        // Raw-deflate stream has no gzip header; GzDecoder will fail and the
        // fallback path should recover the original bytes.
        let d = GzipDecompressor::new();
        let original = b"fallback path payload".repeat(8);
        let compressed = raw_deflate(&original);
        let out = d.decompress(&compressed).unwrap();
        assert_eq!(out, original);
    }

    #[test]
    fn gzip_decompress_invalid_input_errors() {
        let d = GzipDecompressor::new();
        let res = d.decompress(b"definitely not gzip");
        assert!(res.is_err());
        let err = res.unwrap_err();
        assert_eq!(err.status(), StatusCode::ToolRestfulApiResponseProcessError);
    }

    #[test]
    fn deflate_can_decompress_only_deflate() {
        let d = DeflateDecompressor::new();
        assert!(d.can_decompress("deflate"));
        assert!(d.can_decompress("DEFLATE"));
        assert!(!d.can_decompress("gzip"));
        assert!(!d.can_decompress(""));
    }

    #[test]
    fn deflate_decompress_zlib_round_trip() {
        let d = DeflateDecompressor::new();
        let original = b"zlib-wrapped payload".repeat(6);
        let compressed = zlib(&original);
        let out = d.decompress(&compressed).unwrap();
        assert_eq!(out, original);
    }

    #[test]
    fn deflate_decompress_falls_back_to_raw() {
        // Raw deflate (no zlib wrapper) — must exercise the fallback path.
        let d = DeflateDecompressor::new();
        let original = b"raw-deflate payload".repeat(7);
        let compressed = raw_deflate(&original);
        let out = d.decompress(&compressed).unwrap();
        assert_eq!(out, original);
    }

    #[test]
    fn deflate_decompress_invalid_input_errors() {
        let d = DeflateDecompressor::new();
        let res = d.decompress(b"definitely not deflate");
        assert!(res.is_err());
    }
}
