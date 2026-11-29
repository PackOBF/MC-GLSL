//! Size measurement: raw bytes and libdeflate raw DEFLATE (level 12).
//!
//! Uses the `libdeflater` crate 1.26.1, which bundles libdeflate 1.26, and
//! its raw DEFLATE API (`libdeflate_deflate_compress`), never gzip/zlib.

pub const LIBDEFLATE_VERSION: &str = "1.26 (libdeflater 1.26.1, bundled)";
pub const LEVEL: i32 = 12;

#[cfg(feature = "deflate")]
pub fn deflate_len(data: &[u8]) -> Option<u64> {
    use libdeflater::{CompressionLvl, Compressor};
    let mut c = Compressor::new(CompressionLvl::new(LEVEL).ok()?);
    let mut out = vec![0u8; c.deflate_compress_bound(data.len())];
    c.deflate_compress(data, &mut out).ok().map(|n| n as u64)
}

#[cfg(not(feature = "deflate"))]
pub fn deflate_len(_data: &[u8]) -> Option<u64> {
    None
}

#[cfg(all(test, feature = "deflate"))]
mod tests {
    use super::*;
    #[test]
    fn deflate_is_raw_and_deterministic() {
        let a = deflate_len(b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap();
        let b = deflate_len(b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap();
        assert_eq!(a, b);
        // raw DEFLATE has no zlib (2+4 bytes) or gzip (18 bytes) framing
        assert!(a < 8, "{a}");
        assert!(deflate_len(b"").unwrap() <= 5);
    }
}
