//! IPC stream transport tests and deterministic hostile-bytes fuzz harness.

use std::io::Cursor;

use sextant_ipc::transport::{TransportError, recv_frame, send_frame};
use sextant_ipc::{
    FRAME_MAGIC, FrameError, HEADER_LEN, MAX_FRAME_SIZE, PROTOCOL_VERSION, decode_frame,
    encode_frame,
};

#[cfg(unix)]
#[test]
fn unix_stream_pair_round_trips_multiple_frames() {
    use std::thread;

    let (mut client, mut server) = sextant_ipc::transport::unix_pair().expect("unix socket pair");
    let big_payload = vec![0x5Au8; 256 * 1024];
    let expected_big = big_payload.clone();

    let server_handle = thread::spawn(move || {
        let m1 = recv_frame(&mut server).expect("recv empty");
        let m2 = recv_frame(&mut server).expect("recv hello");
        let m3 = recv_frame(&mut server).expect("recv big");
        assert!(m1.is_empty());
        assert_eq!(m2, b"hello-content-process");
        assert_eq!(m3, expected_big);
        send_frame(&mut server, b"ack").expect("send ack");
    });

    send_frame(&mut client, b"").expect("send empty");
    send_frame(&mut client, b"hello-content-process").expect("send hello");
    send_frame(&mut client, &big_payload).expect("send big");
    let ack = recv_frame(&mut client).expect("recv ack");
    assert_eq!(ack, b"ack");
    server_handle.join().expect("server thread finished");
}

#[test]
fn recv_frame_rejects_oversized_header_without_allocating_payload() {
    let mut bad = [0u8; HEADER_LEN];
    bad[0..4].copy_from_slice(&FRAME_MAGIC);
    bad[4..6].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    bad[8..12].copy_from_slice(&((MAX_FRAME_SIZE + 1) as u32).to_le_bytes());

    let mut reader = Cursor::new(bad);
    let err = recv_frame(&mut reader).expect_err("must reject oversized frame");
    assert!(matches!(
        err,
        TransportError::Frame(FrameError::PayloadTooLarge(n)) if n == MAX_FRAME_SIZE + 1
    ));
}

#[test]
fn recv_frame_rejects_truncated_payload_and_bad_headers() {
    let mut truncated = encode_frame(b"abcdef").expect("encode");
    truncated.pop();
    let err = recv_frame(&mut Cursor::new(truncated)).expect_err("truncated must fail");
    assert!(matches!(err, TransportError::Io(_)));

    let mut bad_magic = encode_frame(b"ok").expect("encode");
    bad_magic[1] = b'!';
    let err = recv_frame(&mut Cursor::new(bad_magic)).expect_err("bad magic must fail");
    assert!(matches!(err, TransportError::Frame(FrameError::BadMagic)));

    let mut bad_ver = encode_frame(b"ok").expect("encode");
    bad_ver[4..6].copy_from_slice(&42u16.to_le_bytes());
    let err = recv_frame(&mut Cursor::new(bad_ver)).expect_err("bad version must fail");
    assert!(matches!(
        err,
        TransportError::Frame(FrameError::UnsupportedVersion(42))
    ));
}

#[test]
fn deterministic_fuzz_decode_frame_never_panics() {
    // Simple deterministic xorshift64* PRNG so the test is reproducible with zero extra deps.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };

    let mut buf = [0u8; 64];
    for iter in 0..100_000usize {
        let len = (next_u64() as usize) % (buf.len() + 1);
        for byte in &mut buf[..len] {
            *byte = (next_u64() & 0xFF) as u8;
        }
        // Half the time, seed a valid magic prefix to reach deeper parser branches.
        if iter % 2 == 0 && len >= 4 {
            buf[0..4].copy_from_slice(&FRAME_MAGIC);
        }
        if iter % 4 == 0 && len >= 6 {
            buf[4..6].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        }
        if iter % 8 == 0 && len >= 8 {
            buf[6..8].copy_from_slice(&0u16.to_le_bytes());
        }
        let _ = decode_frame(&buf[..len]);
    }
}

#[test]
fn deterministic_fuzz_recv_frame_never_panics_or_ooms() {
    let mut state: u64 = 0xD1B5_4A32_D192_ED03;
    let mut next_u64 = || {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };

    let mut buf = [0u8; 96];
    for iter in 0..50_000usize {
        let len = (next_u64() as usize) % (buf.len() + 1);
        for byte in &mut buf[..len] {
            *byte = (next_u64() & 0xFF) as u8;
        }
        if iter % 2 == 0 && len >= 4 {
            buf[0..4].copy_from_slice(&FRAME_MAGIC);
        }
        if iter % 4 == 0 && len >= 6 {
            buf[4..6].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        }
        if iter % 8 == 0 && len >= 8 {
            buf[6..8].copy_from_slice(&0u16.to_le_bytes());
        }
        // Even if payload_len claims 16 MiB, chunked recv_frame hits UnexpectedEof cleanly
        // without allocating 16 MiB.
        let _ = recv_frame(&mut Cursor::new(&buf[..len]));
    }
}
