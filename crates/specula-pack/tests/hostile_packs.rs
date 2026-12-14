//! Adversarial tests verifying hostile and tampered `.spak` packs fail with exact error codes.

use specula_core::bytes::ByteWriter;
use specula_core::checksum::crc32;
use specula_core::deflate::{compress, Level};
use specula_pack::{
    Compression, EntryOp, PackBuilder, PackError, PackReader, FLAG_DELTA, HEADER_LEN, MAGIC,
    MAX_ENTRIES, MAX_ENTRY_RAW_LEN,
};

struct RawEntry<'a> {
    path: &'a [u8],
    op: u8,
    compression: u8,
    reserved_entry: u16,
    offset: u64,
    packed_len: u64,
    raw_len: u64,
    raw_crc32: u32,
}

fn encode_raw_toc(entries: &[RawEntry<'_>]) -> Vec<u8> {
    let mut w = ByteWriter::new();
    for e in entries {
        w.u16(e.path.len() as u16);
        w.raw(e.path);
        w.u8(e.op);
        w.u8(e.compression);
        w.u16(e.reserved_entry);
        w.u64(e.offset);
        w.u64(e.packed_len);
        w.u64(e.raw_len);
        w.u32(e.raw_crc32);
    }
    w.into_bytes()
}

fn craft_pack(flags: u32, payload: &[u8], toc: &[u8], entry_count: u32, reserved: u32) -> Vec<u8> {
    let toc_offset = HEADER_LEN as u64 + payload.len() as u64;
    let toc_len = toc.len() as u64;
    let toc_crc = crc32(toc);
    let mut w = ByteWriter::with_capacity(HEADER_LEN + payload.len() + toc.len());
    w.raw(&MAGIC);
    w.u32(flags);
    w.u32(entry_count);
    w.u64(toc_offset);
    w.u64(toc_len);
    w.u32(toc_crc);
    w.u32(reserved);
    w.raw(payload);
    w.raw(toc);
    w.into_bytes()
}

#[test]
fn rejects_truncated_header_and_bad_magic_and_flags() {
    for len in [0usize, 1, 8, 39] {
        let err = PackReader::from_bytes(vec![0u8; len]).err().expect("must fail");
        assert_eq!(err.code(), "truncated_header");
        assert!(matches!(err, PackError::TruncatedHeader { .. }));
    }

    let mut bad_magic = craft_pack(0, &[], &[], 0, 0);
    bad_magic[0..4].copy_from_slice(b"NOPE");
    let err = PackReader::from_bytes(bad_magic).err().expect("bad magic");
    assert_eq!(err.code(), "bad_magic");

    let bad_flags = craft_pack(0x0000_0002, &[], &[], 0, 0);
    let err = PackReader::from_bytes(bad_flags).err().expect("bad flags");
    assert_eq!(err.code(), "unsupported_flags");

    let bad_reserved = craft_pack(0, &[], &[], 0, 1);
    let err = PackReader::from_bytes(bad_reserved).err().expect("non-zero reserved");
    assert_eq!(err.code(), "invalid_header");
}

#[test]
fn rejects_too_many_entries_and_truncated_or_corrupt_toc() {
    let too_many = craft_pack(0, &[], &[], MAX_ENTRIES + 1, 0);
    let err = PackReader::from_bytes(too_many).err().expect("too many entries");
    assert_eq!(err.code(), "too_many_entries");

    let mut builder = PackBuilder::new();
    builder.add_bytes("a.json", b"{\"ok\":true}".to_vec()).unwrap();
    let (valid, _) = builder.build_bytes().unwrap();

    // Truncated TOC (missing last byte).
    let truncated = valid[..valid.len() - 1].to_vec();
    let err = PackReader::from_bytes(truncated).err().expect("truncated TOC");
    assert_eq!(err.code(), "truncated_toc");
    assert!(matches!(err, PackError::TruncatedToc { .. }));

    // Trailing garbage appended past TOC.
    let mut trailing = valid.clone();
    trailing.push(0xAA);
    let err = PackReader::from_bytes(trailing).err().expect("trailing bytes");
    assert_eq!(err.code(), "invalid_toc_bounds");

    // Flipped byte inside TOC triggers TOC CRC mismatch.
    let mut bad_toc_crc = valid.clone();
    let last = bad_toc_crc.len() - 1;
    bad_toc_crc[last] ^= 0xFF;
    let err = PackReader::from_bytes(bad_toc_crc).err().expect("bad TOC CRC");
    assert_eq!(err.code(), "corrupt_toc");

    // Valid TOC CRC, but extra unparsed bytes left inside TOC slice.
    let mut toc = encode_raw_toc(&[RawEntry {
        path: b"a.json",
        op: EntryOp::Put as u8,
        compression: Compression::Stored as u8,
        reserved_entry: 0,
        offset: HEADER_LEN as u64,
        packed_len: 2,
        raw_len: 2,
        raw_crc32: crc32(b"hi"),
    }]);
    toc.extend_from_slice(&[0x99, 0x88]);
    let extra_inside_toc = craft_pack(0, b"hi", &toc, 1, 0);
    let err = PackReader::from_bytes(extra_inside_toc).err().expect("trailing bytes inside TOC");
    assert_eq!(err.code(), "corrupt_toc");
}

#[test]
fn rejects_hostile_paths_inside_crafted_toc() {
    let payload = b"ok";
    let crc = crc32(payload);
    let hostile_paths: &[&[u8]] = &[
        b"../escape.json",
        b"a/../b.json",
        b"./local.json",
        b"/leading.json",
        b"trailing/",
        b"dir\\file.json",
        b"C:/Windows/win.ini",
        b"D:relative.json",
        b"double//slash.json",
        b"nul\0byte.json",
        b"ctrl\nchar.json",
        &[0xFF, 0xFE],
    ];
    for raw_path in hostile_paths {
        let toc = encode_raw_toc(&[RawEntry {
            path: raw_path,
            op: EntryOp::Put as u8,
            compression: Compression::Stored as u8,
            reserved_entry: 0,
            offset: HEADER_LEN as u64,
            packed_len: payload.len() as u64,
            raw_len: payload.len() as u64,
            raw_crc32: crc,
        }]);
        let bytes = craft_pack(0, payload, &toc, 1, 0);
        let err = PackReader::from_bytes(bytes).err().expect("hostile path must fail");
        assert_eq!(err.code(), "invalid_path", "raw_path={raw_path:?}, err={err}");
        assert!(matches!(err, PackError::InvalidPath { .. }));
    }
}

#[test]
fn rejects_duplicate_and_unsorted_paths() {
    let payload = b"abcd";
    let dup_toc = encode_raw_toc(&[
        RawEntry {
            path: b"a.txt",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64,
            packed_len: 2,
            raw_len: 2,
            raw_crc32: crc32(b"ab"),
        },
        RawEntry {
            path: b"a.txt",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64 + 2,
            packed_len: 2,
            raw_len: 2,
            raw_crc32: crc32(b"cd"),
        },
    ]);
    let err = PackReader::from_bytes(craft_pack(0, payload, &dup_toc, 2, 0))
        .err()
        .expect("duplicate path");
    assert_eq!(err.code(), "duplicate_path");

    let unsorted_toc = encode_raw_toc(&[
        RawEntry {
            path: b"z.txt",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64,
            packed_len: 2,
            raw_len: 2,
            raw_crc32: crc32(b"ab"),
        },
        RawEntry {
            path: b"a.txt",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64 + 2,
            packed_len: 2,
            raw_len: 2,
            raw_crc32: crc32(b"cd"),
        },
    ]);
    let err = PackReader::from_bytes(craft_pack(0, payload, &unsorted_toc, 2, 0))
        .err()
        .expect("unsorted TOC");
    assert_eq!(err.code(), "unsorted_toc");
}

#[test]
fn rejects_oob_overlapping_oversized_and_invalid_tombstone_entries() {
    // Entry offset pointing into header (< HEADER_LEN).
    let oob_header = encode_raw_toc(&[RawEntry {
        path: b"a.txt",
        op: 0,
        compression: 0,
        reserved_entry: 0,
        offset: 12,
        packed_len: 4,
        raw_len: 4,
        raw_crc32: crc32(b"abcd"),
    }]);
    let err = PackReader::from_bytes(craft_pack(0, b"abcd", &oob_header, 1, 0))
        .err()
        .expect("offset into header");
    assert_eq!(err.code(), "out_of_bounds_offset");

    // Entry range extending past toc_offset.
    let oob_past = encode_raw_toc(&[RawEntry {
        path: b"a.txt",
        op: 0,
        compression: 0,
        reserved_entry: 0,
        offset: HEADER_LEN as u64 + 2,
        packed_len: 4,
        raw_len: 4,
        raw_crc32: crc32(b"abcd"),
    }]);
    let err = PackReader::from_bytes(craft_pack(0, b"abcd", &oob_past, 1, 0))
        .err()
        .expect("offset past toc_offset");
    assert_eq!(err.code(), "out_of_bounds_offset");

    // Entry offset + packed_len overflowing u64.
    let oob_overflow = encode_raw_toc(&[RawEntry {
        path: b"a.txt",
        op: 0,
        compression: 1,
        reserved_entry: 0,
        offset: u64::MAX - 2,
        packed_len: 10,
        raw_len: 4,
        raw_crc32: crc32(b"abcd"),
    }]);
    let err = PackReader::from_bytes(craft_pack(0, b"abcd", &oob_overflow, 1, 0))
        .err()
        .expect("u64 overflow offset");
    assert_eq!(err.code(), "out_of_bounds_offset");

    // Header claiming 1000 entries inside a tiny TOC (rejected before allocating).
    let tiny_toc_claim = craft_pack(0, &[], &[0u8; 40], 1000, 0);
    let err = PackReader::from_bytes(tiny_toc_claim)
        .err()
        .expect("claimed count exceeds TOC bytes");
    assert_eq!(err.code(), "truncated_toc");

    // Unknown op / compression / non-zero reserved_entry / stored packed_len != raw_len.
    for bad_entry in [
        RawEntry { path: b"a.txt", op: 2, compression: 0, reserved_entry: 0, offset: HEADER_LEN as u64, packed_len: 4, raw_len: 4, raw_crc32: crc32(b"abcd") },
        RawEntry { path: b"a.txt", op: 0, compression: 2, reserved_entry: 0, offset: HEADER_LEN as u64, packed_len: 4, raw_len: 4, raw_crc32: crc32(b"abcd") },
        RawEntry { path: b"a.txt", op: 0, compression: 0, reserved_entry: 1, offset: HEADER_LEN as u64, packed_len: 4, raw_len: 4, raw_crc32: crc32(b"abcd") },
        RawEntry { path: b"a.txt", op: 0, compression: 0, reserved_entry: 0, offset: HEADER_LEN as u64, packed_len: 3, raw_len: 4, raw_crc32: crc32(b"abcd") },
        RawEntry { path: b"a.txt", op: 0, compression: 1, reserved_entry: 0, offset: HEADER_LEN as u64, packed_len: 0, raw_len: 4, raw_crc32: crc32(b"abcd") },
    ] {
        let toc = encode_raw_toc(&[bad_entry]);
        let err = PackReader::from_bytes(craft_pack(0, b"abcd", &toc, 1, 0))
            .err()
            .expect("invalid entry metadata");
        assert_eq!(err.code(), "invalid_entry");
    }

    // Overlapping payload ranges.
    let overlap = encode_raw_toc(&[
        RawEntry {
            path: b"a.txt",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64,
            packed_len: 3,
            raw_len: 3,
            raw_crc32: crc32(b"abc"),
        },
        RawEntry {
            path: b"b.txt",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64 + 2,
            packed_len: 2,
            raw_len: 2,
            raw_crc32: crc32(b"cd"),
        },
    ]);
    let err = PackReader::from_bytes(craft_pack(0, b"abcd", &overlap, 2, 0))
        .err()
        .expect("overlapping ranges");
    assert_eq!(err.code(), "overlapping_entries");

    // Entry declaring raw_len > 256 MiB.
    let huge = encode_raw_toc(&[RawEntry {
        path: b"bomb.bin",
        op: 0,
        compression: Compression::Deflate as u8,
        reserved_entry: 0,
        offset: HEADER_LEN as u64,
        packed_len: 4,
        raw_len: MAX_ENTRY_RAW_LEN + 1,
        raw_crc32: 0,
    }]);
    let err = PackReader::from_bytes(craft_pack(0, b"abcd", &huge, 1, 0))
        .err()
        .expect("oversized entry");
    assert_eq!(err.code(), "entry_too_large");

    // Tombstone inside a non-delta pack.
    let bad_tomb = encode_raw_toc(&[RawEntry {
        path: b"gone.txt",
        op: EntryOp::Tombstone as u8,
        compression: Compression::Stored as u8,
        reserved_entry: 0,
        offset: 0,
        packed_len: 0,
        raw_len: 0,
        raw_crc32: 0,
    }]);
    let err = PackReader::from_bytes(craft_pack(0, &[], &bad_tomb, 1, 0))
        .err()
        .expect("tombstone in non-delta");
    assert_eq!(err.code(), "invalid_entry");

    // Tombstone in delta pack with non-zero offset.
    let bad_tomb_fields = encode_raw_toc(&[RawEntry {
        path: b"gone.txt",
        op: EntryOp::Tombstone as u8,
        compression: Compression::Stored as u8,
        reserved_entry: 0,
        offset: 40,
        packed_len: 0,
        raw_len: 0,
        raw_crc32: 0,
    }]);
    let err = PackReader::from_bytes(craft_pack(FLAG_DELTA, &[], &bad_tomb_fields, 1, 0))
        .err()
        .expect("tombstone non-zero offset");
    assert_eq!(err.code(), "invalid_entry");
}

#[test]
fn detects_tampered_stored_and_deflated_payloads_as_corrupt_entry() {
    // 1. Tampered stored payload (.png is auto-stored).
    let mut b1 = PackBuilder::new();
    b1.add_bytes("img/icon.png", b"PNG-RAW-PAYLOAD-123456".to_vec()).unwrap();
    let (mut raw_stored, _) = b1.build_bytes().unwrap();
    raw_stored[HEADER_LEN + 3] ^= 0x55;
    let reader = PackReader::from_bytes(raw_stored).expect("TOC still valid");
    let err = reader.read_bytes("img/icon.png").expect_err("bad CRC must fail");
    assert_eq!(err.code(), "corrupt_entry");
    assert!(matches!(
        err,
        PackError::CorruptEntry {
            expected_crc: Some(_),
            actual_crc: Some(_),
            ..
        }
    ));

    // 2. Tampered deflated payload.
    let mut b2 = PackBuilder::new();
    let repeated = "specula-pack-payload-".repeat(64).into_bytes();
    b2.add_bytes("data/doc.json", repeated.clone()).unwrap();
    let (mut raw_deflated, _) = b2.build_bytes().unwrap();
    raw_deflated[HEADER_LEN + 4] ^= 0xFF;
    let reader = PackReader::from_bytes(raw_deflated).expect("TOC still valid");
    let err = reader.read_bytes("data/doc.json").expect_err("corrupt deflate must fail");
    assert_eq!(err.code(), "corrupt_entry");
    assert!(matches!(err, PackError::CorruptEntry { .. }));

    // 3. Deflate stream that expands beyond declared raw_len (inflate bomb defense).
    let big = vec![b'A'; 4096];
    let packed = compress(&big, Level::Default);
    let bomb_toc = encode_raw_toc(&[RawEntry {
        path: b"lie.txt",
        op: EntryOp::Put as u8,
        compression: Compression::Deflate as u8,
        reserved_entry: 0,
        offset: HEADER_LEN as u64,
        packed_len: packed.len() as u64,
        raw_len: 128, // lies about true expanded size 4096
        raw_crc32: crc32(&big),
    }]);
    let reader = PackReader::from_bytes(craft_pack(0, &packed, &bomb_toc, 1, 0)).unwrap();
    let err = reader.read_bytes("lie.txt").expect_err("inflate bomb must be capped");
    assert_eq!(err.code(), "corrupt_entry");
}
