//! Integration tests dogfooding `specula-pack` against all 207 assets of Sepulcra.

use specula_pack::{
    diff_to_delta, pack_dir, render_notices, seal_pack, verify_licenses, verify_seal, AssetSource,
    Compression, LicenseManifest, LicenseMatcher, LooseDir, OverrideKind, PackBuilder, PackError,
    PackOrigin, PackReader, PackSeal, PackStack, SealStatus,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TMP: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> TempDir {
        let id = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "specula_pack_{label}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        TempDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sepulcra_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/sepulcra")
}

fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read_dir src") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file_type");
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_tree(&entry.path(), &target);
        } else if ty.is_file() {
            fs::copy(entry.path(), target).expect("copy file");
        }
    }
}

#[test]
fn sepulcra_licenses_manifest_passes_with_zero_missing_and_zero_invalid() {
    let root = sepulcra_root();
    let manifest_path = root.join("licenses.json");
    let assets_dir = root.join("assets");

    let manifest = LicenseManifest::load(&manifest_path).expect("parse games/sepulcra/licenses.json");
    let audit = verify_licenses(&assets_dir, &manifest).expect("Sepulcra licences must verify cleanly");

    assert_eq!(audit.total_files, 207, "expected all 207 Sepulcra assets");
    assert_eq!(audit.covered.len(), 207);
    assert!(audit.missing.is_empty(), "missing: {:?}", audit.missing);
    assert!(audit.invalid.is_empty(), "invalid: {:?}", audit.invalid);
    assert!(audit.is_clean());

    let notices_a = render_notices(&manifest, &audit);
    let notices_b = render_notices(&manifest, &audit);
    assert_eq!(notices_a, notices_b, "LICENSES.txt rendering must be deterministic");
    assert!(notices_a.contains("MIT OR Apache-2.0"));
    assert!(notices_a.contains("Specula contributors"));
    assert!(notices_a.contains("Covered assets: 207 / 207"));
    assert!(notices_a.contains("Alegreya"));
    assert!(notices_a.contains("recipes/tombstone.json"));
}

#[test]
fn omitting_even_one_sepulcra_asset_hard_fails_verification() {
    let root = sepulcra_root();
    let manifest = LicenseManifest::load(&root.join("licenses.json")).expect("parse manifest");
    let assets_dir = root.join("assets");

    let mut incomplete = manifest.clone();
    let before = incomplete.entries.len();
    incomplete
        .entries
        .retain(|e| e.matcher != LicenseMatcher::Path("recipes/tombstone.json".into()));
    assert_eq!(incomplete.entries.len(), before - 1);

    let err = verify_licenses(&assets_dir, &incomplete).expect_err("omitted asset must hard-fail");
    assert_eq!(err.code(), "license_audit_failed");
    let audit = err.license_audit().expect("structured LicenseAudit attached");
    assert_eq!(audit.missing, vec!["recipes/tombstone.json".to_owned()]);
    assert!(audit.invalid.is_empty());
    assert_eq!(audit.covered.len(), 206);
    assert_eq!(audit.total_files, 207);
}

#[test]
fn packing_sepulcra_is_reproducible_roundtrips_every_byte_and_seals() {
    let assets_dir = sepulcra_root().join("assets");
    let tmp = TempDir::new("sepulcra_base");
    let pack_a = tmp.path().join("base_a.spak");
    let pack_b = tmp.path().join("base_b.spak");

    let stats_a = pack_dir(&assets_dir, &pack_a).expect("pack Sepulcra pass 1");
    let stats_b = pack_dir(&assets_dir, &pack_b).expect("pack Sepulcra pass 2");
    assert_eq!(stats_a, stats_b);
    assert_eq!(stats_a.entry_count, 207);
    assert_eq!(stats_a.put_count, 207);
    assert_eq!(stats_a.tombstone_count, 0);
    assert!(stats_a.deflated_count > 170, "text assets should deflate well");
    assert!(
        stats_a.total_bytes < stats_a.raw_bytes / 2,
        "expected strong compression on Sepulcra text assets: {} vs {}",
        stats_a.total_bytes,
        stats_a.raw_bytes
    );
    println!(
        "sepulcra base.spak: entries={} (deflated={}, stored={}), raw={} B, packed_payload={} B, total={} B, ratio={:.4}",
        stats_a.entry_count,
        stats_a.deflated_count,
        stats_a.stored_count,
        stats_a.raw_bytes,
        stats_a.packed_bytes,
        stats_a.total_bytes,
        stats_a.pack_ratio()
    );

    let bytes_a = fs::read(&pack_a).expect("read pack_a");
    let bytes_b = fs::read(&pack_b).expect("read pack_b");
    assert_eq!(bytes_a, bytes_b, "identical inputs must produce bit-for-bit identical .spak");

    let reader = PackReader::open(&pack_a).expect("open base_a.spak");
    assert!(!reader.is_delta());
    assert_eq!(reader.len(), 207);
    reader.verify_all().expect("verify all 207 CRCs");

    let loose = LooseDir::open(&assets_dir).expect("open loose Sepulcra assets");
    let stack = PackStack::open(&[(PackOrigin::Base, pack_a.as_path())]).expect("mount base.spak");

    let loose_list = loose.list_prefix("").expect("list loose");
    let pack_list = stack.list_prefix("").expect("list stack");
    assert_eq!(loose_list, pack_list);
    assert_eq!(pack_list.len(), 207);

    for rel in &pack_list {
        assert!(stack.exists(rel));
        assert_eq!(stack.origin_of(rel), Some(PackOrigin::Base));
        assert_eq!(loose.origin_of(rel), Some(PackOrigin::Loose));
        let expected = loose.read_bytes(rel).expect("read loose");
        let actual = stack.read_bytes(rel).expect("read packed");
        assert_eq!(actual, expected, "byte mismatch for {rel}");
    }

    let recipes = stack.list_prefix("recipes/").expect("list recipes");
    assert_eq!(recipes.len(), 102);
    assert!(recipes.iter().all(|p| p.starts_with("recipes/")));

    // OS SHA-256 seal check (CNG bcrypt on Windows, honest UnsupportedPlatform elsewhere).
    match seal_pack(&pack_a).expect("seal_pack") {
        SealStatus::Verified(seal) => {
            assert_eq!(seal.sha256_hex.len(), 64);
            assert_eq!(seal.byte_len, stats_a.total_bytes);
            assert_eq!(seal.entry_count, 207);
            assert_eq!(seal.toc_crc32, stats_a.toc_crc32);

            let roundtrip = PackSeal::from_json(&seal.to_json()).expect("PackSeal JSON roundtrip");
            assert_eq!(roundtrip, seal);

            let verified = verify_seal(&pack_a, &seal.sha256_hex).expect("verify_seal");
            assert_eq!(verified, SealStatus::Verified(seal.clone()));

            // Tampering with 1 byte in the file must report Mismatch.
            let tampered = tmp.path().join("tampered.spak");
            let mut bad = bytes_a;
            bad[50] ^= 0x01;
            fs::write(&tampered, &bad).expect("write tampered");
            let status = verify_seal(&tampered, &seal.sha256_hex).expect("verify tampered");
            assert!(matches!(status, SealStatus::Mismatch { .. }), "got {status:?}");
        }
        SealStatus::UnsupportedPlatform => {
            #[cfg(windows)]
            panic!("Windows must support OS SHA-256 via bcrypt.dll");
        }
        other => panic!("unexpected seal_pack status: {other:?}"),
    }
}

#[test]
fn sepulcra_delta_patch_add_modify_delete_and_mod_stack() {
    let assets_dir = sepulcra_root().join("assets");
    let tmp = TempDir::new("sepulcra_delta");
    let base_path = tmp.path().join("base.spak");
    let v2_dir = tmp.path().join("v2_assets");
    let patch_path = tmp.path().join("patch_001.spak");

    let base_stats = pack_dir(&assets_dir, &base_path).expect("pack base");
    let base_reader = PackReader::open(&base_path).expect("open base");

    // Mutate a copy of Sepulcra's assets: modify 1, add 1, delete 2, drop hidden cache junk.
    copy_tree(&assets_dir, &v2_dir);
    let modified_style = b"{\"style\":\"sepulcra\",\"version\":2,\"patched\":true}\n";
    fs::write(v2_dir.join("style.json"), modified_style).expect("modify style.json");
    let added_recipe = b"{\"recipe\":1,\"name\":\"obsidian_lantern\",\"parts\":[]}\n";
    fs::write(v2_dir.join("recipes").join("obsidian_lantern.json"), added_recipe)
        .expect("add new recipe");
    fs::remove_file(v2_dir.join("recipes").join("tombstone.json")).expect("delete tombstone");
    fs::remove_file(v2_dir.join("sounds").join("ui_hover.json")).expect("delete ui_hover");
    fs::write(v2_dir.join(".DS_Store"), b"mac junk").expect("write hidden junk");
    fs::write(v2_dir.join("Thumbs.db"), b"win junk").expect("write cache junk");

    let delta = diff_to_delta(&base_reader, &v2_dir, &patch_path).expect("diff_to_delta");
    assert_eq!(delta.added, 1);
    assert_eq!(delta.modified, 1);
    assert_eq!(delta.deleted, 2);
    assert_eq!(delta.unchanged, 204);
    assert_eq!(delta.pack.entry_count, 4);
    assert_eq!(delta.pack.put_count, 2);
    assert_eq!(delta.pack.tombstone_count, 2);
    assert!(
        delta.pack.total_bytes < base_stats.total_bytes / 20,
        "delta patch should be tiny: {} vs base {}",
        delta.pack.total_bytes,
        base_stats.total_bytes
    );

    let patch_reader = PackReader::open(&patch_path).expect("open patch");
    assert!(patch_reader.is_delta());

    let stack = PackStack::open(&[
        (PackOrigin::Base, base_path.as_path()),
        (PackOrigin::Patch(1), patch_path.as_path()),
    ])
    .expect("mount base + patch 1");

    assert_eq!(stack.len(), 206);
    assert!(!stack.exists("recipes/tombstone.json"));
    assert_eq!(stack.origin_of("recipes/tombstone.json"), None);
    assert_eq!(
        stack.read_bytes("recipes/tombstone.json").unwrap_err().code(),
        "not_found"
    );
    assert!(!stack.exists("sounds/ui_hover.json"));
    assert!(!stack.exists(".DS_Store"));
    assert!(!stack.exists("Thumbs.db"));

    assert_eq!(stack.read_bytes("style.json").expect("read patched style"), modified_style);
    assert_eq!(stack.origin_of("style.json"), Some(PackOrigin::Patch(1)));

    assert_eq!(
        stack.read_bytes("recipes/obsidian_lantern.json").expect("read added recipe"),
        added_recipe
    );
    assert_eq!(
        stack.origin_of("recipes/obsidian_lantern.json"),
        Some(PackOrigin::Patch(1))
    );
    assert_eq!(stack.origin_of("captions.json"), Some(PackOrigin::Base));

    let recipes = stack.list_prefix("recipes/").expect("list recipes");
    assert!(!recipes.iter().any(|p| p == "recipes/tombstone.json"));
    assert!(recipes.iter().any(|p| p == "recipes/obsidian_lantern.json"));

    let overrides = stack.overrides();
    assert_eq!(overrides.len(), 3);
    assert!(overrides.iter().any(|o| o.path == "style.json"
        && o.shadowed == PackOrigin::Base
        && o.winner == PackOrigin::Patch(1)
        && o.kind == OverrideKind::Replaced));
    assert!(overrides.iter().any(|o| o.path == "recipes/tombstone.json"
        && o.shadowed == PackOrigin::Base
        && o.winner == PackOrigin::Patch(1)
        && o.kind == OverrideKind::Tombstoned));

    // Part 9 mod stacking seam: two mods touching the same file + one mod restoring a tombstone.
    let mod_a_path = tmp.path().join("mod_a.spak");
    let mod_b_path = tmp.path().join("mod_b.spak");
    let mut mod_a = PackBuilder::new();
    mod_a
        .add_bytes("recipes/tombstone.json", b"{\"restored\":true}".to_vec())
        .unwrap()
        .add_bytes("style.json", b"{\"mod\":\"a\"}".to_vec())
        .unwrap();
    mod_a.write_file(&mod_a_path).unwrap();

    let mut mod_b = PackBuilder::new();
    mod_b
        .add_bytes("style.json", b"{\"mod\":\"b\"}".to_vec())
        .unwrap();
    mod_b.write_file(&mod_b_path).unwrap();

    let modded = PackStack::open(&[
        (PackOrigin::Base, base_path.as_path()),
        (PackOrigin::Patch(1), patch_path.as_path()),
        (PackOrigin::Mod("restorer".into()), mod_a_path.as_path()),
        (PackOrigin::Mod("theme_override".into()), mod_b_path.as_path()),
    ])
    .expect("mount full stack");

    assert!(modded.exists("recipes/tombstone.json"));
    assert_eq!(
        modded.origin_of("recipes/tombstone.json"),
        Some(PackOrigin::Mod("restorer".into()))
    );
    assert_eq!(
        modded.read_text("style.json").unwrap(),
        "{\"mod\":\"b\"}"
    );
    assert_eq!(
        modded.origin_of("style.json"),
        Some(PackOrigin::Mod("theme_override".into()))
    );

    assert!(modded.overrides().iter().any(|o| o.path == "recipes/tombstone.json"
        && o.shadowed == PackOrigin::Patch(1)
        && o.winner == PackOrigin::Mod("restorer".into())
        && o.kind == OverrideKind::Restored));

    let conflicts = modded.mod_conflicts();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].path, "style.json");
    assert_eq!(conflicts[0].mods, vec!["restorer", "theme_override"]);
    assert_eq!(
        conflicts[0].winner,
        Some(PackOrigin::Mod("theme_override".into()))
    );
}

#[test]
fn compression_auto_stores_precompressed_and_incompressible_entries() {
    let mut builder = PackBuilder::new();
    let zeroes = vec![0u8; 4096];
    let mut pseudo_random = Vec::with_capacity(2048);
    let mut state = 0x1234_5678_9abc_def0u64;
    for _ in 0..2048 {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        pseudo_random.push((state >> 56) as u8);
    }

    builder.add_bytes("tex/albedo.png", zeroes.clone()).unwrap();
    builder.add_bytes("audio/theme.ogg", zeroes.clone()).unwrap();
    builder.add_bytes("models/hero.glb", zeroes.clone()).unwrap();
    builder.add_bytes("tex/photo.jpg", zeroes.clone()).unwrap();
    builder.add_bytes("tex/photo2.JPEG", zeroes.clone()).unwrap();
    builder.add_bytes("data/random.bin", pseudo_random.clone()).unwrap();
    builder.add_bytes("data/text.json", zeroes.clone()).unwrap();

    let (bytes, stats) = builder.build_bytes().unwrap();
    assert_eq!(stats.stored_count, 6);
    assert_eq!(stats.deflated_count, 1);

    let reader = PackReader::from_bytes(bytes).unwrap();
    for stored in [
        "tex/albedo.png",
        "audio/theme.ogg",
        "models/hero.glb",
        "tex/photo.jpg",
        "tex/photo2.JPEG",
        "data/random.bin",
    ] {
        assert_eq!(
            reader.entry(stored).unwrap().compression,
            Compression::Stored,
            "{stored} should be Stored"
        );
    }
    assert_eq!(
        reader.entry("data/text.json").unwrap().compression,
        Compression::Deflate
    );
    assert_eq!(reader.read_bytes("data/random.bin").unwrap(), pseudo_random);
    assert_eq!(reader.read_bytes("data/text.json").unwrap(), zeroes);
}

#[test]
fn loose_dir_rejects_traversal_and_hostile_paths() {
    let loose = LooseDir::open(&sepulcra_root().join("assets")).expect("open LooseDir");
    for bad in [
        "../licenses.json",
        "recipes/../../Cargo.toml",
        "/etc/passwd",
        "recipes\\tombstone.json",
        "C:/Windows/win.ini",
        "C:style.json",
        "recipes//tombstone.json",
        "bad\0name.json",
        "",
    ] {
        assert!(!loose.exists(bad), "exists should be false for {bad:?}");
        let err = loose.read_bytes(bad).expect_err("must reject hostile path");
        assert_eq!(err.code(), "invalid_path", "path={bad:?}, err={err}");
        assert!(matches!(err, PackError::InvalidPath { .. }));
    }
}

#[test]
fn empty_packs_zero_byte_files_insertion_order_and_noop_delta() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<PackReader>();
    assert_send_sync::<PackStack>();
    assert_send_sync::<LooseDir>();

    // Empty pack round-trips cleanly.
    let (empty_bytes, empty_stats) = PackBuilder::new().build_bytes().unwrap();
    assert_eq!(empty_stats.entry_count, 0);
    assert_eq!(empty_bytes.len(), specula_pack::HEADER_LEN);
    let empty_reader = PackReader::from_bytes(empty_bytes).unwrap();
    assert!(empty_reader.is_empty());

    // Insertion order independence + multiple consecutive 0-byte files.
    let mut b1 = PackBuilder::new();
    b1.add_bytes("z/empty_2.txt", Vec::new()).unwrap();
    b1.add_bytes("a/empty_1.txt", Vec::new()).unwrap();
    b1.add_bytes("m/data.txt", b"hello world".to_vec()).unwrap();
    let (bytes1, _) = b1.build_bytes().unwrap();

    let mut b2 = PackBuilder::new();
    b2.add_bytes("m/data.txt", b"hello world".to_vec()).unwrap();
    b2.add_bytes("a/empty_1.txt", Vec::new()).unwrap();
    b2.add_bytes("z/empty_2.txt", Vec::new()).unwrap();
    let (bytes2, _) = b2.build_bytes().unwrap();
    assert_eq!(bytes1, bytes2, "pack bytes must not depend on insertion order");

    let reader = PackReader::from_bytes(bytes1).unwrap();
    assert_eq!(reader.read_bytes("a/empty_1.txt").unwrap(), Vec::<u8>::new());
    assert_eq!(reader.read_bytes("z/empty_2.txt").unwrap(), Vec::<u8>::new());
    assert_eq!(reader.read_text("m/data.txt").unwrap(), "hello world");

    // No-op delta against identical directory emits 0 entries and sets FLAG_DELTA.
    let tmp = TempDir::new("noop_delta");
    let dir = tmp.path().join("assets");
    fs::create_dir_all(dir.join("a")).unwrap();
    fs::create_dir_all(dir.join("m")).unwrap();
    fs::create_dir_all(dir.join("z")).unwrap();
    fs::write(dir.join("a/empty_1.txt"), b"").unwrap();
    fs::write(dir.join("z/empty_2.txt"), b"").unwrap();
    fs::write(dir.join("m/data.txt"), b"hello world").unwrap();

    let delta_path = tmp.path().join("noop.spak");
    let stats = diff_to_delta(&reader, &dir, &delta_path).unwrap();
    assert_eq!(stats.added, 0);
    assert_eq!(stats.modified, 0);
    assert_eq!(stats.deleted, 0);
    assert_eq!(stats.unchanged, 3);
    assert_eq!(stats.pack.entry_count, 0);
    let delta_reader = PackReader::open(&delta_path).unwrap();
    assert!(delta_reader.is_delta());

    // Invalid hex seal rejected cleanly.
    let err = verify_seal(&delta_path, "not-a-hex-digest").unwrap_err();
    assert_eq!(err.code(), "invalid_seal");
}
