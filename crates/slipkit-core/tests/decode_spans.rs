//! Offsets for the byte runs a decoder does not understand.
#![cfg(feature = "builtin-profiles")]

use slipkit_core::Profile;
use slipkit_core::profile::{Protocol, by_id};
use slipkit_core::protocol::{self, Op, UnknownSpan};

fn text_job(profile: &Profile) -> Vec<u8> {
    let code_page = if profile.protocol == Protocol::StarPrnt {
        1
    } else {
        0
    };
    protocol::encode(
        &[
            Op::Init,
            Op::CodePage(code_page),
            Op::Text(String::from("Hi")),
            Op::LineFeed,
        ],
        profile,
    )
    .unwrap()
}

fn concatenated_unknown(decoded: &protocol::Decoded) -> Vec<u8> {
    decoded
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::Unknown(bytes) => Some(bytes.as_slice()),
            _ => None,
        })
        .flat_map(|bytes| bytes.iter().copied())
        .collect()
}

fn concatenated_spans(decoded: &protocol::Decoded) -> Vec<u8> {
    decoded
        .unknown
        .iter()
        .flat_map(|span| span.bytes.iter().copied())
        .collect()
}

#[test]
fn decode_matches_decode_with_unknown() {
    for (profile, tail) in [
        (by_id("TM-T88V").unwrap(), &[0x10u8, 0x04, 0x01][..]),
        (by_id("TSP100IV").unwrap(), &[0x1B, 0x06, 0x01][..]),
    ] {
        let mut bytes = text_job(&profile);
        bytes.extend_from_slice(tail);
        let decoded = protocol::decode_with_unknown(&bytes, &profile);
        assert_eq!(decoded.ops, protocol::decode(&bytes, &profile));
        assert_eq!(concatenated_spans(&decoded), concatenated_unknown(&decoded));
        assert!(!decoded.unknown.is_empty());
        for pair in decoded.unknown.windows(2) {
            assert!(pair[0].at + pair[0].bytes.len() < pair[1].at);
        }
    }
}

#[test]
fn unknown_spans_start_where_each_run_starts() {
    let profile = by_id("TM-T88V").unwrap();
    let mut bytes = text_job(&profile);
    let first = bytes.len();
    bytes.extend_from_slice(&[0x1B, 0x69, 0x0E]);
    bytes.extend_from_slice(b"AB");
    let second = bytes.len();
    bytes.extend_from_slice(&[0x1B, 0x69]);
    let decoded = protocol::decode_with_unknown(&bytes, &profile);
    assert_eq!(
        decoded.unknown,
        [
            UnknownSpan {
                at: first,
                bytes: vec![0x1B, 0x69, 0x0E],
            },
            UnknownSpan {
                at: second,
                bytes: vec![0x1B, 0x69],
            },
        ]
    );
}

#[test]
fn spans_split_at_silent_commands() {
    let profile = by_id("TM-T88V").unwrap();
    let decoded =
        protocol::decode_with_unknown(&[0x1B, 0x69, 0x1D, 0x68, 0x32, 0x1B, 0x69], &profile);
    assert_eq!(decoded.ops, [Op::Unknown(vec![0x1B, 0x69, 0x1B, 0x69])]);
    assert_eq!(
        decoded.unknown,
        [
            UnknownSpan {
                at: 0,
                bytes: vec![0x1B, 0x69],
            },
            UnknownSpan {
                at: 5,
                bytes: vec![0x1B, 0x69],
            },
        ]
    );
}

#[test]
fn starprnt_spans_split_at_silent_commands() {
    let profile = by_id("TSP100IV").unwrap();
    let decoded =
        protocol::decode_with_unknown(&[0x1B, 0x00, 0x1B, 0x07, 0x01, 0x01, 0x1B, 0x00], &profile);
    assert_eq!(decoded.ops, [Op::Unknown(vec![0x1B, 0x00, 0x1B, 0x00])]);
    assert_eq!(
        decoded.unknown,
        [
            UnknownSpan {
                at: 0,
                bytes: vec![0x1B, 0x00],
            },
            UnknownSpan {
                at: 6,
                bytes: vec![0x1B, 0x00],
            },
        ]
    );
}

#[test]
fn starprnt_spans_carry_their_offsets() {
    let profile = by_id("TSP100IV").unwrap();
    let decoded = protocol::decode_with_unknown(&[0x1B, 0x00, b'A', b'B', 0x1B, 0x00], &profile);
    assert_eq!(
        decoded.unknown,
        [
            UnknownSpan {
                at: 0,
                bytes: vec![0x1B, 0x00],
            },
            UnknownSpan {
                at: 4,
                bytes: vec![0x1B, 0x00],
            },
        ]
    );
}

#[test]
fn status_bytes_are_one_run() {
    let profile = by_id("TM-T88V").unwrap();
    let decoded = protocol::decode_with_unknown(&[0x10, 0x04, 0x01], &profile);
    assert_eq!(decoded.ops, [Op::Unknown(vec![0x10, 0x04, 0x01])]);
    assert_eq!(
        decoded.unknown,
        [UnknownSpan {
            at: 0,
            bytes: vec![0x10, 0x04, 0x01],
        }]
    );
}
