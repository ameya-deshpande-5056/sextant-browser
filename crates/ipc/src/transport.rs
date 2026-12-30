//! Stream-based bounded IPC transport layered on top of [`crate::decode_frame`].
//!
//! Validates magic, protocol version, reserved bytes, and [`MAX_FRAME_SIZE`] from the fixed
//! 12-byte header **before** allocating the payload buffer so hostile peers cannot trigger OOM.

use std::io::{self, Read, Write};

use crate::{FRAME_MAGIC, FrameError, HEADER_LEN, MAX_FRAME_SIZE, PROTOCOL_VERSION, encode_frame};

/// Errors produced by [`send_frame`] and [`recv_frame`].
#[derive(Debug)]
pub enum TransportError {
    /// Framing or header validation failed.
    Frame(FrameError),
    /// Underlying OS read/write failure (including unexpected EOF).
    Io(io::Error),
}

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

/// Encodes and writes a single bounded IPC frame to `writer`.
pub fn send_frame<W: Write>(writer: &mut W, payload: &[u8]) -> Result<(), TransportError> {
    let frame = encode_frame(payload)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

/// Reads and validates a single bounded IPC frame from `reader`.
///
/// Header fields are validated strictly before allocating the payload `Vec<u8>`.
pub fn recv_frame<R: Read>(reader: &mut R) -> Result<Vec<u8>, TransportError> {
    let mut header = [0u8; HEADER_LEN];
    reader.read_exact(&mut header)?;

    if header[0..4] != FRAME_MAGIC {
        return Err(TransportError::Frame(FrameError::BadMagic));
    }
    let version = u16::from_le_bytes([header[4], header[5]]);
    if version != PROTOCOL_VERSION {
        return Err(TransportError::Frame(FrameError::UnsupportedVersion(
            version,
        )));
    }
    let reserved = u16::from_le_bytes([header[6], header[7]]);
    if reserved != 0 {
        return Err(TransportError::Frame(FrameError::NonZeroReserved));
    }
    let payload_len = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
    if payload_len > MAX_FRAME_SIZE {
        return Err(TransportError::Frame(FrameError::PayloadTooLarge(
            payload_len,
        )));
    }

    let mut payload = vec![0u8; payload_len];
    reader.read_exact(&mut payload)?;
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
