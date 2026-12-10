//! **The store as the catalogue and the orientation read it**: one shared, immutable copy of
//! the store's entries (paths, kinds and texts shared, never copied), kept up to date on the
//! engine thread by the files that changed, and lent to a caller's thread by a pointer
//! (docs/design/ORIENTATION.md, "Bounds").
//!
//! - [`Files`] is a sorted list of the store's entries in chunks of at most `2 * CHUNK`, each
//!   chunk shared: a change copies the one chunk it lands in (when a caller still holds the
//!   old one) and the list of chunks' pointers, never the store. Lending it is one pointer
//!   copied.
//! - [`Mirror`] keeps a [`Files`] and the orientation's counts equal to the world's store. It is
//!   brought up to date by the paths the journal says changed since it was last brought up to
//!   date: the world's files revision moves by one for each file change, and each is a
//!   `Change::File` in the journal; when the two counts agree, only those paths are looked at.
//!   When they do not (a world loaded, a commit rolled back, entries the journal no longer
//!   keeps), the whole store is compared once, entry by entry, by content hash.

use crate::orient::Facts;
use crate::project::{FileKind, ProjectFile};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Entries a chunk holds after a split.
pub const CHUNK: usize = 256;

/// One file of the store, as lent.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: Arc<str>,
    pub kind: FileKind,
    /// [`crate::orient::kind_label`] of it: `None` for a file the catalogue does not list.
    pub label: Option<&'static str>,
    pub text: Arc<str>,
    /// The store's content hash ([`crate::project::text_hash`]).
    pub hash: u64,
}

impl Entry {
    pub fn new(path: &str, kind: FileKind, text: Arc<str>, hash: u64) -> Entry {
        Entry { path: Arc::from(path), kind, label: crate::orient::kind_label(path, kind), text, hash }
    }
}

/// The store's entries, sorted by path, shared in chunks (see the module's notes).
#[derive(Clone, Default)]
pub struct Files {
    chunks: Arc<Vec<Arc<Vec<Entry>>>>,
    len: usize,
}

/// The chunk `path` is in, or would go in: the last whose first path is not after it.
fn chunk_of(chunks: &[Arc<Vec<Entry>>], path: &str) -> usize {
    chunks.partition_point(|c| &*c[0].path <= path).saturating_sub(1)
}

impl Files {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Every entry, in path order.
    pub fn iter(&self) -> impl Iterator<Item = &Entry> + '_ {
        self.chunks.iter().flat_map(|c| c.iter())
    }

    pub fn get(&self, path: &str) -> Option<&Entry> {
        let c = self.chunks.get(chunk_of(&self.chunks, path))?;
        c.binary_search_by(|e| (*e.path).cmp(path)).ok().map(|i| &c[i])
    }

    /// Puts `e` in its place; answers the entry it replaced.
    pub fn put(&mut self, e: Entry) -> Option<Entry> {
        let i = chunk_of(&self.chunks, &e.path);
        let chunks = Arc::make_mut(&mut self.chunks);
        if chunks.is_empty() {
            chunks.push(Arc::new(vec![e]));
            self.len = 1;
            return None;
        }
        let c = Arc::make_mut(&mut chunks[i]);
        match c.binary_search_by(|x| (*x.path).cmp(&e.path)) {
            Ok(j) => Some(std::mem::replace(&mut c[j], e)),
            Err(j) => {
                c.insert(j, e);
                self.len += 1;
                if c.len() > 2 * CHUNK {
                    let tail = c.split_off(CHUNK);
                    chunks.insert(i + 1, Arc::new(tail));
                }
                None
            }
        }
    }

    /// Takes `path` out; answers the entry it was.
    pub fn remove(&mut self, path: &str) -> Option<Entry> {
        // (Looked up first: a path that is not here copies no chunk.)
        self.get(path)?;
        let i = chunk_of(&self.chunks, path);
        let chunks = Arc::make_mut(&mut self.chunks);
        let c = Arc::make_mut(&mut chunks[i]);
        let j = c.binary_search_by(|x| (*x.path).cmp(path)).ok()?;
        let e = c.remove(j);
        self.len -= 1;
        if c.is_empty() {
            chunks.remove(i);
        }
        Some(e)
    }

    /// Made from a list of `(path, kind, text)` (the tests' stores).
    pub fn of<'a>(files: impl IntoIterator<Item = (&'a str, FileKind, Arc<str>)>) -> Files {
        let mut f = Files::default();
        for (p, k, t) in files {
            let hash = crate::project::text_hash(&t);
            f.put(Entry::new(p, k, t, hash));
        }
        f
    }
}

/// How [`Mirror::update`] brought the mirror up to date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    /// Nothing changed since.
    Same,
    /// The paths the journal named were looked at (how many).
    Paths(usize),
    /// The whole store was compared (how many entries).
    Whole(usize),
}

/// The store's mirror and its counts (see the module's notes).
#[derive(Default)]
pub struct Mirror {
    files: Files,
    /// The orientation's counts of the files (no `project`, no `unlisted`: the engine's).
    counts: Facts,
    /// The files revision and the journal's last entry it is up to date with.
    rev: Option<u64>,
    seq: u64,
}

impl Mirror {
    pub fn files(&self) -> &Files {
        &self.files
    }

    /// The orientation's counts of the store's files, with `project` set.
    pub fn facts(&self, project: bool) -> Facts {
        Facts { project, ..self.counts.clone() }
    }

    /// Brings the mirror up to `files` at `revision`, by the paths `journal` says changed since
    /// it was last brought up to date (see the module's notes).
    pub fn update(&mut self, files: &BTreeMap<String, ProjectFile>, revision: u64, journal: &crate::journal::Journal) -> Update {
        let last = journal.last_seq();
        if self.rev == Some(revision) {
            // (No file changed, so no entry since holds a file change: none is read again.)
            self.seq = last;
            return Update::Same;
        }
        let changed = self.rev.filter(|was| revision > *was && last >= self.seq).and_then(|was| {
            let mut paths: BTreeSet<&str> = BTreeSet::new();
            let mut n = 0u64;
            for e in journal.entries_after(self.seq, true) {
                for c in &e.changes {
                    if let crate::world::Change::File { path, .. } = c {
                        n += 1;
                        paths.insert(crate::project::project_path_of(path).unwrap_or(path.as_str()));
                    }
                }
            }
            (n == revision - was).then_some(paths)
        });
        let how = match changed {
            Some(paths) => {
                let n = paths.len();
                for p in paths {
                    self.sync_one(p, files.get(p));
                }
                Update::Paths(n)
            }
            None => {
                for (p, f) in files {
                    self.sync_one(p, Some(f));
                }
                let gone: Vec<Arc<str>> = self.files.iter().filter(|e| !files.contains_key(&*e.path)).map(|e| Arc::clone(&e.path)).collect();
                for p in gone {
                    self.sync_one(&p, None);
                }
                Update::Whole(files.len())
            }
        };
        self.rev = Some(revision);
        self.seq = last;
        how
    }

    /// The mirror's entry at `path` made `file` (`None`: gone), counts kept.
    fn sync_one(&mut self, path: &str, file: Option<&ProjectFile>) {
        #[cfg(test)]
        LOOKED.with(|v| v.set(v.get() + 1));
        match file {
            Some(f) => {
                if self.files.get(path).is_some_and(|e| e.hash == f.hash && e.kind == f.kind) {
                    return;
                }
                if let Some(old) = self.files.put(Entry::new(path, f.kind, Arc::clone(&f.text), f.hash)) {
                    self.counts.count_file(&old.path, old.kind, false);
                }
                self.counts.count_file(path, f.kind, true);
            }
            None => {
                if let Some(old) = self.files.remove(path) {
                    self.counts.count_file(&old.path, old.kind, false);
                }
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Paths [`Mirror::update`] looked at on this thread (the tests count work).
    pub(crate) static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
