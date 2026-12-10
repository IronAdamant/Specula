use super::*;
use crate::journal::{commit, Journal, Kind};
use crate::world::World;

fn file(text: &str) -> ProjectFile {
    ProjectFile::new(FileKind::Recipe, Arc::from(text), 1, Arc::from("t"))
}

/// A small deterministic stream of numbers (the tests' own: no clock, no randomness).
fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *seed >> 33
}

/// **The shared list keeps the store's order through every insert and removal**, splits its
/// chunks, and a copy lent before a change never sees it (one chunk copied, not the store).
#[test]
fn files_keep_their_order_and_a_lent_copy_never_changes() {
    let mut f = Files::default();
    let mut want: BTreeMap<String, u64> = BTreeMap::new();
    let mut seed = 7;
    for _ in 0..5000 {
        let n = next(&mut seed) % 3000;
        let path = format!("assets/models/m{n:04}.json");
        if next(&mut seed).is_multiple_of(4) {
            assert_eq!(f.remove(&path).is_some(), want.remove(&path).is_some(), "{path}");
        } else {
            let hash = next(&mut seed);
            f.put(Entry::new(&path, FileKind::Recipe, Arc::from("{}"), hash));
            want.insert(path, hash);
        }
    }
    let got: Vec<(String, u64)> = f.iter().map(|e| (e.path.to_string(), e.hash)).collect();
    let expected: Vec<(String, u64)> = want.iter().map(|(p, h)| (p.clone(), *h)).collect();
    assert_eq!(got, expected, "every entry once, in path order");
    assert_eq!(f.len(), want.len());
    assert!(f.chunks.len() > 1 && f.chunks.iter().all(|c| !c.is_empty() && c.len() <= 2 * CHUNK), "{}", f.chunks.len());
    for (p, h) in &want {
        assert_eq!(f.get(p).map(|e| e.hash), Some(*h));
    }
    // Lent, then changed: the lent copy is as it was, and the two share every chunk but one.
    let lent = f.clone();
    let (first, _) = want.iter().next().unwrap();
    f.put(Entry::new(first, FileKind::Recipe, Arc::from("{}"), 1));
    f.put(Entry::new("assets/models/zz_new.json", FileKind::Recipe, Arc::from("{}"), 2));
    assert_eq!(lent.get(first).map(|e| e.hash), want.get(first).copied(), "a lent copy saw a later change");
    assert!(lent.get("assets/models/zz_new.json").is_none() && f.get("assets/models/zz_new.json").is_some());
    let shared = lent.chunks.iter().zip(f.chunks.iter()).filter(|(a, b)| Arc::ptr_eq(a, b)).count();
    assert!(shared + 2 >= lent.chunks.len(), "a change copied {} of {} chunks", lent.chunks.len() - shared, lent.chunks.len());
    // A path not there copies nothing.
    let before = f.clone();
    assert!(f.remove("assets/models/nowhere.json").is_none());
    assert!(Arc::ptr_eq(&before.chunks, &f.chunks));
}

/// The mirror's entries and counts are the store's.
fn same(m: &Mirror, world: &World) {
    let got: Vec<(&str, u64)> = m.files().iter().map(|e| (&*e.path, e.hash)).collect();
    let want: Vec<(&str, u64)> = world.files().iter().map(|(p, f)| (p.as_str(), f.hash)).collect();
    assert_eq!(got, want);
    let counted = Facts::of_files(false, world.files().iter().map(|(p, f)| (p.as_str(), f.kind)));
    assert_eq!(m.facts(false), counted);
}

/// **The mirror follows the store by the files that changed**: a store of thousands brought up
/// to date after one write looks at that one path; nothing changed, at none; a change the
/// journal does not hold (a write outside a commit, as a world load makes) is found by comparing
/// the whole store once; and whatever happened, its entries and counts are the store's.
#[test]
fn the_mirror_follows_the_store_by_the_files_that_changed() {
    let mut world = World::default();
    // (As the live world records: a test world records nothing unless told.)
    world.set_recording(crate::world::Recording::Full);
    let mut journal = Journal::new(&world, "mirror");
    let mut m = Mirror::default();
    let look = |m: &mut Mirror, world: &World, journal: &Journal| {
        LOOKED.with(|v| v.set(0));
        let how = m.update(world.files(), world.files_revision(), journal);
        (how, LOOKED.with(std::cell::Cell::get))
    };
    commit(&mut world, &mut journal, 1, "mason", Kind::File, None, |w| {
        for i in 0..crate::project::MAX_FILES {
            w.put_file_raw(&format!("assets/models/props/r{i:04}.json"), Some(file("{}")), false);
        }
        w.put_file_raw("notes/brief.md", Some(ProjectFile::new(FileKind::Note, Arc::from("x"), 1, Arc::from("t"))), false);
        Ok(())
    })
    .unwrap();
    // (Its first look is the whole store: it had seen none of it.)
    assert!(matches!(look(&mut m, &world, &journal).0, Update::Whole(_)));
    same(&m, &world);
    assert_eq!(m.facts(true).count("recipes"), crate::project::MAX_FILES);
    let lent = m.files().clone();
    // One write: one path looked at.
    commit(&mut world, &mut journal, 2, "mason", Kind::File, None, |w| {
        w.put_file_raw("assets/models/props/r0007.json", Some(file(r#"{"parts": []}"#)), false);
        Ok(())
    })
    .unwrap();
    assert_eq!(look(&mut m, &world, &journal), (Update::Paths(1), 1));
    same(&m, &world);
    assert_ne!(lent.get("assets/models/props/r0007.json").map(|e| e.hash), m.files().get("assets/models/props/r0007.json").map(|e| e.hash), "the lent copy is the old one");
    // Nothing changed (and a commit that is not of files): no path looked at.
    assert_eq!(look(&mut m, &world, &journal), (Update::Same, 0));
    // A delete and a create in one commit, and the brief gone: two paths and the counts.
    commit(&mut world, &mut journal, 3, "mason", Kind::File, None, |w| {
        w.put_file_raw("assets/models/props/r0001.json", None, false);
        w.put_file_raw("assets/ui/title.json", Some(ProjectFile::new(FileKind::UiScreen, Arc::from("{}"), 1, Arc::from("t"))), false);
        w.put_file_raw("notes/brief.md", None, false);
        Ok(())
    })
    .unwrap();
    assert_eq!(look(&mut m, &world, &journal).0, Update::Paths(3));
    same(&m, &world);
    assert!(!m.facts(true).brief && m.facts(true).count("interface") == 1);
    // A change the journal does not hold: the whole store, once, and right.
    world.put_file_raw("assets/models/props/r0002.json", Some(file(r#"{"stray": 1}"#)), false);
    let _ = world.take_changes();
    assert!(matches!(look(&mut m, &world, &journal).0, Update::Whole(_)));
    same(&m, &world);
    // Many commits between two looks: every path they wrote, once each.
    for i in 0..20 {
        commit(&mut world, &mut journal, 10 + i, "mason", Kind::File, None, |w| {
            w.put_file_raw(&format!("assets/models/props/r{:04}.json", 100 + i % 5), Some(file(&format!(r#"{{"v": {i}}}"#))), false);
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(look(&mut m, &world, &journal), (Update::Paths(5), 5));
    same(&m, &world);
}
