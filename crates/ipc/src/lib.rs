//! Bounded, versioned binary framing for IPC messages between browser processes.
//!
//! All input bytes are treated as hostile and strictly validated before allocating payloads.

pub mod transport;

/// Magic prefix identifying a `sextant-browser` IPC frame (`SXPC`).
pub const FRAME_MAGIC: [u8; 4] = *b"SXPC";

/// Current IPC wire protocol version.
pub const PROTOCOL_VERSION: u16 = 1;

/// Fixed byte length of a frame header: magic (4) + version (2) + reserved (2) + length (4).
pub const HEADER_LEN: usize = 12;

/// Hard upper bound on a single IPC payload (16 MiB) to prevent memory exhaustion.
pub const MAX_FRAME_SIZE: usize = 16 * 1024 * 1024;

/// Errors returned when validating or decoding an IPC frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Fewer bytes than required for header or declared payload.
    Truncated,
    /// Magic prefix does not match [`FRAME_MAGIC`].
    BadMagic,
    /// Protocol version is not supported by this build.
    UnsupportedVersion(u16),
    /// Reserved header bytes are non-zero.
    NonZeroReserved,
    /// Declared payload length exceeds [`MAX_FRAME_SIZE`].
    PayloadTooLarge(usize),
}

/// Decoded header of a single IPC frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    /// Wire protocol version.
    pub version: u16,
    /// Payload byte length.
    pub payload_len: u32,
}

/// Encodes `payload` into a newly allocated, length-prefixed IPC frame.
pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    if payload.len() > MAX_FRAME_SIZE {
        return Err(FrameError::PayloadTooLarge(payload.len()));
    }
    let payload_len =
        u32::try_from(payload.len()).map_err(|_| FrameError::PayloadTooLarge(payload.len()))?;

    let mut buf = Vec::with_capacity(HEADER_LEN + payload.len());
    buf.extend_from_slice(&FRAME_MAGIC);
    buf.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&payload_len.to_le_bytes());
    buf.extend_from_slice(payload);
    Ok(buf)
}

/// Validates and decodes a fixed-size [`HEADER_LEN`]-byte IPC frame header.
pub fn decode_header(header: &[u8; HEADER_LEN]) -> Result<FrameHeader, FrameError> {
    if header[0..4] != FRAME_MAGIC {
        return Err(FrameError::BadMagic);
    }
    let version = u16::from_le_bytes([header[4], header[5]]);
    if version != PROTOCOL_VERSION {
        return Err(FrameError::UnsupportedVersion(version));
    }
    let reserved = u16::from_le_bytes([header[6], header[7]]);
    if reserved != 0 {
        return Err(FrameError::NonZeroReserved);
    }
    let payload_len = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
    let payload_len_usize = payload_len as usize;
    if payload_len_usize > MAX_FRAME_SIZE {
        return Err(FrameError::PayloadTooLarge(payload_len_usize));
    }
    Ok(FrameHeader {
        version,
        payload_len,
    })
}

/// Validates and decodes the first complete frame from `input`.
///
/// Returns the decoded header, a borrowed slice of the payload, and the remaining trailing bytes.
pub fn decode_frame(input: &[u8]) -> Result<(FrameHeader, &[u8], &[u8]), FrameError> {
    if input.len() < HEADER_LEN {
        return Err(FrameError::Truncated);
    }
    let header_bytes: &[u8; HEADER_LEN] = input[0..HEADER_LEN]
        .try_into()
        .map_err(|_| FrameError::Truncated)?;
    let header = decode_header(header_bytes)?;
    let payload_len_usize = header.payload_len as usize;
    let total_len = HEADER_LEN
        .checked_add(payload_len_usize)
        .ok_or(FrameError::PayloadTooLarge(payload_len_usize))?;
    if input.len() < total_len {
        return Err(FrameError::Truncated);
    }

    let payload = &input[HEADER_LEN..total_len];
    let rest = &input[total_len..];
    Ok((header, payload, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_trailing_bytes() {
        let mut stream = encode_frame(b"hello").expect("encode hello");
        let second = encode_frame(b"world!").expect("encode world");
        stream.extend_from_slice(&second);

        let (h1, p1, rest) = decode_frame(&stream).expect("decode first");
        assert_eq!(h1.version, PROTOCOL_VERSION);
        assert_eq!(h1.payload_len, 5);
        assert_eq!(p1, b"hello");

        let (h2, p2, rest2) = decode_frame(rest).expect("decode second");
        assert_eq!(h2.payload_len, 6);
        assert_eq!(p2, b"world!");
        assert!(rest2.is_empty());
    }

    #[test]
    fn rejects_invalid_frames() {
        assert_eq!(decode_frame(b"short"), Err(FrameError::Truncated));

        let mut bad_magic = encode_frame(b"ok").expect("encode");
        bad_magic[0] = b'X';
        assert_eq!(decode_frame(&bad_magic), Err(FrameError::BadMagic));

        let mut bad_ver = encode_frame(b"ok").expect("encode");
        bad_ver[4..6].copy_from_slice(&99u16.to_le_bytes());
        assert_eq!(
            decode_frame(&bad_ver),
            Err(FrameError::UnsupportedVersion(99))
        );

        let mut bad_reserved = encode_frame(b"ok").expect("encode");
        bad_reserved[6..8].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(
            decode_frame(&bad_reserved),
            Err(FrameError::NonZeroReserved)
        );

        let mut too_large = [0u8; HEADER_LEN];
        too_large[0..4].copy_from_slice(&FRAME_MAGIC);
        too_large[4..6].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        too_large[8..12].copy_from_slice(&((MAX_FRAME_SIZE + 1) as u32).to_le_bytes());
        assert_eq!(
            decode_frame(&too_large),
            Err(FrameError::PayloadTooLarge(MAX_FRAME_SIZE + 1))
        );
    }

    #[test]
    fn rejects_truncated_payload() {
        let mut frame = encode_frame(b"abcdef").expect("encode");
        frame.pop();
        assert_eq!(decode_frame(&frame), Err(FrameError::Truncated));
    }
}
