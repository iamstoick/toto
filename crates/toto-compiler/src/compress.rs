// `compress` — gzip backend for Enterprise Wave 1 serialization.
//
// The `flate2` crate (pure-Rust DEFLATE via `miniz_oxide`: no C
// code, no system library, identical bytes on every platform)
// behind two one-shot byte functions. Toto calls these through
// `toto_rt_compress_gzip` / `toto_rt_decompress_gzip` (allowlisted
// in `ffi.rs`, refused by the JIT like the other byte-array
// surfaces). Format choice: gzip (RFC 1952) with default
// compression — interop is proven against the system `gzip`
// utility, not against our own bytes. Decompression failures are
// a fixed string (never library wording), so goldens hold on every
// platform.

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use std::io::{Read, Write};

/// Compress `data` to a gzip stream (RFC 1952, default level).
pub fn gzip_compress(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data)
        .map_err(|e| format!("compress: write failed: {e}"))?;
    enc.finish()
        .map_err(|e| format!("compress: finish failed: {e}"))
}

/// Maximum decompressed output (`32 MiB`). Bounds the gzip bomb:
/// a few kilobytes of input must not expand into gigabytes of
/// heap. Overshoot maps to the same fixed error string so goldens
/// stay platform-stable.
pub const MAX_DECOMPRESSED_BYTES: u64 = 32 * 1024 * 1024;

/// Decompress a gzip stream. Any failure (truncated, corrupt,
/// non-gzip input, or output past the cap) is one fixed string —
/// no library wording, so error goldens are platform-stable.
pub fn gzip_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    let dec = GzDecoder::new(data);
    let mut out = Vec::new();
    dec.take(MAX_DECOMPRESSED_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|_| "decompress: invalid gzip data".to_string())?;
    if out.len() as u64 > MAX_DECOMPRESSED_BYTES {
        return Err("decompress: invalid gzip data".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_small_payload() {
        let data = b"hello toto";
        let enc = gzip_compress(data).expect("compress");
        let dec = gzip_decompress(&enc).expect("decompress");
        assert_eq!(dec, data);
    }

    #[test]
    fn oversized_output_hits_the_cap_with_stable_error() {
        // Highly compressible input: must fail with the same fixed
        // string as corrupt input (no size oracle, goldens stable).
        let big = vec![0u8; (MAX_DECOMPRESSED_BYTES + 1024) as usize];
        let enc = gzip_compress(&big).expect("compress");
        assert!(enc.len() < 1024 * 1024, "fixture must be small");
        let err = gzip_decompress(&enc).expect_err("bomb must be refused");
        assert_eq!(err, "decompress: invalid gzip data");
    }

    #[test]
    fn corrupt_input_keeps_stable_error() {
        let err = gzip_decompress(b"not gzip at all").expect_err("must fail");
        assert_eq!(err, "decompress: invalid gzip data");
    }
}
