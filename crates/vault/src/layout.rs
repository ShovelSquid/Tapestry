//! Stable layout math shared by the vault index and canvas.
//!
//! Coordinates are folder-local. Every folder has one [`Frame`] to the root,
//! `root = (x, y) + scale * local`, computed in f64 by [`folder_frames`]:
//! `world-x`/`world-y` in `Folder/Folder.md` are the folder's origin in its
//! parent's local units and `world-scale` is its scale relative to the parent.
//! A folder without them gets a place from a stable FNV-1a hash of its path.

use std::collections::{BTreeMap, BTreeSet};

pub const CARD_W: f64 = 230.0;
pub const CARD_H: f64 = 150.0;
pub const GAP: f64 = 30.0;
pub const MAX_RING: i64 = 512;

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}

pub fn normalize_rel(rel: &str) -> String {
    let mut s = rel.replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_owned();
    }
    while let Some(rest) = s.strip_prefix('/') {
        s = rest.to_owned();
    }
    let mut parts = Vec::new();
    for part in s.split('/') {
        if !part.is_empty() {
            parts.push(part);
        }
    }
    parts.join("/")
}

pub fn stable_point(rel: &str, salt: u64) -> (f64, f64) {
    let mut bytes = normalize_rel(rel).into_bytes();
    bytes.extend_from_slice(&salt.to_le_bytes());
    let hash = fnv1a64(&bytes);
    let scale = 1.0 / 4_294_967_296.0;
    ((hash >> 32) as f64 * scale, (hash as u32) as f64 * scale)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}

/// Find the nearest free grid cell, with deterministic ring and tie ordering.
pub fn place_free(occupied: &[Rect], size: (f64, f64), anchor: (f64, f64), gap: f64) -> Rect {
    let (w, h) = size;
    let step_x = w + gap;
    let step_y = h + gap;
    for ring in 0..=MAX_RING {
        let mut cells = Vec::new();
        for i in -ring..=ring {
            for j in -ring..=ring {
                if i.abs().max(j.abs()) == ring {
                    cells.push((i, j));
                }
            }
        }
        cells.sort_by_key(|(i, j)| (i * i + j * j, -*i, *j));
        for (i, j) in cells {
            let candidate = Rect {
                x: anchor.0 + i as f64 * step_x,
                y: anchor.1 + j as f64 * step_y,
                w,
                h,
            };
            if occupied.iter().all(|r| !candidate.intersects(r)) {
                return candidate;
            }
        }
    }
    Rect {
        x: anchor.0,
        y: anchor.1,
        w,
        h,
    }
}

/// One folder's local space mapped to the root: `root = (x, y) + scale * local`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

impl Frame {
    /// The vault root's own frame.
    pub const ROOT: Frame = Frame { x: 0.0, y: 0.0, scale: 1.0 };

    /// A point in this folder's local units, in root units.
    pub fn to_root(&self, local: (f64, f64)) -> (f64, f64) {
        (self.x + self.scale * local.0, self.y + self.scale * local.1)
    }

    /// A point in root units, in this folder's local units.
    pub fn from_root(&self, root: (f64, f64)) -> (f64, f64) {
        ((root.0 - self.x) / self.scale, (root.1 - self.y) / self.scale)
    }
}

/// Top-level folders sit on a `REGION_LATTICE` × `REGION_LATTICE` grid of
/// `REGION_CELL`-unit cells centred on the root origin.
pub const REGION_LATTICE: i64 = 16;
pub const REGION_CELL: f64 = 6000.0;
pub const REGION_SALT: u64 = 0x5245_4749_4f4e;
/// The default scale of a subfolder relative to its parent.
pub const SUB_SCALE: f64 = 0.25;
/// Subfolder slots: `SLOT_COLUMNS` × `SLOT_ROWS` cells of `SLOT_CELL` parent
/// units, starting `SLOT_BAND` below the parent's origin, clear of the
/// computed-card spiral that `place_free` grows around (0, 0).
pub const SLOT_BAND: f64 = 2000.0;
pub const SLOT_CELL: f64 = 1200.0;
pub const SLOT_COLUMNS: i64 = 8;
pub const SLOT_ROWS: i64 = 4;
pub const SLOT_SALT: u64 = 0x534c_4f54;
/// Bounds for one level's stored `world-scale`.
pub const MIN_LEVEL_SCALE: f64 = 0.01;
pub const MAX_LEVEL_SCALE: f64 = 4.0;
/// Hash attempts per folder before the deterministic fallback walk.
pub const MAX_SALT_TRIES: u64 = 64;

/// Normalized, deduplicated, sorted paths.
fn sorted_paths(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| normalize_rel(p)).collect()
}

/// Maps a [0, 1) coordinate to one of `cells` integer cells starting at `low`.
fn cell(u: f64, low: i64, cells: i64) -> i64 {
    low + ((u * cells as f64) as i64).clamp(0, cells - 1)
}

/// Each top-level folder's local origin in root units, from a stable hash of
/// its normalized path and the set of top-level paths (never card positions).
///
/// Paths are processed in sorted order; a folder takes the first lattice cell
/// its salted hash lands on that is neither the centre cell (kept for root
/// notes) nor already taken. After `MAX_SALT_TRIES` it takes the first free
/// cell in ring order around the origin, which may lie outside the lattice.
pub fn folder_regions(top_level: &[&str]) -> BTreeMap<String, (f64, f64)> {
    let half = REGION_LATTICE / 2;
    let mut taken: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut out = BTreeMap::new();
    for rel in sorted_paths(top_level) {
        let mut found = None;
        for salt in 0..MAX_SALT_TRIES {
            let (u, v) = stable_point(&rel, REGION_SALT.wrapping_add(salt));
            let c = (cell(u, -half, REGION_LATTICE), cell(v, -half, REGION_LATTICE));
            if c != (0, 0) && !taken.contains(&c) {
                found = Some(c);
                break;
            }
        }
        // Ring `r` holds 8r cells, so a free one exists by ring taken.len() + 1.
        let c = found.unwrap_or_else(|| {
            (1..=taken.len() as i64 + 1)
                .flat_map(ring_cells)
                .find(|c| !taken.contains(c))
                .expect("a ring past the taken count has a free cell")
        });
        taken.insert(c);
        out.insert(rel, (c.0 as f64 * REGION_CELL, c.1 as f64 * REGION_CELL));
    }
    out
}

/// The cells at Chebyshev distance `ring` from the origin, in a fixed order.
fn ring_cells(ring: i64) -> Vec<(i64, i64)> {
    let mut cells = Vec::new();
    for i in -ring..=ring {
        for j in -ring..=ring {
            if i.abs().max(j.abs()) == ring {
                cells.push((i, j));
            }
        }
    }
    cells.sort_by_key(|(i, j)| (i * i + j * j, *j, *i));
    cells
}

/// Each subfolder's local origin in its parent's local units, from a stable
/// hash of its path and its siblings' paths only. Cards never move a slot.
///
/// The same sorted, rehash-on-collision scheme as [`folder_regions`] over
/// `SLOT_COLUMNS` × `SLOT_ROWS` cells; after `MAX_SALT_TRIES` the folder takes
/// the next free cell row by row, continuing below the band.
pub fn subfolder_slots(children: &[&str]) -> BTreeMap<String, (f64, f64)> {
    let half = SLOT_COLUMNS / 2;
    let mut taken: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut out = BTreeMap::new();
    for rel in sorted_paths(children) {
        let mut found = None;
        for salt in 0..MAX_SALT_TRIES {
            let (u, v) = stable_point(&rel, SLOT_SALT.wrapping_add(salt));
            let c = (cell(u, -half, SLOT_COLUMNS), cell(v, 0, SLOT_ROWS));
            if !taken.contains(&c) {
                found = Some(c);
                break;
            }
        }
        // Rows hold SLOT_COLUMNS cells each, so a free one exists within
        // taken.len() / SLOT_COLUMNS + 1 rows.
        let c = found.unwrap_or_else(|| {
            (0..=taken.len() as i64 / SLOT_COLUMNS + 1)
                .flat_map(|j| (-half..half).map(move |i| (i, j)))
                .find(|c| !taken.contains(c))
                .expect("a row past the taken count has a free cell")
        });
        taken.insert(c);
        out.insert(rel, (c.0 as f64 * SLOT_CELL, SLOT_BAND + c.1 as f64 * SLOT_CELL));
    }
    out
}

/// The parent folder of a normalized path (`""` for top-level folders).
fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(p, _)| p)
}

/// A folder's stored `world-x`/`world-y` and `world-scale`, each optional.
type StoredWorld = (Option<(f64, f64)>, Option<f64>);

/// Every folder's frame to the root, from `(rel, world_xy, world_scale)`.
///
/// The root `""` is always [`Frame::ROOT`]. A top-level folder sits at its
/// `world_xy`, else its [`folder_regions`] value, at level scale `world_scale`
/// or 1. A subfolder of `P` sits at `P.to_root(world_xy or its slot)` at scale
/// `P.scale * (world_scale or SUB_SCALE)`. A folder whose parent is absent
/// hangs from its nearest present ancestor (from the root as a top-level
/// folder when there is none).
pub fn folder_frames<'a>(
    folders: impl IntoIterator<Item = (&'a str, Option<(f64, f64)>, Option<f64>)>,
) -> BTreeMap<String, Frame> {
    let mut stored: BTreeMap<String, StoredWorld> = BTreeMap::new();
    for (rel, xy, scale) in folders {
        let rel = normalize_rel(rel);
        if rel.is_empty() {
            continue;
        }
        let xy = xy.filter(|(x, y)| x.is_finite() && y.is_finite());
        let scale = scale.filter(|s| s.is_finite());
        stored.insert(rel, (xy, scale));
    }
    // The nearest present ancestor of each folder.
    let mut parent: BTreeMap<String, String> = BTreeMap::new();
    for rel in stored.keys() {
        let mut p = parent_of(rel);
        while !p.is_empty() && !stored.contains_key(p) {
            p = parent_of(p);
        }
        parent.insert(rel.clone(), p.to_owned());
    }
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (rel, p) in &parent {
        children.entry(p.as_str()).or_default().push(rel.as_str());
    }
    let mut places: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for (p, kids) in &children {
        if p.is_empty() {
            places.extend(folder_regions(kids));
        } else {
            places.extend(subfolder_slots(kids));
        }
    }

    let mut order: Vec<&String> = stored.keys().collect();
    order.sort_by_key(|rel| (rel.matches('/').count(), rel.as_str()));
    let mut out = BTreeMap::new();
    out.insert(String::new(), Frame::ROOT);
    for rel in order {
        let (xy, scale) = stored[rel];
        let p = &parent[rel];
        let base = out[p.as_str()];
        let local = xy.unwrap_or(places[rel.as_str()]);
        let level = if p.is_empty() {
            scale.unwrap_or(1.0)
        } else {
            scale.unwrap_or(SUB_SCALE)
        };
        let (x, y) = base.to_root(local);
        out.insert(rel.clone(), Frame { x, y, scale: base.scale * level });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_and_normalization_are_stable() {
        assert_eq!(fnv1a64(b""), 0xcbf29ce484222325);
        assert_eq!(fnv1a64(b"a"), 0xaf63dc4c8601ec8c);
        assert_eq!(normalize_rel("./Topic/"), "Topic");
        assert_eq!(normalize_rel("Topic//"), "Topic");
        assert_eq!(normalize_rel("/Topic"), "Topic");
        assert_eq!(normalize_rel("Topic\\"), "Topic");
        assert_eq!(
            place_free(&[], (230.0, 150.0), (0.0, 0.0), 30.0),
            Rect {
                x: 0.0,
                y: 0.0,
                w: 230.0,
                h: 150.0
            }
        );
        assert_eq!(
            place_free(
                &[Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 230.0,
                    h: 150.0
                }],
                (230.0, 150.0),
                (0.0, 0.0),
                30.0
            ),
            Rect {
                x: 260.0,
                y: 0.0,
                w: 230.0,
                h: 150.0
            }
        );
        let point = stable_point("Topic", 0);
        assert_eq!(point, (0.5465028097387403, 0.16080470476299524));
        assert_eq!(stable_point("./Topic/", 0), point);
        let mut occupied = Vec::new();
        for _ in 0..50 {
            let next = place_free(&occupied, (CARD_W, CARD_H), (0.0, 0.0), GAP);
            assert!(occupied.iter().all(|rect: &Rect| !rect.intersects(&next)));
            occupied.push(next);
        }
    }
}
