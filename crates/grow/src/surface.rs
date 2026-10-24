//! Grown vectors to a watertight surface: a port of spike 017's `fast.mjs`
//! (spike 016a's mesh, found faster).
//!
//! The surface is the zero set of one distance field, a smooth union of a
//! capsule per vector, meshed on a global lattice by marching tetrahedra on
//! the Freudenthal split. Every vector shares the lattice, so joints weld and
//! a region meshed alone has the same vertices as the whole. Surfaces are
//! regenerated per level and region, never stored.
//!
//! Speed is all bookkeeping: space is split into 4x4x4-cell bricks, the field
//! is evaluated once at each brick's centre, and a brick whose value is
//! further from zero than its half-diagonal is skipped, because the field
//! changes no faster than distance does.

use std::collections::HashMap;

use crate::vectors::{V3, Vector};

/// Cells per brick edge.
const BRICK: i64 = 4;
const S: usize = BRICK as usize + 1;

/// Freudenthal's six tetrahedra, as cube corners (bit 0 = x, 1 = y, 2 = z).
const TETS: [[usize; 4]; 6] = [[0, 1, 3, 7], [0, 1, 5, 7], [0, 2, 3, 7], [0, 2, 6, 7], [0, 4, 5, 7], [0, 4, 6, 7]];

type Cell = (i64, i64, i64);

#[derive(Clone, Debug)]
pub struct SurfaceOptions {
    /// Lattice spacing in world units.
    pub cell: f64,
    /// Smooth-union width, as a multiple of each capsule's radius.
    pub blend: f64,
    /// The thinnest capsule, in cells, so twigs don't vanish between lattice
    /// points.
    pub min_radius: f64,
    /// Only cells whose centres lie inside this sphere.
    pub region: Option<(V3, f64)>,
    /// Extra band around the surface, in cells.
    pub margin: f64,
    /// Smooth normals from the field's gradient.
    pub normals: bool,
}

impl Default for SurfaceOptions {
    fn default() -> Self {
        SurfaceOptions { cell: 0.04, blend: 1.2, min_radius: 1.0, region: None, margin: 1.0, normals: false }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceStats {
    pub capsules: usize,
    pub bricks: usize,
    pub bricks_kept: usize,
    pub crossing_cells: usize,
    pub field_evaluations: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// xyz per vertex.
    pub positions: Vec<f64>,
    /// Three vertex indices per triangle, wound outward.
    pub indices: Vec<u32>,
    /// xyz per vertex, unit length, when asked for.
    pub normals: Option<Vec<f32>>,
    pub stats: SurfaceStats,
}

impl Mesh {
    pub fn vertex_count(&self) -> usize {
        self.positions.len() / 3
    }
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Every edge used by exactly two triangles: no holes, nothing
    /// non-manifold.
    pub fn is_watertight(&self) -> bool {
        let mut uses: HashMap<(u32, u32), u32> = HashMap::new();
        for t in self.indices.as_chunks::<3>().0 {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *uses.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        uses.values().all(|&u| u == 2)
    }
}

struct Capsule {
    a: V3,
    b: V3,
    bb: f64,
    r: f64,
    k: f64,
}

impl Capsule {
    fn distance(&self, x: f64, y: f64, z: f64) -> f64 {
        let (pax, pay, paz) = (x - self.a[0], y - self.a[1], z - self.a[2]);
        let mut h = (pax * self.b[0] + pay * self.b[1] + paz * self.b[2]) / self.bb;
        h = h.clamp(0.0, 1.0);
        let (dx, dy, dz) = (pax - self.b[0] * h, pay - self.b[1] * h, paz - self.b[2] * h);
        (dx * dx + dy * dy + dz * dz).sqrt() - self.r
    }

    // The axis-aligned box of the segment, padded.
    fn bounds(&self, pad: f64) -> (V3, V3) {
        let lo = [0, 1, 2].map(|i| self.a[i].min(self.a[i] + self.b[i]) - pad);
        let hi = [0, 1, 2].map(|i| self.a[i].max(self.a[i] + self.b[i]) + pad);
        (lo, hi)
    }
}

fn smin(a: f64, b: f64, k: f64) -> f64 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn floor(x: f64) -> i64 {
    x.floor() as i64
}

/// Meshes the surface around `vectors` (a whole growth or any part of one).
pub fn mesh<'a>(vectors: impl IntoIterator<Item = &'a Vector>, opts: &SurfaceOptions) -> Mesh {
    let h = opts.cell;
    let mut sorted: Vec<&Vector> = vectors.into_iter().collect();
    sorted.sort_by_key(|v| v.order);
    let caps: Vec<Capsule> = sorted
        .iter()
        .map(|v| {
            let r = v.radius.max(opts.min_radius * h);
            let b = [v.dir[0] * v.len, v.dir[1] * v.len, v.dir[2] * v.len];
            Capsule { a: v.start, b, bb: b[0] * b[0] + b[1] * b[1] + b[2] * b[2], r, k: opts.blend * r }
        })
        .collect();
    let mut stats = SurfaceStats { capsules: caps.len(), ..Default::default() };
    if caps.is_empty() {
        return Mesh { stats, ..Default::default() };
    }
    let far = caps.iter().map(|c| c.r + c.k).fold(f64::NEG_INFINITY, f64::max) + 2.0 * h;

    // Candidate bricks: those holding any cell within a capsule's reach.
    let mut bricks: Vec<Cell> = Vec::new();
    for c in &caps {
        let (lo, hi) = c.bounds(c.r + c.k + h);
        let lo = lo.map(|x| floor(x / h).div_euclid(BRICK));
        let hi = hi.map(|x| floor(x / h).div_euclid(BRICK));
        for i in lo[0]..=hi[0] {
            for j in lo[1]..=hi[1] {
                for k in lo[2]..=hi[2] {
                    bricks.push((i, j, k));
                }
            }
        }
    }
    bricks.sort_unstable();
    bricks.dedup();
    stats.bricks = bricks.len();

    // Per-brick capsule lists: every capsule whose field-padded box reaches
    // the brick, in ascending order, so a point sums exactly the capsules
    // that pass the reach test, always in the same order.
    let bs = BRICK as f64 * h;
    let mut lists: HashMap<Cell, Vec<u32>> = HashMap::new();
    for (index, c) in caps.iter().enumerate() {
        let (lo, hi) = c.bounds(2.0 * c.r + c.k + 2.0 * h);
        let lo = lo.map(|x| floor(x / bs));
        let hi = hi.map(|x| floor(x / bs));
        for i in lo[0]..=hi[0] {
            for j in lo[1]..=hi[1] {
                for k in lo[2]..=hi[2] {
                    lists.entry((i, j, k)).or_default().push(index as u32);
                }
            }
        }
    }
    let field = |list: Option<&Vec<u32>>, x: f64, y: f64, z: f64| -> f64 {
        let Some(list) = list else { return far };
        let mut d = far;
        let mut first = true;
        for &i in list {
            let c = &caps[i as usize];
            let dc = c.distance(x, y, z);
            if dc > c.r + c.k + 2.0 * h {
                continue;
            }
            d = if first { dc } else { smin(d, dc, c.k) };
            first = false;
        }
        d
    };

    let half = 3f64.sqrt() * (BRICK as f64 / 2.0) * h;
    let threshold = half + opts.margin * h;
    let brick_near = |(bi, bj, bk): Cell| match opts.region {
        None => true,
        Some((center, radius)) => {
            let centre = |b: i64, axis: usize| (b * BRICK + BRICK / 2) as f64 * h - center[axis];
            let (dx, dy, dz) = (centre(bi, 0), centre(bj, 1), centre(bk, 2));
            let r = radius + half;
            dx * dx + dy * dy + dz * dz <= r * r
        }
    };
    let in_region = |i: i64, j: i64, k: i64| match opts.region {
        None => true,
        Some((center, radius)) => {
            let dx = (i as f64 + 0.5) * h - center[0];
            let dy = (j as f64 + 0.5) * h - center[1];
            let dz = (k as f64 + 0.5) * h - center[2];
            dx * dx + dy * dy + dz * dz <= radius * radius
        }
    };

    // Each kept brick holds its (B+1)^3 corner values, filled once. A shared
    // face is evaluated by both bricks, but one lattice point has one value.
    let at = |a: usize, b: usize, c: usize| (a * S + b) * S + c;
    let mut blocks: HashMap<Cell, Vec<f64>> = HashMap::new();
    let mut crossing: Vec<Cell> = Vec::new();
    for &(bi, bj, bk) in &bricks {
        if !brick_near((bi, bj, bk)) {
            continue;
        }
        let list = lists.get(&(bi, bj, bk));
        let centre = |b: i64| (b * BRICK + BRICK / 2) as f64 * h;
        let fc = field(list, centre(bi), centre(bj), centre(bk));
        stats.field_evaluations += 1;
        if fc > threshold || fc < -threshold {
            continue;
        }
        stats.bricks_kept += 1;
        let mut block = vec![0.0; S * S * S];
        let corner = |b: i64, o: usize| (b * BRICK + o as i64) as f64 * h;
        for a in 0..S {
            for b in 0..S {
                for c in 0..S {
                    block[at(a, b, c)] = field(list, corner(bi, a), corner(bj, b), corner(bk, c));
                }
            }
        }
        stats.field_evaluations += S * S * S;
        for a in 0..S - 1 {
            for b in 0..S - 1 {
                for c in 0..S - 1 {
                    let (i, j, k) = (bi * BRICK + a as i64, bj * BRICK + b as i64, bk * BRICK + c as i64);
                    if !in_region(i, j, k) {
                        continue;
                    }
                    let s = block[at(a, b, c)] < 0.0;
                    let crosses = (1..8).any(|n| {
                        s != (block[at(a + (n & 1), b + ((n >> 1) & 1), c + ((n >> 2) & 1))] < 0.0)
                    });
                    if crosses {
                        crossing.push((i, j, k));
                    }
                }
            }
        }
        blocks.insert((bi, bj, bk), block);
    }
    // (i, j, k) order: spike 016a's traversal, which fixes vertex numbering.
    crossing.sort_unstable();
    stats.crossing_cells = crossing.len();

    // --- marching tetrahedra -------------------------------------------------
    let mut positions: Vec<f64> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut edge_vertex: HashMap<(Cell, usize), u32> = HashMap::new();
    for &(i, j, k) in &crossing {
        let (bi, bj, bk) = (i.div_euclid(BRICK), j.div_euclid(BRICK), k.div_euclid(BRICK));
        let block = &blocks[&(bi, bj, bk)];
        let (a0, b0, c0) = ((i - bi * BRICK) as usize, (j - bj * BRICK) as usize, (k - bk * BRICK) as usize);
        let mut corners = [(0i64, 0i64, 0i64); 8];
        let mut values = [0f64; 8];
        for n in 0..8 {
            let (da, db, dc) = (n & 1, (n >> 1) & 1, (n >> 2) & 1);
            corners[n] = (i + da as i64, j + db as i64, k + dc as i64);
            values[n] = block[at(a0 + da, b0 + db, c0 + dc)];
        }

        // Freudenthal edges join a corner to one that dominates it, so the
        // lower corner names the edge, with the direction bits.
        let mut vertex_on = |positions: &mut Vec<f64>, a: usize, b: usize| -> u32 {
            let (lo, hi) = if corners[a] < corners[b] { (a, b) } else { (b, a) };
            *edge_vertex.entry((corners[lo], lo ^ hi)).or_insert_with(|| {
                let (v1, v2) = (values[lo], values[hi]);
                let t = v1 / (v1 - v2);
                let (cl, ch) = (corners[lo], corners[hi]);
                let along = |l: i64, h2: i64| (l as f64 + (h2 - l) as f64 * t) * h;
                let index = (positions.len() / 3) as u32;
                positions.extend([along(cl.0, ch.0), along(cl.1, ch.1), along(cl.2, ch.2)]);
                index
            })
        };
        // The mean of some corners, component by component as 016a sums it.
        let mean = |list: &[usize]| -> V3 {
            let n = list.len() as f64;
            let mut m = [0.0; 3];
            for &c in list {
                m[0] += corners[c].0 as f64 / n;
                m[1] += corners[c].1 as f64 / n;
                m[2] += corners[c].2 as f64 / n;
            }
            m
        };

        for tet in &TETS {
            let (ins, outs): (Vec<usize>, Vec<usize>) = tet.iter().partition(|&&n| values[n] < 0.0);
            if ins.is_empty() || outs.is_empty() {
                continue;
            }
            let (in_at, out_at) = (mean(&ins), mean(&outs));
            // Wind each triangle so its normal points from inside to outside.
            let mut emit = |positions: &[f64], t0: u32, t1: u32, t2: u32| {
                let p = |t: u32, c: usize| positions[3 * t as usize + c];
                let (ax, ay, az) = (p(t0, 0), p(t0, 1), p(t0, 2));
                let (ux, uy, uz) = (p(t1, 0) - ax, p(t1, 1) - ay, p(t1, 2) - az);
                let (wx, wy, wz) = (p(t2, 0) - ax, p(t2, 1) - ay, p(t2, 2) - az);
                let (nx, ny, nz) = (uy * wz - uz * wy, uz * wx - ux * wz, ux * wy - uy * wx);
                let (dx, dy, dz) = (out_at[0] - in_at[0], out_at[1] - in_at[1], out_at[2] - in_at[2]);
                if nx * dx + ny * dy + nz * dz < 0.0 {
                    indices.extend([t0, t2, t1]);
                } else {
                    indices.extend([t0, t1, t2]);
                }
            };
            if ins.len() == 1 {
                let q0 = vertex_on(&mut positions, ins[0], outs[0]);
                let q1 = vertex_on(&mut positions, ins[0], outs[1]);
                let q2 = vertex_on(&mut positions, ins[0], outs[2]);
                emit(&positions, q0, q1, q2);
            } else if outs.len() == 1 {
                let q0 = vertex_on(&mut positions, outs[0], ins[0]);
                let q1 = vertex_on(&mut positions, outs[0], ins[1]);
                let q2 = vertex_on(&mut positions, outs[0], ins[2]);
                emit(&positions, q0, q1, q2);
            } else {
                let q0 = vertex_on(&mut positions, ins[0], outs[0]);
                let q1 = vertex_on(&mut positions, ins[0], outs[1]);
                let q2 = vertex_on(&mut positions, ins[1], outs[1]);
                let q3 = vertex_on(&mut positions, ins[1], outs[0]);
                emit(&positions, q0, q1, q2);
                emit(&positions, q0, q2, q3);
            }
        }
    }

    // Normals from the field's gradient (central differences at h/2): smooth
    // shading without the stair-steps face-averaged normals show.
    let normals = opts.normals.then(|| {
        let e = h * 0.5;
        let at_point = |x: f64, y: f64, z: f64| field(lists.get(&(floor(x / bs), floor(y / bs), floor(z / bs))), x, y, z);
        let mut out = Vec::with_capacity(positions.len());
        for p in positions.as_chunks::<3>().0 {
            let (x, y, z) = (p[0], p[1], p[2]);
            let gx = at_point(x + e, y, z) - at_point(x - e, y, z);
            let gy = at_point(x, y + e, z) - at_point(x, y - e, z);
            let gz = at_point(x, y, z + e) - at_point(x, y, z - e);
            let l = (gx * gx + gy * gy + gz * gz).sqrt();
            let l = if l == 0.0 { 1.0 } else { l };
            out.extend([(gx / l) as f32, (gy / l) as f32, (gz / l) as f32]);
        }
        out
    });

    Mesh { positions, indices, normals, stats }
}
