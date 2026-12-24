//! Deterministic CAR v1 block I/O for Stage B shards.
//!
//! A CAR file is a header (DAG-CBOR `{ roots, version }`) followed by blocks:
//! `uvarint(cid_len + data_len) | cid | data`. This module intentionally keeps
//! the block layer independent of the shard/manifest schema: a shard payload
//! is just one or more [`CarBlock`]s rooted at a known CID.
//!
//! Determinism rules:
//! - blocks are written in caller-provided order;
//! - CIDs are CIDv1, raw codec (`0x55`), SHA-256 multihash;
//! - only fixed-width integer encoding is used (no floats, no maps with
//!   nondeterministic iteration).
//!
//! The `uvarint` limits below are deliberately conservative: a header should
//! be tiny, and a single block should never exceed the ~50 MB shard cap.

use std::fmt;
use std::io::{self, Read, Write};

use cid::Cid;
use multihash_codetable::{Code, MultihashDigest};
use serde::{Deserialize, Serialize};

/// CAR format version supported by this module.
pub const CAR_VERSION: u64 = 1;

/// Multicodec for `raw` blocks.
pub const RAW_CODEC: u64 = 0x55;

/// Maximum DAG-CBOR header length accepted from disk.
pub const MAX_HEADER_BYTES: u64 = 1 << 20;

/// Maximum single-block length accepted from disk (CID + data).
pub const MAX_BLOCK_BYTES: u64 = 128 * 1024 * 1024;

/// A single content-addressed CAR block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarBlock {
    pub cid: Cid,
    pub data: Vec<u8>,
}

impl CarBlock {
    /// Wrap `data` as a CIDv1 raw/SHA-256 block.
    pub fn new(data: impl Into<Vec<u8>>) -> Self {
        let data = data.into();
        let cid = block_cid(&data);
        Self { cid, data }
    }

    /// Recompute the CID from the current data (useful after edits).
    pub fn recompute_cid(&mut self) {
        self.cid = block_cid(&self.data);
    }
}

impl From<Vec<u8>> for CarBlock {
    fn from(data: Vec<u8>) -> Self {
        Self::new(data)
    }
}

/// A decoded CAR v1 file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarFile {
    pub roots: Vec<Cid>,
    pub blocks: Vec<CarBlock>,
}

impl CarFile {
    pub fn new(roots: Vec<Cid>, blocks: Vec<CarBlock>) -> Self {
        Self { roots, blocks }
    }

    /// Validate roots and every block's CID.
    pub fn verify(&self) -> Result<(), CarError> {
        if self.roots.is_empty() {
            return Err(CarError::EmptyRoots);
        }
        for root in &self.roots {
            if !self.blocks.iter().any(|block| block.cid == *root) {
                return Err(CarError::MissingRoot(*root));
            }
        }
        for block in &self.blocks {
            let actual = block_cid(&block.data);
            if actual != block.cid {
                return Err(CarError::CidMismatch {
                    expected: block.cid,
                    actual,
                });
            }
        }
        Ok(())
    }
}

/// CAR read/write failure.
#[derive(Debug)]
pub enum CarError {
    Io(io::Error),
    Codec(String),
    EmptyRoots,
    MissingRoot(Cid),
    CidMismatch {
        expected: Cid,
        actual: Cid,
    },
    LimitExceeded {
        what: &'static str,
        len: u64,
        max: u64,
    },
    Truncated(&'static str),
    InvalidHeader(&'static str),
}

impl fmt::Display for CarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "CAR I/O error: {error}"),
            Self::Codec(message) => write!(f, "CAR codec error: {message}"),
            Self::EmptyRoots => write!(f, "CAR header has no roots"),
            Self::MissingRoot(cid) => write!(f, "CAR root block is missing: {cid}"),
            Self::CidMismatch { expected, actual } => {
                write!(
                    f,
                    "CAR block CID mismatch: expected {expected}, got {actual}"
                )
            }
            Self::LimitExceeded { what, len, max } => {
                write!(f, "CAR {what} too large: {len} bytes (max {max})")
            }
            Self::Truncated(what) => write!(f, "truncated CAR {what}"),
            Self::InvalidHeader(message) => write!(f, "invalid CAR header: {message}"),
        }
    }
}

impl std::error::Error for CarError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for CarError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct CarHeader {
    roots: Vec<Cid>,
    version: u64,
}

/// CID for a CIDv1 raw/SHA-256 block.
pub fn block_cid(data: &[u8]) -> Cid {
    Cid::new_v1(RAW_CODEC, Code::Sha2_256.digest(data))
}

/// Encode a CAR v1 file into memory.
pub fn encode(file: &CarFile) -> Result<Vec<u8>, CarError> {
    let mut out = Vec::new();
    write_to(file, &mut out)?;
    Ok(out)
}

/// Decode a CAR v1 file from memory.
pub fn decode(bytes: &[u8]) -> Result<CarFile, CarError> {
    read_from(bytes)
}

/// Stream a CAR v1 file to `writer`, validating roots and block CIDs first.
pub fn write_to<W: Write>(file: &CarFile, mut writer: W) -> Result<(), CarError> {
    file.verify()?;

    let header = CarHeader {
        roots: file.roots.clone(),
        version: CAR_VERSION,
    };
    let header_bytes =
        serde_ipld_dagcbor::to_vec(&header).map_err(|e| CarError::Codec(e.to_string()))?;
    if header_bytes.len() as u64 > MAX_HEADER_BYTES {
        return Err(CarError::LimitExceeded {
            what: "header",
            len: header_bytes.len() as u64,
            max: MAX_HEADER_BYTES,
        });
    }

    write_uvarint(&mut writer, header_bytes.len() as u64)?;
    writer.write_all(&header_bytes)?;

    for block in &file.blocks {
        write_block(&mut writer, block)?;
    }
    Ok(())
}

/// Stream a CAR v1 file from `reader`, verifying roots and block CIDs.
pub fn read_from<R: Read>(mut reader: R) -> Result<CarFile, CarError> {
    let header_len = read_uvarint(&mut reader)?.ok_or(CarError::Truncated("header"))?;
    if header_len == 0 {
        return Err(CarError::InvalidHeader("empty header section"));
    }
    if header_len > MAX_HEADER_BYTES {
        return Err(CarError::LimitExceeded {
            what: "header",
            len: header_len,
            max: MAX_HEADER_BYTES,
        });
    }

    let mut header_bytes = vec![0u8; header_len as usize];
    read_exact(&mut reader, &mut header_bytes, "header")?;
    let header: CarHeader = serde_ipld_dagcbor::from_slice(&header_bytes)
        .map_err(|e| CarError::Codec(e.to_string()))?;

    if header.version != CAR_VERSION {
        return Err(CarError::InvalidHeader("unsupported CAR version"));
    }
    if header.roots.is_empty() {
        return Err(CarError::EmptyRoots);
    }

    let mut blocks = Vec::new();
    while let Some(block_len) = read_uvarint(&mut reader)? {
        if block_len == 0 {
            return Err(CarError::InvalidHeader("empty block section"));
        }
        if block_len > MAX_BLOCK_BYTES {
            return Err(CarError::LimitExceeded {
                what: "block",
                len: block_len,
                max: MAX_BLOCK_BYTES,
            });
        }

        let mut block_bytes = vec![0u8; block_len as usize];
        read_exact(&mut reader, &mut block_bytes, "block")?;

        let mut cursor = &block_bytes[..];
        let cid = Cid::read_bytes(&mut cursor).map_err(|e| CarError::Codec(e.to_string()))?;
        let data = cursor.to_vec();
        blocks.push(CarBlock { cid, data });
    }

    let file = CarFile {
        roots: header.roots,
        blocks,
    };
    file.verify()?;
    Ok(file)
}

fn write_block<W: Write>(writer: &mut W, block: &CarBlock) -> Result<(), CarError> {
    let actual = block_cid(&block.data);
    if actual != block.cid {
        return Err(CarError::CidMismatch {
            expected: block.cid,
            actual,
        });
    }

    let mut cid_bytes = Vec::new();
    block
        .cid
        .write_bytes(&mut cid_bytes)
        .map_err(|e| CarError::Codec(e.to_string()))?;

    let len = cid_bytes
        .len()
        .checked_add(block.data.len())
        .ok_or(CarError::Codec("block length overflow".to_string()))?;
    write_uvarint(writer, len as u64)?;
    writer.write_all(&cid_bytes)?;
    writer.write_all(&block.data)?;
    Ok(())
}

fn write_uvarint<W: Write>(writer: &mut W, mut value: u64) -> Result<(), CarError> {
    let mut buf = [0u8; 10];
    let mut len = 0;
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        buf[len] = byte;
        len += 1;
        if value == 0 {
            break;
        }
    }
    writer.write_all(&buf[..len])?;
    Ok(())
}

fn read_uvarint<R: Read>(reader: &mut R) -> Result<Option<u64>, CarError> {
    let mut value = 0u64;
    let mut shift = 0u32;

    for index in 0..10 {
        let mut buf = [0u8; 1];
        let read = reader.read(&mut buf)?;
        if read == 0 {
            if index == 0 {
                return Ok(None);
            }
            return Err(CarError::Truncated("uvarint"));
        }

        let byte = buf[0];
        if index == 9 && byte > 1 {
            return Err(CarError::Codec("uvarint overflow".to_string()));
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(Some(value));
        }
        shift += 7;
    }

    Err(CarError::Codec("uvarint too long".to_string()))
}

fn read_exact<R: Read>(reader: &mut R, buf: &mut [u8], what: &'static str) -> Result<(), CarError> {
    reader.read_exact(buf).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            CarError::Truncated(what)
        } else {
            CarError::Io(error)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> CarFile {
        let root = CarBlock::new(b"root shard header".to_vec());
        let vectors = CarBlock::new(vec![1u8, 2, 3, 4]);
        let snippets = CarBlock::new(b"snippets".to_vec());
        CarFile::new(vec![root.cid], vec![root, vectors, snippets])
    }

    #[test]
    fn car_roundtrip_is_deterministic() {
        let car = file();
        let first = encode(&car).expect("encode");
        let second = encode(&car).expect("encode again");
        assert_eq!(first, second, "CAR encoding must be deterministic");

        let decoded = decode(&first).expect("decode");
        assert_eq!(decoded, car);
    }

    #[test]
    fn car_streaming_roundtrip() {
        let car = file();
        let mut bytes = Vec::new();
        write_to(&car, &mut bytes).expect("write");
        let decoded = read_from(&bytes[..]).expect("read");
        assert_eq!(decoded, car);
    }

    #[test]
    fn rejects_empty_roots() {
        let block = CarBlock::new(b"orphan".to_vec());
        let car = CarFile::new(Vec::new(), vec![block]);
        assert!(matches!(encode(&car), Err(CarError::EmptyRoots)));
    }

    #[test]
    fn rejects_missing_root() {
        let root = CarBlock::new(b"root".to_vec());
        let other = CarBlock::new(b"other".to_vec());
        let car = CarFile::new(vec![root.cid], vec![other]);
        assert!(matches!(
            encode(&car),
            Err(CarError::MissingRoot(cid)) if cid == root.cid
        ));
    }

    #[test]
    fn rejects_corrupt_block_data() {
        let mut car = file();
        car.blocks[1].data[0] ^= 1;
        assert!(matches!(encode(&car), Err(CarError::CidMismatch { .. })));
    }

    #[test]
    fn rejects_corrupt_car_bytes() {
        let mut bytes = encode(&file()).expect("encode");
        *bytes.last_mut().expect("non-empty") ^= 1;
        assert!(matches!(decode(&bytes), Err(CarError::CidMismatch { .. })));
    }

    #[test]
    fn rejects_truncated_car_bytes() {
        let mut bytes = encode(&file()).expect("encode");
        bytes.pop();
        assert!(matches!(decode(&bytes), Err(CarError::Truncated(_))));
    }
}
