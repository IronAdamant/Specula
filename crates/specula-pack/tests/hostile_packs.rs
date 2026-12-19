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

#[test]
fn rejects_deflate_packed_len_abuse_trailing_bytes_case_collision_and_gaps() {
    // 1. Deflate packed_len > raw_len + 64 rejected in TOC.
    let bloated_payload = vec![0x03u8; 100];
    let bloated_toc = encode_raw_toc(&[RawEntry {
        path: b"tiny.txt",
        op: 0,
        compression: Compression::Deflate as u8,
        reserved_entry: 0,
        offset: HEADER_LEN as u64,
        packed_len: bloated_payload.len() as u64,
        raw_len: 1,
        raw_crc32: crc32(b"a"),
    }]);
    let err = PackReader::from_bytes(craft_pack(0, &bloated_payload, &bloated_toc, 1, 0))
        .err()
        .expect("bloated deflate packed_len");
    assert_eq!(err.code(), "invalid_entry");

    // 2. Trailing bytes after DEFLATE BFINAL rejected on read.
    let plain = b"hello world from specula pack";
    let mut deflated_with_junk = compress(plain, Level::Default);
    deflated_with_junk.push(0xDE);
    deflated_with_junk.push(0xAD);
    let junk_toc = encode_raw_toc(&[RawEntry {
        path: b"trail.txt",
        op: 0,
        compression: Compression::Deflate as u8,
        reserved_entry: 0,
        offset: HEADER_LEN as u64,
        packed_len: deflated_with_junk.len() as u64,
        raw_len: plain.len() as u64,
        raw_crc32: crc32(plain),
    }]);
    let reader = PackReader::from_bytes(craft_pack(0, &deflated_with_junk, &junk_toc, 1, 0)).unwrap();
    let err = reader.read_bytes("trail.txt").expect_err("trailing deflate bytes must fail");
    assert_eq!(err.code(), "corrupt_entry");

    // 3. ASCII case-colliding TOC paths ("A.json" vs "a.json") rejected.
    let case_toc = encode_raw_toc(&[
        RawEntry {
            path: b"A.json",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64,
            packed_len: 2,
            raw_len: 2,
            raw_crc32: crc32(b"{}"),
        },
        RawEntry {
            path: b"a.json",
            op: 0,
            compression: 0,
            reserved_entry: 0,
            offset: HEADER_LEN as u64 + 2,
            packed_len: 2,
            raw_len: 2,
            raw_crc32: crc32(b"{}"),
        },
    ]);
    let err = PackReader::from_bytes(craft_pack(0, b"{}{}", &case_toc, 2, 0))
        .err()
        .expect("case collision");
    assert_eq!(err.code(), "duplicate_path");

    // 4. Pack-wide MAX_TOTAL_RAW_BYTES cap enforced (17 entries * 256 MiB > 4 GiB).
    let compressed_zero = compress(&[0u8; 4], Level::Default);
    let mut big_payload = Vec::new();
    let mut big_entries = Vec::new();
    let mut names = Vec::new();
    for i in 0..17u32 {
        names.push(format!("e{i:02}.bin"));
    }
    for (i, name) in names.iter().enumerate() {
        let off = HEADER_LEN as u64 + (i * compressed_zero.len()) as u64;
        big_payload.extend_from_slice(&compressed_zero);
        big_entries.push(RawEntry {
            path: name.as_bytes(),
            op: 0,
            compression: Compression::Deflate as u8,
            reserved_entry: 0,
            offset: off,
            packed_len: compressed_zero.len() as u64,
            raw_len: MAX_ENTRY_RAW_LEN,
            raw_crc32: 0,
        });
    }
    let big_toc = encode_raw_toc(&big_entries);
    let err = PackReader::from_bytes(craft_pack(0, &big_payload, &big_toc, 17, 0))
        .err()
        .expect("pack-wide raw bytes cap");
    assert_eq!(err.code(), "entry_too_large");

    // 5. Payload gap between header and first entry rejected.
    let gap_toc = encode_raw_toc(&[RawEntry {
        path: b"a.txt",
        op: 0,
        compression: 0,
        reserved_entry: 0,
        offset: HEADER_LEN as u64 + 4,
        packed_len: 2,
        raw_len: 2,
        raw_crc32: crc32(b"hi"),
    }]);
    let err = PackReader::from_bytes(craft_pack(0, b"XXXXhi", &gap_toc, 1, 0))
        .err()
        .expect("payload gap");
    assert_eq!(err.code(), "invalid_entry");
}

#[test]
fn public_decode_toc_revalidates_crafted_header_without_oom_or_overflow() {
    use specula_pack::format::{decode_toc, PackHeader};
    // Direct struct with huge entry_count and overflowing toc_offset + toc_len.
    let hostile_hdr = PackHeader {
        flags: 0,
        entry_count: u32::MAX,
        toc_offset: u64::MAX - 10,
        toc_len: 100,
        toc_crc32: 0,
        reserved: 0,
    };
    let err = decode_toc(&hostile_hdr, &[]).unwrap_err();
    assert_eq!(err.code(), "too_many_entries");

    let overflow_hdr = PackHeader {
        flags: 0,
        entry_count: 1,
        toc_offset: u64::MAX - 10,
        toc_len: 64,
        toc_crc32: 0,
        reserved: 0,
    };
    let err = decode_toc(&overflow_hdr, &[]).unwrap_err();
    assert_eq!(err.code(), "invalid_toc_bounds");
}

#[test]
fn rejects_windows_reserved_device_names_and_trailing_dots_or_spaces() {
    for bad in [
        "con",
        "CON.json",
        "dir/nul.txt",
        "aux",
        "PRN.bin",
        "com1",
        "COM9.json",
        "lpt1",
        "dir/LPT9.dat/file.txt",
        "trailing_dot.",
        "dir./file.json",
        "trailing_space ",
        "dir /file.json",
    ] {
        let err = specula_pack::validate_asset_path(bad).expect_err(bad);
        assert_eq!(err.code(), "invalid_path", "bad={bad:?}, err={err}");
    }
    // Non-reserved names remain valid.
    for ok in ["console.json", "com0.json", "com10.json", "lpt0.txt", "a.b.json", "sub/data.json"] {
        specula_pack::validate_asset_path(ok).unwrap_or_else(|e| panic!("{ok:?}: {e}"));
    }
}

#[test]
fn seal_bytes_validates_toc_and_verify_and_open_avoids_toctou() {
    use specula_pack::{seal_bytes, verify_and_open, SealStatus};

    // Valid header with corrupt TOC must fail seal_bytes!
    let mut b = PackBuilder::new();
    b.add_bytes("a.json", b"{\"x\":1}".to_vec()).unwrap();
    let (mut bytes, _) = b.build_bytes().unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    let err = seal_bytes(&bytes).expect_err("corrupt TOC must fail seal_bytes");
    assert_eq!(err.code(), "corrupt_toc");

    // Valid pack round-trips through verify_and_open.
    let (valid_bytes, _) = b.build_bytes().unwrap();
    let tmp = std::env::temp_dir().join(format!("specula_seal_verify_open_{}.spak", std::process::id()));
    std::fs::write(&tmp, &valid_bytes).unwrap();
    let sealed = seal_bytes(&valid_bytes).unwrap();
    if let SealStatus::Verified(seal) = sealed {
        let (status, reader) = verify_and_open(&tmp, &seal.sha256_hex).unwrap();
        assert_eq!(status, SealStatus::Verified(seal.clone()));
        let reader = reader.expect("verified reader");
        assert_eq!(reader.read_bytes("a.json").unwrap(), b"{\"x\":1}");

        // Wrong expected hash returns Mismatch and None reader.
        let wrong = "0".repeat(64);
        let (bad_status, no_reader) = verify_and_open(&tmp, &wrong).unwrap();
        assert!(matches!(bad_status, SealStatus::Mismatch { .. }));
        assert!(no_reader.is_none());

        // Tampering ANY byte (including the TOC tail) reports SealStatus::Mismatch first
        // (authenticate-then-parse) rather than leaking TOC parse errors on untrusted bytes.
        let mut tampered_toc = valid_bytes.clone();
        let tail = tampered_toc.len() - 1;
        tampered_toc[tail] ^= 0x01;
        std::fs::write(&tmp, &tampered_toc).unwrap();
        let (toc_tamper_status, toc_no_reader) = verify_and_open(&tmp, &seal.sha256_hex).unwrap();
        assert!(matches!(toc_tamper_status, SealStatus::Mismatch { .. }), "got {toc_tamper_status:?}");
        assert!(toc_no_reader.is_none());
    }
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn mod_output_path_rejects_parent_dir_traversal() {
    use specula_pack::mods::check_mod_output_path;
    let dir = std::path::Path::new("some_mod_dir");
    let out = std::path::Path::new("out/../escape.spak");
    let err = check_mod_output_path(dir, out).expect_err("ParentDir must be rejected");
    assert_eq!(err.code(), "invalid_path");
}
