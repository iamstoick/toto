//! UTF-8 string/bytes codec (pure Rust, no native library).
//!
//! Toto strings are Rust `String`s (always valid UTF-8), but wire and
//! file data arrives as `Array<int>` bytes. These two functions are
//! the validated bridge behind `gzv.std/bytes` (`bytes_utf8_encode`
//! / `bytes_utf8_decode`): encoding cannot fail, decoding rejects
//! non-UTF-8 with a fixed error string (no library wording, so
//! goldens hold on every platform).

/// Encode a string as its UTF-8 bytes. Infallible: every `String`
/// is valid UTF-8 by construction.
pub fn str_encode_utf8(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

/// Decode bytes as UTF-8. Any invalid sequence is one fixed string —
/// no library wording, so error goldens are platform-stable.
pub fn str_decode_utf8(data: &[u8]) -> Result<String, String> {
    std::str::from_utf8(data)
        .map(|s| s.to_string())
        .map_err(|_| "decode: invalid UTF-8".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_multibyte() {
        let s = "café ☃ 日本";
        let enc = str_encode_utf8(s);
        assert!(enc.len() > s.chars().count(), "multibyte expands");
        assert_eq!(str_decode_utf8(&enc).expect("decode"), s);
    }

    #[test]
    fn empty_round_trips() {
        assert_eq!(str_encode_utf8(""), Vec::<u8>::new());
        assert_eq!(str_decode_utf8(&[]).expect("decode"), "");
    }

    #[test]
    fn invalid_utf8_keeps_stable_error() {
        let err = str_decode_utf8(&[0xff, 0xfe]).expect_err("must fail");
        assert_eq!(err, "decode: invalid UTF-8");
        // Truncated multi-byte sequence also fails.
        let err = str_decode_utf8(&[0xe2, 0x82]).expect_err("must fail");
        assert_eq!(err, "decode: invalid UTF-8");
    }
}
