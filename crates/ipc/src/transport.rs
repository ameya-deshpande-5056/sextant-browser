//! Stream-based bounded IPC transport layered on top of [`crate::decode_header`].
//!
//! Validates magic, protocol version, reserved bytes, and [`MAX_FRAME_SIZE`] from the fixed
//! 12-byte header **before** allocating payload memory, and reads in bounded chunks so a hostile
//! peer claiming a 16 MiB frame and immediately disconnecting cannot trigger a 16 MiB allocation.

use std::fmt;
use std::io::{self, Read, Write};

use crate::{FRAME_MAGIC, FrameError, HEADER_LEN, MAX_FRAME_SIZE, PROTOCOL_VERSION, decode_header};

/// Bounded per-read chunk size (64 KiB) to prevent truncated-frame memory amplification.
const READ_CHUNK_SIZE: usize = 64 * 1024;

/// Errors produced by [`send_frame`] and [`recv_frame`].
#[derive(Debug)]
pub enum TransportError {
    /// Framing or header validation failed.
    Frame(FrameError),
    /// Underlying OS read/write failure (including unexpected EOF).
    Io(io::Error),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(err) => write!(f, "IPC frame error: {err:?}"),
            Self::Io(err) => write!(f, "IPC I/O error: {err}"),
        }
    }
}

impl std::error::Error for TransportError {}

impl From<FrameError> for TransportError {
    fn from(value: FrameError) -> Self {
        Self::Frame(value)
    }
}

impl From<io::Error> for TransportError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Encodes and writes a single bounded IPC frame to `writer` without copying the payload.
pub fn send_frame<W: Write>(writer: &mut W, payload: &[u8]) -> Result<(), TransportError> {
    if payload.len() > MAX_FRAME_SIZE {
        return Err(TransportError::Frame(FrameError::PayloadTooLarge(
            payload.len(),
        )));
    }
    let payload_len =
        u32::try_from(payload.len()).map_err(|_| FrameError::PayloadTooLarge(payload.len()))?;
    let mut header = [0u8; HEADER_LEN];
    header[0..4].copy_from_slice(&FRAME_MAGIC);
    header[4..6].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    header[6..8].copy_from_slice(&0u16.to_le_bytes());
    header[8..12].copy_from_slice(&payload_len.to_le_bytes());

    writer.write_all(&header)?;
    writer.write_all(payload)?;
    writer.flush()?;
    Ok(())
}

/// Reads and validates a single bounded IPC frame from `reader` in bounded chunks.
pub fn recv_frame<R: Read>(reader: &mut R) -> Result<Vec<u8>, TransportError> {
    let mut header_bytes = [0u8; HEADER_LEN];
    reader.read_exact(&mut header_bytes)?;
    let header = decode_header(&header_bytes)?;
    let expected_len = header.payload_len as usize;

    let mut payload = Vec::with_capacity(expected_len.min(READ_CHUNK_SIZE));
    let mut remaining = expected_len;
    let mut chunk = [0u8; READ_CHUNK_SIZE];
    while remaining > 0 {
        let to_read = remaining.min(READ_CHUNK_SIZE);
        let n = reader.read(&mut chunk[..to_read])?;
        if n == 0 {
            return Err(TransportError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated IPC payload",
            )));
        }
        payload.extend_from_slice(&chunk[..n]);
        remaining -= n;
    }
    Ok(payload)
}

/// Creates a connected pair of local Unix domain sockets for in-sandbox IPC on Unix platforms.
#[cfg(unix)]
pub fn unix_pair() -> io::Result<(
    std::os::unix::net::UnixStream,
    std::os::unix::net::UnixStream,
)> {
    std::os::unix::net::UnixStream::pair()
}
