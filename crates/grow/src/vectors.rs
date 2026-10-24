//! Growing structure from seeds: a port of spike 015's `gen.mjs`.
//!
//! Every arithmetic expression keeps the spike's operation order, because a
//! reordered sum rounds differently and the golden hashes would move. Rust
//! never fuses `a * b + c` into an FMA on its own, so plain `f64` matches V8.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub type V3 = [f64; 3];

// --- deterministic randomness ----------------------------------------------

/// FNV-1a over the id with a splitmix-style finaliser (`hash32` in the spike).
fn hash32(id: &str, salt: u32) -> u32 {
    let mut h = 0x811c_9dc5u32 ^ salt;
    // The spike hashes UTF-16 code units; ids are ASCII paths, so bytes agree.
    for b in id.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

/// A uniform in [0, 1), exactly representable (u32 / 2^32).
fn rand(id: &str, salt: u32) -> f64 {
    hash32(id, salt) as f64 / 4294967296.0
}

// --- vector maths (exact-rounding operations only) -------------------------

pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit_or(a: V3, fallback: V3) -> V3 {
    let l = length(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { fallback }
}
fn unit(a: V3) -> V3 {
    unit_or(a, [0.0, 1.0, 0.0])
}

// `Math.min(1, Math.max(0, x))`: `clamp` also passes NaN through, as JS does.
fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

// --- the description ------------------------------------------------------

/// What an object is, before expansion: 3-10 seeds, a few knots, some rules.
/// The JSON shape is the spike's, so its presets read unchanged.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Description {
    pub seeds: Vec<SeedSpec>,
    #[serde(default)]
    pub knots: Vec<Knot>,
    #[serde(default)]
    pub attractors: Vec<Attractor>,
    #[serde(default)]
    pub rules: RuleOverrides,
    /// The order key reads a path in bijective base `fanout`: children and
    /// seeds must each number fewer than it. 16 keeps every spike 015 hash;
    /// drawn descriptions (spike 018) pass more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fanout: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeedSpec {
    pub id: String,
    pub start: V3,
    pub dir: V3,
    pub len: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// `false` makes an anchor: it takes part in the forces, so growth avoids
    /// or seeks it, but it never branches. A ground, a wall, a skeleton.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<bool>,
    /// The pen stroke this seed was fitted from, if it was drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KnotKind {
    Attract,
    Repel,
    Align,
}

/// A relationship between two seeds: every vector grown from `from` is
/// pulled toward, pushed from, or turned along seed `to`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Knot {
    pub from: String,
    pub to: String,
    #[serde(rename = "type")]
    pub kind: KnotKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attractor {
    pub p: V3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
}

/// The grammar. `Rules::default()` is the spike's `DEFAULT_RULES`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    pub version: String,
    /// Children per vector, per level (the last child continues the parent).
    pub branching: Vec<u32>,
    pub len_ratio: f64,
    pub radius_ratio: f64,
    /// Slope of a side branch away from its parent.
    pub spread: f64,
    /// How much of the parent's bend carries into the child.
    pub curvature: f64,
    /// Knots of type attract, and attractor fields.
    pub attract: f64,
    /// Away from frozen geometry and siblings.
    pub repel: f64,
    /// Toward the mean direction of frozen neighbours.
    pub align: f64,
    /// A constant field (light, gravity).
    pub tropism: V3,
    /// Repulsion radius, as a multiple of the child's length.
    pub reach: f64,
    /// Relaxation passes per level.
    pub steps: u32,
    pub step: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            version: "gv-rules@1".into(),
            branching: vec![3, 3, 3, 3, 2, 2],
            len_ratio: 0.62,
            radius_ratio: 0.62,
            spread: 0.9,
            curvature: 0.35,
            attract: 0.25,
            repel: 0.8,
            align: 0.15,
            tropism: [0.0, 0.12, 0.0],
            reach: 0.9,
            steps: 6,
            step: 0.35,
        }
    }
}

/// The rules a description overrides; anything left out is the default.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branching: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub len_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spread: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curvature: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attract: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repel: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tropism: Option<V3>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
}

impl RuleOverrides {
    pub fn resolve(&self) -> Rules {
        let d = Rules::default();
        Rules {
            version: self.version.clone().unwrap_or(d.version),
            branching: self.branching.clone().unwrap_or(d.branching),
            len_ratio: self.len_ratio.unwrap_or(d.len_ratio),
            radius_ratio: self.radius_ratio.unwrap_or(d.radius_ratio),
            spread: self.spread.unwrap_or(d.spread),
            curvature: self.curvature.unwrap_or(d.curvature),
            attract: self.attract.unwrap_or(d.attract),
            repel: self.repel.unwrap_or(d.repel),
            align: self.align.unwrap_or(d.align),
            tropism: self.tropism.unwrap_or(d.tropism),
            reach: self.reach.unwrap_or(d.reach),
            steps: self.steps.unwrap_or(d.steps),
            step: self.step.unwrap_or(d.step),
        }
    }
}

impl Rules {
    fn child_count(&self, level: u32) -> u32 {
        let b = &self.branching;
        if b.is_empty() { 0 } else { b[(level as usize).min(b.len() - 1)] }
    }
}

// --- grown vectors ------------------------------------------------------------

/// One grown segment: a seed (level 0) or a branch of one.
#[derive(Clone, Debug, PartialEq)]
pub struct Vector {
    /// The structural path from the seed, e.g. `trunk.2.0.1`.
    pub id: String,
    pub level: u32,
    pub parent: Option<String>,
    /// The id of the seed this vector grew from.
    pub seed: String,
    pub kind: String,
    pub start: V3,
    pub dir: V3,
    pub len: f64,
    pub radius: f64,
    /// A global key, the same in whole and regional expansions: the path read
    /// in bijective base `fanout`. Force sums run in this order. 128 bits,
    /// so a drawing's fanout can be large enough for any number of seeds.
    pub order: u128,
    pub grows: bool,
}

impl Vector {
    pub fn end(&self) -> V3 {
        add(self.start, mul(self.dir, self.len))
    }

    /// The nearest point to `p` on this segment.
    pub fn nearest(&self, p: V3) -> V3 {
        let t = clamp01(dot(sub(p, self.start), self.dir) / self.len);
        add(self.start, mul(self.dir, self.len * t))
    }
}

/// Every vector, level by level, and the rules that grew them.
#[derive(Clone, Debug)]
pub struct Growth {
    pub levels: Vec<Vec<Vector>>,
    pub rules: Rules,
}

impl Growth {
    pub fn all(&self) -> impl Iterator<Item = &Vector> {
        self.levels.iter().flatten()
    }
}

// --- spatial index over frozen vectors -----------------------------------------

/// Where frozen vectors live: indices into the arena of everything grown.
enum Frozen {
    /// The reference: every frozen vector, no pruning. What any grid has to
    /// agree with.
    Everything(Vec<usize>),
    /// One grid per level, each with cells sized to that level's longest
    /// vector. A single grid sized for the seeds turned deep levels into
    /// crowded cells (spike 015).
    Levels(Vec<Option<Grid>>),
}

struct Grid {
    cell: f64,
    // A tuple key can't merge neighbouring cells the way the spike's rounded
    // float key once did (it counted forces twice).
    cells: HashMap<(i64, i64, i64), Vec<usize>>,
}

impl Grid {
    fn coord(&self, p: V3) -> (i64, i64, i64) {
        (
            (p[0] / self.cell).floor() as i64,
            (p[1] / self.cell).floor() as i64,
            (p[2] / self.cell).floor() as i64,
        )
    }

    fn insert(&mut self, i: usize, v: &Vector) {
        let m = mul(add(v.start, v.end()), 0.5);
        self.cells.entry(self.coord(m)).or_default().push(i);
    }

    /// Everything whose midpoint lies in a cell within `radius`. The caller
    /// sorts by order key, so a force sum always adds up the same way.
    fn near(&self, p: V3, radius: f64, out: &mut Vec<usize>) {
        let c = self.coord(p);
        let r = (radius / self.cell).ceil() as i64;
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    if let Some(list) = self.cells.get(&(c.0 + dx, c.1 + dy, c.2 + dz)) {
                        out.extend_from_slice(list);
                    }
                }
            }
        }
    }
}

impl Frozen {
    fn insert(&mut self, i: usize, v: &Vector, cell: f64) {
        match self {
            Frozen::Everything(all) => all.push(i),
            Frozen::Levels(grids) => {
                let l = v.level as usize;
                if grids.len() <= l {
                    grids.resize_with(l + 1, || None);
                }
                grids[l]
                    .get_or_insert_with(|| Grid { cell, cells: HashMap::new() })
                    .insert(i, v);
            }
        }
    }

    // A segment of level l is within `radius` of p only if its midpoint is
    // within radius + half its length.
    fn near(&self, p: V3, radius: f64) -> Vec<usize> {
        match self {
            Frozen::Everything(all) => all.clone(),
            Frozen::Levels(grids) => {
                let mut out = Vec::new();
                for g in grids.iter().flatten() {
                    g.near(p, radius + g.cell * 0.5, &mut out);
                }
                out
            }
        }
    }
}

// --- growing ------------------------------------------------------------------

struct Prepared<'a> {
    desc: &'a Description,
    rules: Rules,
    fanout: u64,
    seeds: Vec<Vector>,
}

fn prepare(desc: &Description) -> Result<Prepared<'_>, String> {
    let rules = desc.rules.resolve();
    let fanout = desc.fanout.unwrap_or(16);
    if desc.seeds.len() as u64 > fanout {
        return Err(format!("at most {fanout} seeds"));
    }
    if rules.branching.iter().any(|&b| b as u64 >= fanout) {
        return Err(format!("a vector can have at most {} children", fanout - 1));
    }
    let mut seeds = Vec::with_capacity(desc.seeds.len());
    for (i, s) in desc.seeds.iter().enumerate() {
        if desc.seeds[..i].iter().any(|o| o.id == s.id) {
            return Err(format!("seed id {:?} is used twice", s.id));
        }
        seeds.push(Vector {
            id: s.id.clone(),
            level: 0,
            parent: None,
            seed: s.id.clone(),
            kind: s.kind.clone().unwrap_or_else(|| "stem".into()),
            start: s.start,
            dir: unit(s.dir),
            len: s.len,
            radius: s.radius.unwrap_or(0.12),
            order: i as u128,
            grows: s.grow != Some(false),
        });
    }
    for k in &desc.knots {
        if !seeds.iter().any(|s| s.id == k.to) {
            return Err(format!("knot from {:?} names no seed {:?}", k.from, k.to));
        }
    }
    Ok(Prepared { desc, rules, fanout, seeds })
}

/// A direction perpendicular to `d`, picked by the id's hash.
fn perpendicular(d: V3, id: &str) -> V3 {
    let r = [rand(id, 11) - 0.5, rand(id, 12) - 0.5, rand(id, 13) - 0.5];
    let p = sub(r, mul(d, dot(r, d)));
    let fallback = if d[0].abs() < 0.9 {
        unit(sub([1.0, 0.0, 0.0], mul(d, d[0])))
    } else {
        unit(sub([0.0, 0.0, 1.0], mul(d, d[2])))
    };
    unit_or(p, fallback)
}

/// The children of `v`, bent by the knot field and the frozen geometry around
/// them. Pure: depends on `v`, its parent, the knots, the rules and `frozen`.
fn grow(
    v: &Vector,
    parent: Option<&Vector>,
    arena: &[Vector],
    frozen: &Frozen,
    p: &Prepared,
    order: u128,
) -> Vec<Vector> {
    let rules = &p.rules;
    let n = if v.grows { rules.child_count(v.level) } else { 0 };
    let mut kids = Vec::with_capacity(n as usize);
    for i in 0..n {
        let id = format!("{}.{i}", v.id);
        let continuing = i == n - 1;
        let t = if continuing { 1.0 } else { 0.35 + 0.6 * ((i as f64 + rand(&id, 1)) / n as f64) };
        let start = add(v.start, mul(v.dir, v.len * t));
        let slope = (if continuing { 0.25 } else { 1.0 }) * rules.spread * (0.6 + 0.8 * rand(&id, 2));
        let mut dir = unit(add(v.dir, mul(perpendicular(v.dir, &id), slope)));
        if let Some(pv) = parent {
            dir = unit(add(dir, mul(sub(v.dir, pv.dir), rules.curvature)));
        }
        let len = v.len * rules.len_ratio * (0.8 + 0.4 * rand(&id, 3));
        kids.push(Vector {
            id,
            level: v.level + 1,
            parent: Some(v.id.clone()),
            seed: v.seed.clone(),
            kind: v.kind.clone(),
            start,
            dir,
            len,
            radius: v.radius * rules.radius_ratio,
            order: order + i as u128,
            grows: true,
        });
    }

    // Neighbours once per child, not once per relaxation step: the child's end
    // stays within one length of its start however it turns, so everything
    // within reach of any end it takes is within reach + length of the start.
    let candidates: Vec<Vec<&Vector>> = kids
        .iter()
        .map(|c| {
            let mut near: Vec<&Vector> = frozen
                .near(c.start, rules.reach * c.len + c.len)
                .into_iter()
                .map(|i| &arena[i])
                .filter(|o| o.id != v.id)
                .collect();
            near.sort_by_key(|o| o.order);
            near
        })
        .collect();
    let knots: Vec<&Knot> = p.desc.knots.iter().filter(|k| k.from == v.seed).collect();
    let seed_by_id = |id: &str| p.seeds.iter().find(|s| s.id == id).expect("checked in prepare");

    for _ in 0..rules.steps {
        // Jacobi: every child's force is computed from the same state, so the
        // result doesn't depend on the order children are visited.
        let forces: Vec<V3> = kids
            .iter()
            .enumerate()
            .map(|(ci, c)| {
                let e = c.end();
                let r = rules.reach * c.len;
                let mut f = [0.0; 3];
                let mut align_sum = [0.0; 3];
                for o in &candidates[ci] {
                    let d = sub(e, o.nearest(e));
                    let dist = length(d);
                    if dist < r && dist > 1e-9 {
                        f = add(f, mul(d, (rules.repel * (1.0 - dist / r)) / dist));
                        align_sum = add(align_sum, o.dir);
                    }
                }
                for (si, sib) in kids.iter().enumerate() {
                    if si == ci {
                        continue;
                    }
                    let d = sub(e, sib.end());
                    let dist = length(d);
                    if dist < r && dist > 1e-9 {
                        f = add(f, mul(d, (rules.repel * 0.5 * (1.0 - dist / r)) / dist));
                    }
                }
                if length(align_sum) > 1e-9 {
                    f = add(f, mul(unit(align_sum), rules.align));
                }
                for k in &knots {
                    let target = seed_by_id(&k.to);
                    let w = k.w.unwrap_or(1.0);
                    if k.kind == KnotKind::Align {
                        f = add(f, mul(target.dir, rules.align * w));
                        continue;
                    }
                    let toward = unit_or(sub(target.nearest(e), e), [0.0; 3]);
                    let sign = if k.kind == KnotKind::Repel { -1.0 } else { 1.0 };
                    f = add(f, mul(toward, sign * rules.attract * w));
                }
                for a in &p.desc.attractors {
                    f = add(f, mul(unit_or(sub(a.p, e), [0.0; 3]), rules.attract * a.w.unwrap_or(1.0)));
                }
                add(f, rules.tropism)
            })
            .collect();
        for (c, force) in kids.iter_mut().zip(forces) {
            c.dir = unit_or(add(c.dir, mul(force, rules.step)), c.dir);
        }
    }
    kids
}

/// Grows the whole object to `max_level`.
pub fn expand(desc: &Description, max_level: u32) -> Result<Growth, String> {
    expand_where(desc, max_level, |_, _| true, Options::default())
}

/// How `expand_where` visits and indexes; both exist to check the result
/// doesn't depend on them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Visit each level's parents backwards.
    pub reverse: bool,
    /// Test every frozen vector instead of using the grids.
    pub brute: bool,
}

/// Grows only where `wanted(v, level)` says a parent's children are needed.
/// With `|_, _| true` it is the whole expansion.
pub fn expand_where(
    desc: &Description,
    max_level: u32,
    wanted: impl Fn(&Vector, u32) -> bool,
    opts: Options,
) -> Result<Growth, String> {
    let p = prepare(desc)?;
    let mut arena: Vec<Vector> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut frozen = if opts.brute { Frozen::Everything(Vec::new()) } else { Frozen::Levels(Vec::new()) };
    let cell_at = |level: u32| max_len(&p, level);

    let mut levels: Vec<Vec<usize>> = vec![Vec::new()];
    for s in &p.seeds {
        let i = arena.len();
        arena.push(s.clone());
        by_id.insert(s.id.clone(), i);
        frozen.insert(i, &arena[i], cell_at(0));
        levels[0].push(i);
    }

    for level in 0..max_level {
        let mut parents = levels[level as usize].clone();
        if opts.reverse {
            parents.reverse();
        }
        let mut next = Vec::new();
        for &vi in &parents {
            let v = &arena[vi];
            if !wanted(v, level) {
                continue;
            }
            let parent = v.parent.as_ref().map(|id| &arena[by_id[id]]);
            let order = (v.order + 1)
                .checked_mul(p.fanout as u128)
                .ok_or_else(|| format!("level {} is too deep for fanout {}", level + 1, p.fanout))?;
            next.extend(grow(v, parent, &arena, &frozen, &p, order));
        }
        // Freeze the whole level only after it is built, so siblings in other
        // parents never see each other mid-level (that would make the result
        // depend on visiting order and break regional growth).
        let mut ids = Vec::with_capacity(next.len());
        for c in next {
            let i = arena.len();
            by_id.insert(c.id.clone(), i);
            arena.push(c);
            frozen.insert(i, &arena[i], cell_at(level + 1));
            ids.push(i);
        }
        levels.push(ids);
    }

    // Reverse visiting reversed each level's output too; put it back in the
    // whole expansion's order so callers can compare levels directly.
    let levels = levels
        .into_iter()
        .map(|ids| {
            let mut level: Vec<Vector> = ids.into_iter().map(|i| arena[i].clone()).collect();
            if opts.reverse {
                level.sort_by_key(|v| v.order);
            }
            level
        })
        .collect();
    Ok(Growth { levels, rules: p.rules })
}

fn max_len(p: &Prepared, level: u32) -> f64 {
    let mut l = p.seeds.iter().map(|s| s.len).fold(f64::NEG_INFINITY, f64::max);
    for _ in 0..level {
        l *= p.rules.len_ratio * 1.2;
    }
    l
}

/// The longest a vector at `level` can be, for halo sizing.
pub fn max_len_at(desc: &Description, level: u32) -> Result<f64, String> {
    Ok(max_len(&prepare(desc)?, level))
}

/// Regional detail: every vector that starts inside a sphere, exactly as the
/// whole expansion has it, growing as little else as possible.
///
/// A level-k vector depends on its parent, its grandparent, its siblings and
/// frozen vectors within (reach + 1) of its own length of its start. So if
/// level-k vectors must be exact within need[k] of the centre, every level
/// below must be exact within need[k] + (reach + 2) * len[k], and a parent at
/// level k - 1 must be grown if its segment comes within need[k] + len[k].
pub fn expand_region(desc: &Description, max_level: u32, center: V3, radius: f64) -> Result<Growth, String> {
    let p = prepare(desc)?;
    let len = |l: u32| max_len(&p, l);
    let mut need = vec![0.0; max_level as usize + 1];
    need[max_level as usize] = radius;
    for k in (1..=max_level).rev() {
        need[k as usize - 1] = need[k as usize] + (p.rules.reach + 2.0) * len(k);
    }
    expand_where(
        desc,
        max_level,
        |v, level| {
            let d = length(sub(v.nearest(center), center));
            d <= need[level as usize + 1] + len(level + 1)
        },
        Options::default(),
    )
}

/// Canonical bytes: every vector's eight numbers (start, dir, len, radius) as
/// little-endian f64 in order-key order. The spike hashes the same bytes.
pub fn canonical(growth: &Growth) -> (Vec<String>, Vec<u8>) {
    let mut all: Vec<&Vector> = growth.all().collect();
    all.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
    let mut buf = Vec::with_capacity(all.len() * 64);
    for v in &all {
        for x in v.start.iter().chain(&v.dir).chain([&v.len, &v.radius]) {
            buf.extend_from_slice(&x.to_le_bytes());
        }
    }
    (all.into_iter().map(|v| v.id.clone()).collect(), buf)
}

/// One moment of an object growing into its form: every vector `settled`
/// says is already there at full size, every other vector below `level` at
/// full size, the ones at `level` extended by `fraction` (0 to 1) from where
/// they start on their parent, and nothing above it.
///
/// Growth is additive, so this only ever extends vectors from points that
/// already exist: a child starts on its parent, and its parent is whole by
/// the time the child begins. Radius swells with the square root of the
/// fraction, so a new twig doesn't pop in as a ball.
pub fn stage(growth: &Growth, settled: impl Fn(&Vector) -> bool, level: u32, fraction: f64) -> Vec<Vector> {
    let f = fraction.clamp(0.0, 1.0);
    growth
        .all()
        .filter_map(|v| {
            if settled(v) || v.level < level {
                Some(v.clone())
            } else if v.level == level && f > 0.0 {
                let mut g = v.clone();
                g.len = v.len * f;
                g.radius = v.radius * f.sqrt();
                Some(g)
            } else {
                None
            }
        })
        .collect()
}

/// Like [`stage`], with each vector's own share of growth: `fraction(v)` is
/// 0 for not yet started (left out), 1 for whole, and in between extends it
/// from its start. For growth on a clock, where each branch began growing at
/// its own moment.
pub fn stage_with(growth: &Growth, fraction: impl Fn(&Vector) -> f64) -> Vec<Vector> {
    growth
        .all()
        .filter_map(|v| {
            let f = fraction(v).clamp(0.0, 1.0);
            if f >= 1.0 {
                return Some(v.clone());
            }
            (f > 0.0).then(|| {
                let mut g = v.clone();
                g.len = v.len * f;
                g.radius = v.radius * f.sqrt();
                g
            })
        })
        .collect()
}
