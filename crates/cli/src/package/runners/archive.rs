//! LVRT3 has independent compressed frames and an optional shared dictionary.
//! The chain is bounded to two dictionaries. LVRT1/2 were one stream.
//! Planning only inspects the index. Packaging checks every image it consumes.
use super::LIMIT;
use crate::{Result, cache};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

const LEGACY_ENTRY: usize = 8 + 32;
const ENTRY: usize = 8 + 32 + 8 + 2;
const NO_DICT: u8 = 255;

struct Frame<'a> {
    length: usize,
    sha: &'a [u8],
    codec: u8,
    dictionary: Option<usize>,
    skip: u64,
    body: &'a [u8],
}

pub(super) struct Archive<'a> {
    frames: Vec<Frame<'a>>,
    indexed: bool,
}

impl<'a> Archive<'a> {
    pub(super) fn parse(bytes: &'a [u8]) -> Result<Self> {
        let tag = *bytes.get(5).ok_or("missing runtime archive header")?;
        let (count, width) = match bytes.get(..5) {
            Some(b"LVRT1") => (4, LEGACY_ENTRY),
            Some(b"LVRT2") => (5, LEGACY_ENTRY),
            Some(b"LVRT3") if (1..=32).contains(&tag) => (tag as usize, ENTRY),
            _ => return Err("unknown runtime archive version".into()),
        };
        let indexed = width == ENTRY;
        let start = 6 + count * width;
        if start >= bytes.len() {
            return Err("truncated runtime index".into());
        }
        let mut frames = Vec::with_capacity(count);
        let mut remaining = &bytes[start..];
        let mut skip = 0;
        for entry in bytes[6..start].chunks_exact(width) {
            let length = u64::from_le_bytes(entry[..8].try_into()?);
            if !(1..=LIMIT).contains(&length) {
                return Err("invalid runtime image size".into());
            }
            let (codec, dictionary, body) = if indexed {
                let size = usize::try_from(u64::from_le_bytes(entry[40..48].try_into()?))?;
                if size == 0 || size > remaining.len() {
                    return Err("truncated runtime frame".into());
                }
                let (body, tail) = remaining.split_at(size);
                remaining = tail;
                (
                    entry[48],
                    (entry[49] != NO_DICT).then_some(entry[49] as usize),
                    body,
                )
            } else {
                (tag, None, remaining)
            };
            if codec > 1 || (dictionary.is_some() && codec != 1) {
                return Err("unsupported runtime compression".into());
            }
            frames.push(Frame {
                length: length as usize,
                sha: &entry[8..40],
                codec,
                dictionary,
                skip,
                body,
            });
            if !indexed {
                skip += length;
            }
        }
        if indexed && !remaining.is_empty() {
            return Err("trailing runtime archive data".into());
        }
        for frame in &frames {
            let mut parent = frame.dictionary;
            for _ in 0..2 {
                let Some(d) = parent else { break };
                parent = frames
                    .get(d)
                    .ok_or("invalid runtime dictionary")?
                    .dictionary;
            }
            if parent.is_some() {
                return Err("invalid runtime dictionary".into());
            }
        }
        Ok(Self { frames, indexed })
    }

    pub(super) fn count(&self) -> usize {
        self.frames.len()
    }

    fn frame(&self, n: usize) -> Result<&Frame<'a>> {
        self.frames
            .get(n)
            .ok_or_else(|| "invalid runtime image index".into())
    }

    pub(super) fn length(&self, n: usize) -> Result<usize> {
        Ok(self.frame(n)?.length)
    }

    pub(super) fn read(&self, n: usize) -> Result<Vec<u8>> {
        self.decode(n, true)
    }

    fn decode(&self, n: usize, reuse: bool) -> Result<Vec<u8>> {
        let frame = self.frame(n)?;
        if reuse && let Ok(dir) = cache::directory("runners") {
            let name = frame
                .sha
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            let path = dir.join(name);
            if cache::regular(&path, LIMIT).ok() == Some(frame.length as u64)
                && let Ok(data) = std::fs::read(&path)
                && frame.matches(&data)
            {
                return Ok(data);
            }
            let bytes = self.unpack(n, true)?;
            let _ = cache::publish(&path, &bytes, false);
            return Ok(bytes);
        }
        self.unpack(n, false)
    }

    pub(super) fn unpack(&self, n: usize, reuse: bool) -> Result<Vec<u8>> {
        let frame = self.frame(n)?;
        let mut decoder: Box<dyn Read + '_> = if frame.codec == 0 {
            Box::new(flate2::read::ZlibDecoder::new(frame.body))
        } else {
            // Finish the prefix before allocating this level's decoder window.
            let dict = frame
                .dictionary
                .map(|d| self.decode(d, reuse))
                .transpose()?;
            let mut stream = ruzstd::decoding::StreamingDecoder::new(frame.body)?;
            if let Some(dict_content) = dict {
                stream.decoder.add_dict(ruzstd::decoding::Dictionary {
                    id: 1,
                    huf: Default::default(),
                    fse: Default::default(),
                    offset_hist: [1, 4, 8],
                    dict_content,
                })?;
                stream.decoder.force_dict(1)?;
            }
            Box::new(stream)
        };
        if io::copy(&mut decoder.by_ref().take(frame.skip), &mut io::sink())? != frame.skip {
            return Err("truncated runtime archive".into());
        }
        let mut bytes = vec![0; frame.length];
        decoder.read_exact(&mut bytes)?;
        if self.indexed && decoder.read(&mut [0])? != 0 {
            return Err("unexpected runtime frame length".into());
        }
        if !frame.matches(&bytes) {
            return Err("runtime image checksum mismatch".into());
        }
        Ok(bytes)
    }
}

impl Frame<'_> {
    fn matches(&self, data: &[u8]) -> bool {
        data.len() == self.length && &Sha256::digest(data)[..] == self.sha
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }
    #[test]
    fn legacy_headers_and_checksums_remain_supported() -> Result<()> {
        for (magic, count) in [(b"LVRT1", 4u64), (b"LVRT2", 5)] {
            let mut bytes = magic.to_vec();
            bytes.push(0);
            let mut raw = vec![];
            for size in 1..=count {
                let data = vec![size as u8; size as usize];
                bytes.extend(size.to_le_bytes());
                bytes.extend(Sha256::digest(&data));
                raw.extend(data);
            }
            let header = bytes.len();
            bytes.extend(zip(&raw));
            let archive = Archive::parse(&bytes)?;
            for n in 0..count as usize {
                assert_eq!(archive.length(n)?, n + 1);
                assert_eq!(archive.unpack(n, false)?, vec![n as u8 + 1; n + 1]);
            }
            assert!(archive.unpack(count as usize, false).is_err());
            assert!(Archive::parse(&bytes[..header]).is_err());
            bytes[6 + LEGACY_ENTRY + 8] ^= 1;
            assert!(Archive::parse(&bytes)?.unpack(1, false).is_err());
        }
        Ok(())
    }

    #[test]
    fn index_needs_no_decode_and_other_frames_are_not_read() -> Result<()> {
        let mut bytes = b"LVRT3\x02".to_vec();
        let mut bodies = vec![];
        for raw in [b"first" as &[u8], b"second"] {
            let packed = zip(raw);
            bytes.extend((raw.len() as u64).to_le_bytes());
            bytes.extend(Sha256::digest(raw));
            bytes.extend((packed.len() as u64).to_le_bytes());
            bytes.extend([0, NO_DICT]);
            bodies.extend(packed);
        }
        let start = bytes.len();
        bytes.extend(bodies);
        bytes[start] ^= 255;
        let a = Archive::parse(&bytes)?;
        assert_eq!(a.length(0)?, 5);
        assert!(a.unpack(0, false).is_err());
        assert_eq!(a.unpack(1, false)?, b"second");
        for i in 0..bytes.len() {
            assert!(Archive::parse(&bytes[..i]).is_err());
        }
        bytes[6 + 48] = 1;
        bytes[6 + 49] = 0;
        assert!(Archive::parse(&bytes).is_err());
        bytes[6 + 49] = 9;
        assert!(Archive::parse(&bytes).is_err());
        Ok(())
    }
}
