//! A world: one `.tp` package holding a whole dashboard, made to sit in a
//! cloud folder (iCloud Drive, Google Drive, Dropbox, Syncthing) and be
//! open on several devices at once.
//!
//! ```text
//! My World.tp/
//!   world.json                  format, id, name
//!   layout/<device>.loro        every card: its file name, frontmatter, place
//!   notes/<id>/<device>.loro    one note's text and marks, with history
//!   ink/<file>/<device>.json    one note's drawing as each device last saved it
//! ```
//!
//! Each device writes only the files named after it, so a folder sync never
//! sees two devices change one file. Reading a world merges every device's
//! files: text and marks through Loro, card places key by key, drawings by
//! the newest save.
//!
//! The app reads and writes plain Markdown notes, so a world keeps a copy of
//! itself as an ordinary vault folder in the cache (the "mirror"). What the
//! app writes there is taken into the world with [`World::ingest`]; what
//! other devices change is written there by [`World::poll`]. The mirror can
//! be deleted at any time and is rebuilt from the package.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use loro::{ExportMode, Frontiers, LoroDoc, LoroMap, LoroValue};
use serde::{Deserialize, Serialize};
use tapestry_vault::frontmatter::{self, LayoutPatch};
use tapestry_vault::layout::fnv1a64;

use crate::body;

pub const FORMAT: u32 = 1;
pub const EXTENSION: &str = "tp";
const MANIFEST: &str = "world.json";
const LAYOUT_DIR: &str = "layout";
const NOTES_DIR: &str = "notes";
const INK_DIR: &str = "ink";
/// The mirror's ink, where the app keeps it.
const MIRROR_INK: &str = ".tapestry/ink";
/// How many earlier versions of a note are remembered, to merge a save
/// that was typed over one of them.
const VERSIONS: usize = 64;
/// A card's place, as frontmatter keys.
const PLACE_KEYS: [&str; 7] = ["x", "y", "w", "h", "world-x", "world-y", "world-scale"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub format: u32,
    pub id: String,
    pub name: String,
}

/// Whether `path` is a world package.
pub fn is_world(path: &Path) -> bool {
    path.join(MANIFEST).is_file() || path.extension().is_some_and(|e| e == EXTENSION)
}

/// Where worlds keep their mirrors and other things that can be rebuilt.
pub fn default_cache_base() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    if cfg!(target_os = "macos") {
        return home.join("Library/Caches/tapestry/worlds");
    }
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".cache"))
        .join("tapestry/worlds")
}

/// A fresh random id, as hex.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    format!("{:016x}", h.finish())
}

/// One card's entry in the layout.
#[derive(Debug, Clone, Default, PartialEq)]
struct Entry {
    rel: String,
    /// The frontmatter block exactly as written, `---` lines included.
    fm: String,
    place: [Option<f64>; 7],
}

impl Entry {
    fn patch(&self) -> LayoutPatch {
        let p = &self.place;
        LayoutPatch { x: p[0], y: p[1], w: p[2], h: p[3], world_x: p[4], world_y: p[5], world_scale: p[6] }
    }
}

fn place_of(text: &str) -> [Option<f64>; 7] {
    let l = frontmatter::read_layout(&frontmatter::split(text));
    [l.x, l.y, l.w, l.h, l.world_x, l.world_y, l.world_scale]
}

/// A note's document and the versions the mirror has shown of it.
struct Note {
    doc: LoroDoc,
    /// (hash of the whole file, hash of the body, the document's version).
    versions: VecDeque<(u64, u64, Frontiers)>,
}

impl Note {
    fn remember(&mut self, file: &str, body_md: &str) {
        let f = self.doc.oplog_frontiers();
        let (fh, bh) = (fnv1a64(file.as_bytes()), fnv1a64(body_md.as_bytes()));
        if self.versions.back().is_some_and(|v| v.0 == fh && v.1 == bh && v.2 == f) {
            return;
        }
        self.versions.push_back((fh, bh, f));
        if self.versions.len() > VERSIONS {
            self.versions.pop_front();
        }
    }

    fn version(&self, file_hash: Option<u64>, body_hash: Option<u64>) -> Option<Frontiers> {
        self.versions
            .iter()
            .rev()
            .find(|v| Some(v.0) == file_hash || Some(v.1) == body_hash)
            .map(|v| v.2.clone())
    }

    /// Sets the body to `md` as an edit of the version `base` (when known
    /// and older than now), so what others changed since stays.
    fn write(&mut self, md: &str, base: Option<Frontiers>) {
        if body::markdown(&self.doc) == md {
            return;
        }
        let now = self.doc.oplog_frontiers();
        match base.filter(|b| *b != now).and_then(|b| self.doc.fork_at(&b).ok()) {
            Some(fork) => {
                body::configure(&fork);
                body::set_markdown(&fork, md);
                let vv = self.doc.oplog_vv();
                if let Ok(bytes) = fork.export(ExportMode::updates(&vv)) {
                    let _ = self.doc.import(&bytes);
                }
            }
            None => body::set_markdown(&self.doc, md),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = fs::metadata(path).ok()?;
    Some(Stamp { len: m.len(), modified: m.modified().ok() })
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

/// Writes through a hidden temporary file, so neither a crash nor a folder
/// sync ever sees half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no parent folder"))?;
    fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.tmp"));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

/// Files a device wrote: not hidden, not a temporary file, not a cloud
/// placeholder.
fn visible(name: &str) -> bool {
    !name.starts_with('.') && !name.ends_with(".tmp") && !name.ends_with(".icloud")
}

pub struct World {
    root: PathBuf,
    manifest: Manifest,
    device: String,
    cache: PathBuf,
    mirror: PathBuf,
    layout: LoroDoc,
    notes: HashMap<String, Note>,
    /// Other devices' files as last read.
    stamps: HashMap<PathBuf, Stamp>,
    /// Mirror files (by rel) and the hash of what the world last wrote or
    /// took from each.
    synced: BTreeMap<String, u64>,
    layout_dirty: bool,
    dirty: HashSet<String>,
    synced_dirty: bool,
}

impl World {
    /// Makes an empty world at `root`.
    pub fn create(root: &Path, name: &str) -> io::Result<()> {
        if root.join(MANIFEST).exists() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "a world is already there"));
        }
        let manifest = Manifest { format: FORMAT, id: new_id(), name: name.to_owned() };
        fs::create_dir_all(root.join(LAYOUT_DIR))?;
        fs::create_dir_all(root.join(NOTES_DIR))?;
        fs::create_dir_all(root.join(INK_DIR))?;
        write_atomic(&root.join(MANIFEST), serde_json::to_string_pretty(&manifest)?.as_bytes())
    }

    /// Opens the world at `root` as `device`, with its mirror under
    /// `cache_base`, and brings the mirror up to date: notes changed there
    /// since the world last saw them go in first, then every note comes out.
    pub fn open(root: &Path, device: &str, cache_base: &Path) -> io::Result<World> {
        let text = fs::read_to_string(root.join(MANIFEST))?;
        let manifest: Manifest = serde_json::from_str(&text).map_err(io::Error::other)?;
        if manifest.format > FORMAT {
            return Err(io::Error::other(format!(
                "this world was made by a newer Tapestry (format {})",
                manifest.format
            )));
        }
        let cache = cache_base.join(&manifest.id);
        let mirror = cache.join("vault");
        fs::create_dir_all(&mirror)?;
        let synced = fs::read_to_string(cache.join("synced.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut world = World {
            root: root.to_path_buf(),
            manifest,
            device: device.to_owned(),
            cache,
            mirror,
            layout: LoroDoc::new(),
            notes: HashMap::new(),
            stamps: HashMap::new(),
            synced,
            layout_dirty: false,
            dirty: HashSet::new(),
            synced_dirty: false,
        };
        world.read_all(true);
        world.take_mirror_changes();
        world.materialize();
        world.sync_ink();
        world.save()?;
        Ok(world)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn mirror(&self) -> &Path {
        &self.mirror
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    // ---- reading the package ---------------------------------------------

    /// Imports every device file that changed since last read (all of them
    /// when `all`). Whether anything new came in.
    fn read_all(&mut self, all: bool) -> bool {
        let mut changed = false;
        let own = format!("{}.loro", self.device);
        let layout_dir = self.root.join(LAYOUT_DIR);
        for path in loro_files(&layout_dir) {
            let mine = path.file_name().is_some_and(|n| n == own.as_str());
            if mine && !all {
                continue;
            }
            if self.fresh(&path, mine)
                && let Ok(bytes) = fs::read(&path)
            {
                let before = self.layout.oplog_vv();
                let _ = self.layout.import(&bytes);
                changed |= self.layout.oplog_vv() != before;
            }
        }
        let Ok(dirs) = fs::read_dir(self.root.join(NOTES_DIR)) else {
            return changed;
        };
        for dir in dirs.flatten() {
            let id = dir.file_name().to_string_lossy().into_owned();
            if !visible(&id) {
                continue;
            }
            for path in loro_files(&dir.path()) {
                let mine = path.file_name().is_some_and(|n| n == own.as_str());
                if mine && !(all || !self.notes.contains_key(&id)) {
                    continue;
                }
                if self.fresh(&path, mine)
                    && let Ok(bytes) = fs::read(&path)
                {
                    let note = self.notes.entry(id.clone()).or_insert_with(new_note);
                    let before = note.doc.oplog_vv();
                    let _ = note.doc.import(&bytes);
                    changed |= note.doc.oplog_vv() != before;
                }
            }
        }
        changed
    }

    /// Whether `path` changed since it was last read (always, for our own).
    fn fresh(&mut self, path: &Path, mine: bool) -> bool {
        let Some(now) = stamp(path) else {
            return false;
        };
        if mine {
            return true;
        }
        self.stamps.insert(path.to_path_buf(), now) != Some(now)
    }

    fn notes_map(&self) -> LoroMap {
        self.layout.get_map("notes")
    }

    fn trash_map(&self) -> LoroMap {
        self.layout.get_map("trash")
    }

    fn entries(&self) -> BTreeMap<String, Entry> {
        let mut out = BTreeMap::new();
        let LoroValue::Map(map) = self.notes_map().get_deep_value() else {
            return out;
        };
        for (id, value) in map.iter() {
            let LoroValue::Map(fields) = value else { continue };
            let text = |k: &str| match fields.get(k) {
                Some(LoroValue::String(s)) => s.to_string(),
                _ => String::new(),
            };
            let num = |k: &str| match fields.get(k) {
                Some(LoroValue::Double(n)) => Some(*n),
                Some(LoroValue::I64(n)) => Some(*n as f64),
                _ => None,
            };
            let rel = text("rel");
            if rel.is_empty() {
                continue;
            }
            let mut place = [None; 7];
            for (slot, key) in place.iter_mut().zip(PLACE_KEYS) {
                *slot = num(key);
            }
            out.insert(id.to_string(), Entry { rel, fm: text("fm"), place });
        }
        out
    }

    /// Which mirror file shows which note: each note under its own name,
    /// a second note with the same name (made on two devices at once) under
    /// that name and a piece of its id.
    fn placement(&self) -> BTreeMap<String, String> {
        let mut taken = HashSet::new();
        let mut out = BTreeMap::new();
        for (id, entry) in self.entries() {
            let mut rel = entry.rel.clone();
            if !taken.insert(rel.to_lowercase()) {
                let stem = rel.strip_suffix(".md").unwrap_or(&rel).to_owned();
                rel = format!("{stem} ({}).md", &id[..id.len().min(6)]);
                taken.insert(rel.to_lowercase());
            }
            out.insert(rel, id);
        }
        out
    }

    /// Every note's mirror file.
    pub fn rels(&self) -> Vec<String> {
        self.placement().into_keys().collect()
    }

    fn id_of(&self, rel: &str) -> Option<String> {
        let want = rel.to_lowercase();
        self.placement().into_iter().find(|(r, _)| r.to_lowercase() == want).map(|(_, id)| id)
    }

    /// The note's whole file, as the mirror shows it.
    fn file_text(&mut self, id: &str, entry: &Entry) -> (String, String) {
        let note = self.notes.entry(id.to_owned()).or_insert_with(new_note);
        let body_md = body::markdown(&note.doc);
        let text = format!("{}{}", entry.fm, body_md);
        let text = frontmatter::splice_layout(&text, &entry.patch()).ok().flatten().unwrap_or(text);
        note.remember(&text, &body_md);
        (text, body_md)
    }

    // ---- taking changes from the mirror ----------------------------------

    /// The app changed the mirror file `rel` from `before` to `after`
    /// (`None`: absent). The change goes into the world as an edit of what
    /// the app read, so whatever another device changed meanwhile stays.
    /// When the merged note differs from `after`, the mirror file is
    /// rewritten and its new text returned.
    pub fn ingest(&mut self, rel: &str, before: Option<&str>, after: Option<&str>) -> Option<String> {
        let Some(after) = after else {
            if let Some(id) = self.id_of(rel) {
                let _ = self.notes_map().delete(&id);
                let _ = self.trash_map().insert(&id, rel);
                self.layout.commit();
                self.layout_dirty = true;
            }
            self.synced.remove(rel);
            self.synced_dirty = true;
            return None;
        };
        let id = self.id_of(rel).or_else(|| self.revive(rel)).unwrap_or_else(new_id);
        let entries = self.entries();
        let entry = entries.get(&id).cloned().unwrap_or_default();
        let bs = frontmatter::body_start(after);
        let (fm_after, body_after) = after.split_at(bs);
        // The body, as an edit of the version the app read.
        let note = self.notes.entry(id.clone()).or_insert_with(new_note);
        let base = before.and_then(|b| {
            let body_before = &b[frontmatter::body_start(b)..];
            note.version(Some(fnv1a64(b.as_bytes())), Some(fnv1a64(body_before.as_bytes())))
        });
        let had = note.doc.oplog_vv();
        note.write(body_after, base);
        if note.doc.oplog_vv() != had {
            self.dirty.insert(id.clone());
        }
        // The card: only what this change changed, key by key.
        let fields = self.notes_map().ensure_mergeable_map(&id).ok();
        if let Some(fields) = fields {
            let mut set = |k: &str, v: LoroValue| {
                let _ = fields.insert(k, v);
                self.layout_dirty = true;
            };
            if entry.rel != rel {
                set("rel", rel.into());
            }
            let (place_before, fm_before) = match before {
                Some(b) => (place_of(b), b[..frontmatter::body_start(b)].to_owned()),
                None => (entry.place, entry.fm.clone()),
            };
            let place_after = place_of(after);
            for (i, key) in PLACE_KEYS.iter().enumerate() {
                if place_after[i] != place_before[i] && place_after[i] != entry.place[i] {
                    set(key, place_after[i].map_or(LoroValue::Null, LoroValue::Double));
                }
            }
            // The frontmatter, unless only the place changed in it.
            let same = |a: &str, b: &str, place: &[Option<f64>; 7]| {
                let p = Entry { place: *place, ..Entry::default() }.patch();
                frontmatter::splice_layout(a, &p).ok().flatten().as_deref().unwrap_or(a) == b
            };
            if fm_after != fm_before && !same(&fm_before, fm_after, &place_after) && fm_after != entry.fm {
                set("fm", fm_after.into());
            }
        }
        self.layout.commit();
        let entry = self.entries().get(&id).cloned().unwrap_or_default();
        let (text, _) = self.file_text(&id, &entry);
        if let Some(note) = self.notes.get_mut(&id) {
            note.remember(after, body_after);
        }
        let shown = self.placement().into_iter().find(|(_, i)| *i == id).map(|(r, _)| r);
        self.synced.insert(rel.to_owned(), fnv1a64(after.as_bytes()));
        self.synced_dirty = true;
        if text != after && shown.as_deref() == Some(rel) {
            self.write_mirror(rel, &text);
            return Some(text);
        }
        None
    }

    /// The trashed note last called `rel`, back in the layout.
    fn revive(&mut self, rel: &str) -> Option<String> {
        let LoroValue::Map(trash) = self.trash_map().get_deep_value() else {
            return None;
        };
        let id = trash
            .iter()
            .find(|(_, v)| matches!(v, LoroValue::String(s) if s.as_str() == rel))
            .map(|(id, _)| id.to_string())?;
        let _ = self.trash_map().delete(&id);
        Some(id)
    }

    /// The editor saved `body` over the file whose hash was `base_hash`, and
    /// the mirror changed since. The body goes in as an edit of that file's
    /// version; the merged whole file comes back to be written.
    pub fn merge_body(&mut self, rel: &str, base_hash: u64, body_md: &str) -> Option<String> {
        let id = self.id_of(rel)?;
        let note = self.notes.get_mut(&id)?;
        let base = note.version(Some(base_hash), None)?;
        note.write(body_md, Some(base));
        self.dirty.insert(id.clone());
        let entry = self.entries().get(&id).cloned()?;
        Some(self.file_text(&id, &entry).0)
    }

    /// Mirror notes the world hasn't seen as they are now (changed while
    /// the app was closed, or by another program) go in.
    fn take_mirror_changes(&mut self) {
        let mut found = Vec::new();
        collect_notes(&self.mirror, &self.mirror, &mut found);
        let present: HashSet<String> = found.iter().cloned().collect();
        for rel in found {
            let Ok(text) = fs::read_to_string(self.mirror.join(&rel)) else { continue };
            if self.synced.get(&rel) != Some(&fnv1a64(text.as_bytes())) {
                self.ingest(&rel, None, Some(&text));
            }
        }
        let gone: Vec<String> = self.synced.keys().filter(|r| !present.contains(*r)).cloned().collect();
        for rel in gone {
            self.ingest(&rel, None, None);
        }
    }

    // ---- writing the mirror ----------------------------------------------

    fn write_mirror(&mut self, rel: &str, text: &str) {
        if write_atomic(&self.mirror.join(rel), text.as_bytes()).is_ok() {
            self.synced.insert(rel.to_owned(), fnv1a64(text.as_bytes()));
            self.synced_dirty = true;
        }
    }

    /// Every note out to the mirror where it differs; notes gone from the
    /// world leave it. A mirror file changed since the world last saw it is
    /// taken in first. The files written or removed.
    fn materialize(&mut self) -> Vec<String> {
        let mut changed = Vec::new();
        let placement = self.placement();
        let entries = self.entries();
        for (rel, id) in &placement {
            let Some(entry) = entries.get(id) else { continue };
            let path = self.mirror.join(rel);
            let current = fs::read_to_string(&path).ok();
            if let Some(cur) = &current
                && self.synced.get(rel) != Some(&fnv1a64(cur.as_bytes()))
            {
                self.ingest(rel, None, Some(cur));
            }
            let entry = self.entries().get(id).cloned().unwrap_or_else(|| entry.clone());
            let (text, _) = self.file_text(id, &entry);
            if current.as_deref() != Some(text.as_str()) {
                self.write_mirror(rel, &text);
                changed.push(rel.clone());
            }
        }
        let gone: Vec<String> = self.synced.keys().filter(|r| !placement.contains_key(*r)).cloned().collect();
        for rel in gone {
            let path = self.mirror.join(&rel);
            let unchanged = fs::read(&path).is_ok_and(|b| self.synced.get(&rel) == Some(&fnv1a64(&b)));
            if unchanged {
                let _ = fs::remove_file(&path);
                changed.push(rel.clone());
            }
            self.synced.remove(&rel);
            self.synced_dirty = true;
        }
        changed
    }

    /// Takes in what other devices saved since the last poll and writes it
    /// to the mirror. The mirror files that changed.
    pub fn poll(&mut self) -> Vec<String> {
        let mut changed = if self.read_all(false) { self.materialize() } else { Vec::new() };
        changed.extend(self.sync_ink());
        changed
    }

    // ---- drawings --------------------------------------------------------

    /// Drawings both ways: the mirror's newer than this device's copy go
    /// out; the newest copy of any device, when newer than the mirror's (or
    /// the mirror has none), comes in. Returns the
    /// mirror ink files that changed (as paths under the mirror).
    pub fn sync_ink(&mut self) -> Vec<String> {
        let mirror_ink = self.mirror.join(MIRROR_INK);
        let package_ink = self.root.join(INK_DIR);
        let own = format!("{}.json", self.device);
        let mut out = Vec::new();
        let mut files = Vec::new();
        collect_files(&mirror_ink, &mirror_ink, &mut files);
        for p in files {
            let from = mirror_ink.join(&p);
            let to = package_ink.join(&p).join(&own);
            if modified(&to) < modified(&from) {
                copy_if_different(&from, &to);
            }
        }
        let mut drawings = Vec::new();
        collect_ink_dirs(&package_ink, &package_ink, &mut drawings);
        for p in drawings {
            let dir = package_ink.join(&p);
            let newest = fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    visible(&n) && n.ends_with(".json")
                })
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .max_by_key(|(t, _)| *t);
            let Some((when, from)) = newest else { continue };
            let to = mirror_ink.join(&p);
            if modified(&to).is_none_or(|m| m < when) && copy_if_different(&from, &to) {
                out.push(format!("{MIRROR_INK}/{p}"));
            }
        }
        out
    }

    // ---- saving ----------------------------------------------------------

    /// Writes this device's files for whatever changed.
    pub fn save(&mut self) -> io::Result<()> {
        let own = format!("{}.loro", self.device);
        if self.layout_dirty {
            let bytes = self.layout.export(ExportMode::Snapshot).map_err(io::Error::other)?;
            write_atomic(&self.root.join(LAYOUT_DIR).join(&own), &bytes)?;
            self.layout_dirty = false;
        }
        for id in std::mem::take(&mut self.dirty) {
            if let Some(note) = self.notes.get(&id) {
                let bytes = note.doc.export(ExportMode::Snapshot).map_err(io::Error::other)?;
                write_atomic(&self.root.join(NOTES_DIR).join(&id).join(&own), &bytes)?;
            }
        }
        if self.synced_dirty {
            write_atomic(&self.cache.join("synced.json"), serde_json::to_string(&self.synced)?.as_bytes())?;
            self.synced_dirty = false;
        }
        Ok(())
    }

    /// Makes a world at `root` from the vault folder `vault`: every note,
    /// and every drawing. The vault is only read.
    pub fn import_vault(vault: &Path, root: &Path, name: &str, device: &str, cache_base: &Path) -> io::Result<World> {
        World::create(root, name)?;
        let mut world = World::open(root, device, cache_base)?;
        let mut found = Vec::new();
        collect_notes(vault, vault, &mut found);
        for rel in found {
            if let Ok(text) = fs::read_to_string(vault.join(&rel)) {
                world.ingest(&rel, None, Some(&text));
            }
        }
        let ink = vault.join(MIRROR_INK);
        let mut files = Vec::new();
        collect_files(&ink, &ink, &mut files);
        let own = format!("{device}.json");
        for p in files {
            let to = root.join(INK_DIR).join(&p).join(&own);
            if let Ok(bytes) = fs::read(ink.join(&p)) {
                write_atomic(&to, &bytes)?;
            }
        }
        world.save()?;
        world.materialize();
        world.sync_ink();
        world.save()?;
        Ok(world)
    }
}

fn new_note() -> Note {
    Note { doc: body::new_doc(), versions: VecDeque::new() }
}

fn loro_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            visible(&name) && name.ends_with(".loro")
        })
        .collect();
    out.sort();
    out
}

/// Notes (`.md`) under `dir`, as rels from `base`; hidden folders skipped.
fn collect_notes(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !visible(&name) || tapestry_vault::scan::SKIP.contains(&name.as_str()) {
            continue;
        }
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            collect_notes(base, &e.path(), out);
        } else if kind.is_file() && tapestry_vault::scan::is_note_name(&name)
            && let Ok(rel) = e.path().strip_prefix(base)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Every visible `.json` file under `dir`, as paths from `base`.
fn collect_files(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !visible(&name) {
            continue;
        }
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            collect_files(base, &e.path(), out);
        } else if name.ends_with(".json")
            && let Ok(rel) = e.path().strip_prefix(base)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// The package's drawing folders (named like the mirror's ink files).
fn collect_ink_dirs(base: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !visible(&name) || !e.file_type().is_ok_and(|k| k.is_dir()) {
            continue;
        }
        if name.ends_with(".json") {
            if let Ok(rel) = e.path().strip_prefix(base) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        } else {
            collect_ink_dirs(base, &e.path(), out);
        }
    }
}

/// Copies `from` over `to` unless they already hold the same bytes.
/// Whether it copied.
fn copy_if_different(from: &Path, to: &Path) -> bool {
    let Ok(bytes) = fs::read(from) else { return false };
    if fs::read(to).is_ok_and(|b| b == bytes) {
        return false;
    }
    write_atomic(to, &bytes).is_ok()
}
