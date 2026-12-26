//! Keep the on-disk payload a single ordinary zlib stream. Independently
//! compress large base64 values so editing a module does not recompress
//! megabytes of unchanged native workers, images or other modules.
use super::{MAX_PACKED, Result};
use crate::optimize::BuildCache;
use flate2::{Compression, write::DeflateEncoder};
use std::io::Write;

const LARGE: usize = 32 * 1024;

fn block(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut writer = DeflateEncoder::new(Vec::new(), Compression::default());
    writer.write_all(bytes)?;
    // flate2's sync flush ends on a byte boundary with BFINAL unset.
    // Take the buffer before Drop adds a final block. A new encoder for
    // the following block cannot refer to a previous block's history.
    writer.flush()?;
    let block = std::mem::take(writer.get_mut());
    if !block.ends_with(&[0, 0, 255, 255]) {
        return Err("incomplete DEFLATE sync flush".into());
    }
    Ok(block)
}

pub(super) fn encode(raw: &str, cache: &BuildCache) -> Result<Vec<u8>> {
    // RFC 1950 header for DEFLATE, 32 KiB window, default compression.
    let mut output = vec![0x78, 0x9c];
    let mut start = 0;
    if raw.len() >= LARGE {
        // Quotes are just stable boundaries around base64. Escaped quotes
        // are harmless: this only partitions bytes, never parses JSON.
        let mut offset = 0;
        for value in raw.split('"') {
            let end = offset + value.len();
            if value.len() >= LARGE {
                if start < offset {
                    output.extend(block(&raw.as_bytes()[start..offset])?);
                }
                let data = value.as_bytes();
                output.extend(cache.payload(data, || block(data))?);
                if output.len() > MAX_PACKED {
                    return Err("application exceeds the 64 MiB compressed size limit".into());
                }
                start = end;
            }
            offset = end + 1;
        }
    }
    // Finish just once. No concatenated zlib streams or new reader needed.
    let mut writer = DeflateEncoder::new(output, Compression::default());
    writer.write_all(&raw.as_bytes()[start..])?;
    let mut bytes = writer.finish()?;
    bytes.extend_from_slice(&adler2::adler32_slice(raw.as_bytes()).to_be_bytes());
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::bufread::ZlibDecoder;
    use std::io::Read;

    fn roundtrip(raw: &str) -> Result<()> {
        let packed = encode(raw, &BuildCache::default())?;
        let mut decoder = ZlibDecoder::new(packed.as_slice());
        let mut restored = String::new();
        decoder.read_to_string(&mut restored)?;
        assert_eq!(restored, raw);
        assert!(decoder.into_inner().is_empty());
        Ok(())
    }

    #[test]
    fn one_zlib_member_handles_edge_boundaries_and_incompressible_workers() -> Result<()> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let mut input = vec![0; 512 * 1024];
        getrandom::fill(&mut input).unwrap();
        let worker = STANDARD.encode(input);
        for n in [0, 1, LARGE - 1, LARGE, LARGE + 1] {
            let field = "a".repeat(n);
            roundtrip(&field)?;
            roundtrip(&format!(
                r#"{{"备注":"\"试\"","a":"{field}","b":"{worker}","c":"{field}"}}"#
            ))?;
        }
        Ok(())
    }
}
