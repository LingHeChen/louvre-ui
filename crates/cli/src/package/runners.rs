//! Select from the release CLI's built-in runtime images. Only bytes compiled
//! into the CLI can be used as runners. No sidecar or project path is loaded.
use crate::{
    Result,
    native::{Images, Program},
};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

#[cfg(louvre_runners)]
const ARCHIVE: Option<&[u8]> = Some(include_bytes!(env!("LOUVRE_RUNTIME_ARCHIVE")));
#[cfg(not(louvre_runners))]
const ARCHIVE: Option<&[u8]> = None;
const COUNT: usize = 4;
const ENTRY: usize = 8 + 32;
const START: usize = 6 + ENTRY * COUNT;
const LIMIT: u64 = 128 * 1024 * 1024;

// Keep in sync with the four combinations checked by build_runtimes.py.
fn profile(images: &Images) -> Result<usize> {
    let mut selection = 0;
    for image in images.values() {
        if let Program::Service(name) = &image.program {
            selection |= match name.as_str() {
                "tray" => 1,
                "http" | "ws" | "sse" | "tcp" | "udp" => 2,
                _ => return Err(format!("unknown runtime capability {name}").into()),
            }
        }
    }
    Ok(selection)
}

pub(super) fn validate(images: &Images) -> Result<()> {
    let active =
        usize::from(cfg!(feature = "tray")) | (usize::from(cfg!(feature = "network")) << 1);
    let needed = profile(images)?;
    if needed & !active != 0 || (option_env!("LOUVRE_TEMPLATE").is_some() && needed != active) {
        return Err("native packages do not match this runtime image".into());
    }
    Ok(())
}

pub(super) fn resolve(images: &Images) -> Result<Vec<u8>> {
    if let Some(archive) = ARCHIVE {
        unpack(archive, profile(images)?)
    } else {
        // A source checkout can still build a working application without
        // preparing release templates. It uses the same version's local CLI.
        Ok(std::fs::read(std::env::current_exe()?)?)
    }
}

fn unpack(archive: &[u8], selection: usize) -> Result<Vec<u8>> {
    if !archive.starts_with(b"LVRT1") || archive.len() <= START || selection >= COUNT {
        return Err("invalid runtime image index".into());
    }
    let mut offset = 0;
    let mut length = 0;
    let mut digest = &[][..];
    for (index, entry) in archive[6..START].chunks_exact(ENTRY).enumerate() {
        let size = u64::from_le_bytes(entry[..8].try_into()?);
        if !(1..=LIMIT).contains(&size) {
            return Err("invalid runtime image size".into());
        }
        if index == selection {
            length = size;
            digest = &entry[8..];
            break;
        }
        offset += size;
    }
    let body = &archive[START..];
    let mut decoder: Box<dyn Read + '_> = match archive[5] {
        0 => Box::new(flate2::read::ZlibDecoder::new(body)),
        1 => Box::new(ruzstd::decoding::StreamingDecoder::new(body)?),
        _ => return Err("unsupported runtime compression".into()),
    };
    if io::copy(&mut decoder.by_ref().take(offset), &mut io::sink())? != offset {
        return Err("truncated runtime archive".into());
    }
    let mut result = vec![0; length as usize];
    decoder.read_exact(&mut result)?;
    if &Sha256::digest(&result)[..] != digest {
        return Err("runtime image checksum mismatch".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn selected_image_is_verified_before_packaging() -> Result<()> {
        let mut archive = b"LVRT1\x00".to_vec();
        let mut encoder = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        for size in 1..=4u64 {
            let data = vec![size as u8; size as usize];
            archive.extend_from_slice(&size.to_le_bytes());
            archive.extend_from_slice(&Sha256::digest(&data));
            encoder.write_all(&data)?;
        }
        archive.extend_from_slice(&encoder.finish()?);
        for i in 0..4 {
            assert_eq!(unpack(&archive, i)?, vec![i as u8 + 1; i + 1]);
        }
        archive[6 + ENTRY + 8] ^= 1;
        assert!(unpack(&archive, 1).is_err());
        assert!(unpack(&archive[..START], 0).is_err());
        assert!(unpack(&archive, 4).is_err());
        Ok(())
    }

    #[test]
    fn release_images_are_distinct_and_readable() -> Result<()> {
        if let Some(archive) = ARCHIVE {
            let mut hashes = std::collections::BTreeSet::new();
            for i in 0..COUNT {
                let bytes = unpack(archive, i)?;
                assert!(hashes.insert(Sha256::digest(bytes)));
            }
        }
        Ok(())
    }
}
