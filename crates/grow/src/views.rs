//! Any number of views of one stem, fused into one 3D stem: spike 019c's
//! two-view alignment and spike 020's multi-view least squares, grouping and
//! session fitter.
//!
//! A view is a stroke on a plane (origin O, right R, up U). It says the
//! stem's point P at each moment projects to its sample:
//! `R·(P − O) = u, U·(P − O) = v`. All views' observations of one point go
//! into one weighted 3x3 least-squares solve, so any plane orientation works
//! and every extra view is just more data.
//!
//! The stem's common parameter comes from the best-conditioned pair of views
//! (019c's monotone alignment on their shared axis). Each further view is
//! aligned in 2D to the estimate projected into its plane. A view's weight is
//! `min(1, (tolerance / residual)^4)`: full weight within the drawing
//! tolerance, falling off fast outside it, so a sloppy view barely counts.
//!
//! Deterministic: exact ops (Cramer's rule), fixed tie-breaking, views in
//! stroke order. Spike 020 measured 2D lengths with V8's `Math.hypot`, whose
//! algorithm (normalised Kahan summation) is only exact ops, so `hypot2`
//! reproduces it.

use std::collections::{BTreeSet, HashMap};

use crate::strokes::{Action, FitOptions, FitReport, Role, Stroke, fit_strokes, read_actions, simplify};
use crate::vectors::{Description, SeedSpec, V3, add, dot, length, mul, sub};

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `Math.hypot(x, y)` as V8 computes it.
fn hypot2(x: f64, y: f64) -> f64 {
    let (ax, ay) = (x.abs(), y.abs());
    if x.is_nan() || y.is_nan() {
        return if ax == f64::INFINITY || ay == f64::INFINITY { f64::INFINITY } else { f64::NAN };
    }
    let max = ax.max(ay);
    if max == f64::INFINITY {
        return f64::INFINITY;
    }
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut compensation) = (0.0, 0.0);
    for v in [ax, ay] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

/// Monotone alignment (dynamic time warping) of sequences of length `n` and
/// `m` under `cost(i, j)`. The path runs from (0, 0) to (n-1, m-1); ties
/// prefer the diagonal, then advancing the first sequence, then the second.
fn align(n: usize, m: usize, cost: impl Fn(usize, usize) -> f64) -> Vec<(usize, usize)> {
    let mut d = vec![0.0; n * m];
    for i in 0..n {
        for j in 0..m {
            let c = cost(i, j);
            if i == 0 && j == 0 {
                d[0] = c;
                continue;
            }
            let mut best = f64::INFINITY;
            if i > 0 && j > 0 {
                best = d[(i - 1) * m + j - 1];
            }
            if i > 0 && d[(i - 1) * m + j] < best {
                best = d[(i - 1) * m + j];
            }
            if j > 0 && d[i * m + j - 1] < best {
                best = d[i * m + j - 1];
            }
            d[i * m + j] = c + best;
        }
    }
    let mut path = Vec::new();
    let (mut i, mut j) = (n - 1, m - 1);
    loop {
        path.push((i, j));
        if i == 0 && j == 0 {
            break;
        }
        let diag = if i > 0 && j > 0 { d[(i - 1) * m + j - 1] } else { f64::INFINITY };
        let up = if i > 0 { d[(i - 1) * m + j] } else { f64::INFINITY };
        let left = if j > 0 { d[i * m + j - 1] } else { f64::INFINITY };
        if diag <= up && diag <= left {
            i -= 1;
            j -= 1;
        } else if up <= left {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    path.reverse();
    path
}

/// The axis two stroke planes share, or `None` when they're parallel. It
/// points the way a person reads it (mostly +y, +x or +z).
pub fn shared_axis(a: &Stroke, b: &Stroke) -> Option<V3> {
    let d = cross(cross(a.right, a.up), cross(b.right, b.up));
    let l = length(d);
    if l < 1e-9 {
        return None;
    }
    let mut axis = mul(d, 1.0 / l);
    let (x, y, z) = (axis[0].abs(), axis[1].abs(), axis[2].abs());
    let k = if y >= x && y >= z { 1 } else if x >= z { 0 } else { 2 };
    if axis[k] < 0.0 {
        axis = mul(axis, -1.0);
    }
    Some(axis)
}

// --- two views (spike 019c) ----------------------------------------------------

/// Two strokes on non-parallel planes fused into one 3D polyline.
#[derive(Clone, Debug)]
pub struct Fused2 {
    pub axis: V3,
    /// Points with pressure weight, consecutive duplicates dropped.
    pub points: Vec<(V3, f64)>,
    /// Mean |shared-coordinate mismatch| along the path: low when the two
    /// strokes really are views of one stem, with no ground truth needed.
    pub mismatch: f64,
    /// Whether `b` was drawn the other way along the shared axis.
    pub reversed: bool,
}

/// Fuses stroke `a` with stroke `b` by monotone alignment on their shared
/// axis, with a small arc-length term to break ties on flat runs.
pub fn fuse_two(a: &Stroke, b: &Stroke) -> Option<Fused2> {
    struct Pt {
        s: f64,
        e: f64,
        w: f64,
        p: V3,
    }
    let axis = shared_axis(a, b)?;
    let view = |st: &Stroke| {
        // In the plane, perpendicular to the shared axis.
        let own = cross(cross(st.right, st.up), axis);
        let pts: Vec<Pt> = st.points().into_iter().map(|(p, w)| Pt { s: dot(p, axis), e: dot(p, own), w, p }).collect();
        (own, pts)
    };
    let (own_a, pa) = view(a);
    let (own_b, mut pb) = view(b);
    if pa.is_empty() || pb.is_empty() {
        return None;
    }
    let dir_a = pa[pa.len() - 1].s - pa[0].s;
    let dir_b = pb[pb.len() - 1].s - pb[0].s;
    let reversed = dir_a * dir_b < 0.0;
    if reversed {
        pb.reverse();
    }
    let cumulative = |pts: &[Pt]| {
        let mut out = vec![0.0];
        for i in 1..pts.len() {
            out.push(out[i - 1] + length(sub(pts[i].p, pts[i - 1].p)));
        }
        let total = out[out.len() - 1];
        let total = if total == 0.0 || total.is_nan() { 1.0 } else { total };
        out.into_iter().map(|d| d / total).collect::<Vec<f64>>()
    };
    let (fa, fb) = (cumulative(&pa), cumulative(&pb));
    let lambda = 0.25;
    let span = pa.iter().map(|p| p.s).fold(f64::NEG_INFINITY, f64::max) - pa.iter().map(|p| p.s).fold(f64::INFINITY, f64::min);
    let span = if span == 0.0 || span.is_nan() { 1.0 } else { span };
    let path = align(pa.len(), pb.len(), |i, j| {
        let ds = (pa[i].s - pb[j].s) / span;
        let df = fa[i] - fb[j];
        ds * ds + lambda * lambda * df * df
    });
    let mut mismatch = 0.0;
    let mut points: Vec<(V3, f64)> = Vec::new();
    for &(i, j) in &path {
        let (x, y) = (&pa[i], &pb[j]);
        let p = add(mul(axis, (x.s + y.s) / 2.0), add(mul(own_a, x.e), mul(own_b, y.e)));
        mismatch += (x.s - y.s).abs();
        // Alignment repeats a sample on flat runs.
        if points.last().is_none_or(|q| length(sub(p, q.0)) > 1e-9) {
            points.push((p, (x.w + y.w) / 2.0));
        }
    }
    Some(Fused2 { axis, points, mismatch: mismatch / path.len().max(1) as f64, reversed })
}

/// A candidate pair of ink strokes that may be two views of one stem.
#[derive(Clone, Debug)]
pub struct Pair {
    pub a: u32,
    pub b: u32,
    pub mismatch: f64,
}

/// Which ink strokes belong together, two at a time: planes that share an
/// axis, extents on it overlapping by at least half (intersection over
/// union), lowest mismatch first. Right pairs agree along the aligned path
/// (0.007 in spike 019) where wrong ones don't (0.015-0.037).
pub fn pair_strokes(strokes: &[&Stroke]) -> Vec<Pair> {
    let min_overlap = 0.5;
    let ink: Vec<&Stroke> = strokes.iter().copied().filter(|s| s.brush == "ink").collect();
    let extent = |s: &Stroke, axis: V3| {
        let v: Vec<f64> = s.points().iter().map(|q| dot(q.0, axis)).collect();
        (v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(f64::NEG_INFINITY, f64::max))
    };
    let mut candidates = Vec::new();
    for i in 0..ink.len() {
        for j in i + 1..ink.len() {
            let Some(axis) = shared_axis(ink[i], ink[j]) else { continue };
            let (a0, a1) = extent(ink[i], axis);
            let (b0, b1) = extent(ink[j], axis);
            let inter = a1.min(b1) - a0.max(b0);
            let union = a1.max(b1) - a0.min(b0);
            let iou = if inter > 0.0 { inter / union } else { 0.0 };
            if iou >= min_overlap {
                let Some(f) = fuse_two(ink[i], ink[j]) else { continue };
                candidates.push(Pair { a: ink[i].id, b: ink[j].id, mismatch: f.mismatch });
            }
        }
    }
    candidates.sort_by(|x, y| x.mismatch.total_cmp(&y.mismatch).then(x.a.cmp(&y.a)).then(x.b.cmp(&y.b)));
    let mut used = BTreeSet::new();
    candidates.retain(|c| {
        if used.contains(&c.a) || used.contains(&c.b) {
            return false;
        }
        used.insert(c.a);
        used.insert(c.b);
        true
    });
    candidates
}

// --- any number of views (spike 020) ---------------------------------------------

/// A stroke as a view: its frame and its samples in plane coordinates.
struct View {
    id: u32,
    o: V3,
    r: V3,
    u: V3,
    uv: Vec<[f64; 2]>,
    w: Vec<f64>,
    p3: Vec<V3>,
}

impl View {
    fn of(stroke: &Stroke) -> View {
        let pts = stroke.points();
        let rel = |p: V3| sub(p, stroke.origin);
        View {
            id: stroke.id,
            o: stroke.origin,
            r: stroke.right,
            u: stroke.up,
            uv: pts.iter().map(|q| [dot(rel(q.0), stroke.right), dot(rel(q.0), stroke.up)]).collect(),
            w: pts.iter().map(|q| q.1).collect(),
            p3: pts.iter().map(|q| q.0).collect(),
        }
    }

    fn project(&self, p: V3) -> [f64; 2] {
        [dot(sub(p, self.o), self.r), dot(sub(p, self.o), self.u)]
    }

    fn normal(&self) -> V3 {
        let n = cross(self.r, self.u);
        let l = length(n);
        if l > 0.0 { [n[0] / l, n[1] / l, n[2] / l] } else { n }
    }
}

fn solve3(m: [f64; 9], b: V3) -> Option<V3> {
    let [a, bb, c, d, e, f, g, h, i] = m;
    let det = a * (e * i - f * h) - bb * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-12 {
        return None;
    }
    Some([
        (b[0] * (e * i - f * h) - bb * (b[1] * i - f * b[2]) + c * (b[1] * h - e * b[2])) / det,
        (a * (b[1] * i - f * b[2]) - b[0] * (d * i - f * g) + c * (d * b[2] - b[1] * g)) / det,
        (a * (e * b[2] - b[1] * h) - bb * (d * b[2] - b[1] * g) + b[0] * (d * h - e * g)) / det,
    ])
}

/// Least squares for one point from (view, sample, weight) observations.
fn solve_point(obs: &[(&View, [f64; 2], f64)]) -> Option<V3> {
    let mut m = [0.0; 9];
    let mut b = [0.0; 3];
    for &(view, uv, weight) in obs {
        let ro = uv[0] + dot(view.r, view.o);
        let uo = uv[1] + dot(view.u, view.o);
        for r in 0..3 {
            for c in 0..3 {
                m[3 * r + c] += weight * (view.r[r] * view.r[c] + view.u[r] * view.u[c]);
            }
            b[r] += weight * (view.r[r] * ro + view.u[r] * uo);
        }
    }
    solve3(m, b)
}

/// Each point's fraction of the polyline's 2D length.
fn cumulative(pts: &[[f64; 2]]) -> Vec<f64> {
    let mut out = vec![0.0];
    for i in 1..pts.len() {
        out.push(out[i - 1] + hypot2(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]));
    }
    let t = out[out.len() - 1];
    let t = if t == 0.0 || t.is_nan() { 1.0 } else { t };
    out.into_iter().map(|x| x / t).collect()
}

/// Per view, its matched sample at each parameter step.
type Matches = HashMap<u32, Vec<usize>>;

/// The first two views, aligned on their shared axis, one parameter step per
/// path step, each solved from both views. Returns the estimate and, per
/// view, its matched sample at each step.
fn seed_estimate(a: &View, b: &View, a_stroke: &Stroke, b_stroke: &Stroke) -> Option<(Vec<V3>, Matches)> {
    let lambda = 0.25;
    let axis = shared_axis(a_stroke, b_stroke)?;
    let sa: Vec<f64> = a.p3.iter().map(|&p| dot(p, axis)).collect();
    let sb0: Vec<f64> = b.p3.iter().map(|&p| dot(p, axis)).collect();
    let reversed = (sa[sa.len() - 1] - sa[0]) * (sb0[sb0.len() - 1] - sb0[0]) < 0.0;
    let bi: Vec<usize> = (0..b.uv.len()).map(|k| if reversed { b.uv.len() - 1 - k } else { k }).collect();
    let sb: Vec<f64> = bi.iter().map(|&k| sb0[k]).collect();
    let fa = cumulative(&a.uv);
    let fb_raw = cumulative(&b.uv);
    let fb: Vec<f64> = bi.iter().map(|&k| if reversed { 1.0 - fb_raw[k] } else { fb_raw[k] }).collect();
    let span = sa.iter().copied().fold(f64::NEG_INFINITY, f64::max) - sa.iter().copied().fold(f64::INFINITY, f64::min);
    let span = if span == 0.0 || span.is_nan() { 1.0 } else { span };
    let path = align(a.uv.len(), sb.len(), |i, j| {
        let ds = (sa[i] - sb[j]) / span;
        let df = fa[i] - fb[j];
        ds * ds + lambda * lambda * df * df
    });
    let mut matches = HashMap::new();
    matches.insert(a.id, path.iter().map(|&(i, _)| i).collect());
    matches.insert(b.id, path.iter().map(|&(_, j)| bi[j]).collect());
    let p = path
        .iter()
        .map(|&(i, j)| solve_point(&[(a, a.uv[i], 1.0), (b, b.uv[bi[j]], 1.0)]))
        .collect::<Option<Vec<V3>>>()?;
    Some((p, matches))
}

/// A further view, aligned in 2D to the estimate projected into its plane, in
/// whichever direction fits better: per parameter step, the view's matched
/// sample index.
fn match_view(view: &View, p: &[V3]) -> Vec<usize> {
    let proj: Vec<[f64; 2]> = p.iter().map(|&q| view.project(q)).collect();
    let (k_len, n) = (p.len(), view.uv.len());
    let run = |order: &[usize]| {
        let f = cumulative(&order.iter().map(|&k| view.uv[k]).collect::<Vec<_>>());
        let g = cumulative(&proj);
        let scale = proj.iter().map(|q| hypot2(q[0] - proj[0][0], q[1] - proj[0][1])).fold(1e-6, f64::max);
        let cost = |k: usize, j: usize| {
            let (q, s) = (proj[k], view.uv[order[j]]);
            let d = hypot2(q[0] - s[0], q[1] - s[1]) / scale;
            let df = g[k] - f[j];
            d * d + 0.0625 * df * df
        };
        let path = align(k_len, n, cost);
        let mut pick = vec![usize::MAX; k_len];
        for &(k, j) in &path {
            if pick[k] == usize::MAX {
                pick[k] = order[j];
            }
        }
        let mut total = 0.0;
        for &(k, j) in &path {
            total += cost(k, j);
        }
        (pick, total)
    };
    let fwd = run(&(0..n).collect::<Vec<_>>());
    let back = run(&(0..n).rev().collect::<Vec<_>>());
    if back.1 < fwd.1 { back.0 } else { fwd.0 }
}

/// The pair to start from: the most perpendicular planes (best-conditioned
/// depth), ties to drawing order. A later pair must be clearly better (by
/// `margin`) to take over, so adding a view refines rather than re-seeds.
fn seed_pair(views: &[View]) -> Option<(usize, usize)> {
    let margin = 0.05;
    let mut best: Option<(usize, usize, f64)> = None;
    for i in 0..views.len() {
        for j in i + 1..views.len() {
            let sin = length(cross(views[i].normal(), views[j].normal()));
            if best.is_none_or(|b| sin > b.2 + margin) {
                best = Some((i, j, sin));
            }
        }
    }
    best.map(|(i, j, _)| (i, j))
}

/// How much one view counted in a fused stem.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewWeight {
    pub id: u32,
    /// rms distance, in its plane, between the view and the fused stem.
    pub residual: f64,
    /// Its share of the total weight.
    pub weight: f64,
}

/// One stem fused from its views.
#[derive(Clone, Debug)]
pub struct FusedStem {
    /// Points with pressure weight, one per parameter step.
    pub points: Vec<(V3, f64)>,
    pub views: Vec<ViewWeight>,
}

/// Fuses two or more views of one stem.
///
/// `tolerance` is the drawing tolerance in world units: a view whose
/// residual is within it gets full weight. An absolute tolerance, not one
/// relative to the other views: spike 020 found good and sloppy residuals
/// overlap in relative terms but not in absolute ones.
pub fn fuse_views(strokes: &[&Stroke], tolerance: f64) -> Option<FusedStem> {
    let rounds = 4;
    let all: Vec<View> = strokes.iter().map(|s| View::of(s)).collect();
    let (si, sj) = seed_pair(&all)?;
    let order: Vec<usize> = [si, sj].into_iter().chain((0..all.len()).filter(|&k| k != si && k != sj)).collect();
    let views: Vec<&View> = order.iter().map(|&k| &all[k]).collect();
    let (mut p, mut matches) = seed_estimate(views[0], views[1], strokes[order[0]], strokes[order[1]])?;
    for v in &views[2..] {
        matches.insert(v.id, match_view(v, &p));
    }
    let mut weights: HashMap<u32, f64> = views.iter().map(|v| (v.id, 1.0)).collect();
    let mut residuals: HashMap<u32, f64> = HashMap::new();
    let solve_all = |p: &[V3], matches: &Matches, weights: &HashMap<u32, f64>| -> Vec<V3> {
        p.iter()
            .enumerate()
            .map(|(k, &prev)| {
                let obs: Vec<(&View, [f64; 2], f64)> =
                    views.iter().map(|v| (*v, v.uv[matches[&v.id][k]], weights[&v.id])).collect();
                solve_point(&obs).unwrap_or(prev)
            })
            .collect()
    };
    p = solve_all(&p, &matches, &weights);
    for _ in 0..rounds {
        // Realigning every view to the refined estimate lets later views
        // correct the first pair's correspondence too.
        for v in &views {
            matches.insert(v.id, match_view(v, &p));
        }
        for v in &views {
            let m = &matches[&v.id];
            let mut s = 0.0;
            for (k, &q) in p.iter().enumerate() {
                let (q, o) = (v.project(q), v.uv[m[k]]);
                s += (q[0] - o[0]) * (q[0] - o[0]) + (q[1] - o[1]) * (q[1] - o[1]);
            }
            let residual = (s / p.len() as f64).sqrt();
            residuals.insert(v.id, residual);
            // Fourth power: outside the tolerance, trust falls off fast (a
            // squared falloff still left a 5x sloppy view 9-15% of the weight).
            let x = tolerance / residual;
            weights.insert(v.id, 1f64.min((x * x) * (x * x)));
        }
        p = solve_all(&p, &matches, &weights);
    }
    let wsum = views.iter().fold(0.0, |a, v| a + weights[&v.id]);
    let points = p
        .iter()
        .enumerate()
        .map(|(k, &q)| (q, views.iter().fold(0.0, |m, v| m + v.w[matches[&v.id][k]] * weights[&v.id]) / wsum))
        .collect();
    let views = views
        .iter()
        .map(|v| ViewWeight { id: v.id, residual: residuals.get(&v.id).copied().unwrap_or(0.0), weight: weights[&v.id] / wsum })
        .collect();
    Some(FusedStem { points, views })
}

/// How well a stroke fits an estimated stem: its 2D alignment residual
/// against the stem's projection into its plane (no ground truth needed).
pub fn fit_residual(stroke: &Stroke, p: &[V3]) -> f64 {
    let v = View::of(stroke);
    let pick = match_view(&v, p);
    let mut s = 0.0;
    for (k, &q) in p.iter().enumerate() {
        let (q, o) = (v.project(q), v.uv[pick[k]]);
        s += (q[0] - o[0]) * (q[0] - o[0]) + (q[1] - o[1]) * (q[1] - o[1]);
    }
    (s / p.len() as f64).sqrt()
}

/// Which ink strokes are views of which stem, as groups of stroke ids. A
/// stroke that fits no stem stays alone (a flat stem, spike 018).
///
/// One stem at a time: start from the best remaining pair, then attach every
/// free stroke that fits its estimate within `reach`, best fit first,
/// re-fusing after each. `reach` is deliberately looser than the drawing
/// tolerance: a plausible view joins and the weights decide how much it
/// counts (at 0.15 a 5x-sloppy view grew as its own flat stem, spike 020).
pub fn group_strokes(strokes: &[Stroke], reach: f64, tolerance: f64) -> Vec<Vec<u32>> {
    let ink: Vec<&Stroke> = strokes.iter().filter(|s| s.brush == "ink").collect();
    let mut free: BTreeSet<u32> = ink.iter().map(|s| s.id).collect();
    let by_id = |id: u32| *ink.iter().find(|s| s.id == id).expect("an ink stroke");
    let mut groups = Vec::new();
    loop {
        let remaining: Vec<&Stroke> = ink.iter().copied().filter(|s| free.contains(&s.id)).collect();
        let pairs = pair_strokes(&remaining);
        let Some(first) = pairs.first() else { break };
        let mut group = vec![by_id(first.a), by_id(first.b)];
        free.remove(&first.a);
        free.remove(&first.b);
        while let Some(fused) = fuse_views(&group, tolerance) {
            let p: Vec<V3> = fused.points.iter().map(|q| q.0).collect();
            let mut best: Option<(&Stroke, f64)> = None;
            for s in &ink {
                if !free.contains(&s.id) {
                    continue;
                }
                let r = fit_residual(s, &p);
                if r <= reach && best.is_none_or(|b| r < b.1) {
                    best = Some((s, r));
                }
            }
            let Some((s, _)) = best else { break };
            group.push(s);
            free.remove(&s.id);
        }
        let mut ids: Vec<u32> = group.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        groups.push(ids);
    }
    for s in &ink {
        if free.contains(&s.id) {
            groups.push(vec![s.id]);
        }
    }
    groups
}

/// A whole drawing session where any number of views of a stem are just
/// more data.
#[derive(Clone, Debug)]
pub struct SessionFit {
    pub description: Description,
    /// Each fused stem, by its stroke ids.
    pub stems: Vec<(Vec<u32>, FusedStem)>,
    pub fit: FitReport,
}

/// Groups ink strokes into stems, fuses each stem of two or more views, and
/// fits every other stroke exactly as `fit_strokes` does. A fused stem's
/// seeds are named after all its strokes (`s1+4+6.0`).
pub fn fit_session(actions: &[Action], opts: &FitOptions, drawing_tolerance: f64) -> Result<SessionFit, String> {
    let strokes = read_actions(actions)?;
    let groups: Vec<Vec<u32>> = group_strokes(&strokes, 0.3, drawing_tolerance).into_iter().filter(|g| g.len() >= 2).collect();
    let in_stem: BTreeSet<u32> = groups.iter().flatten().copied().collect();
    let rest: Vec<Action> = actions
        .iter()
        .filter(|a| match a {
            Action::DefineBrush { .. } => true,
            Action::StrokeBegin { stroke_id, .. }
            | Action::StrokeSamples { stroke_id, .. }
            | Action::StrokeEnd { stroke_id, .. } => !in_stem.contains(stroke_id),
        })
        .cloned()
        .collect();
    let (mut description, mut fit) = fit_strokes(&rest, opts)?;
    let mut stems = Vec::new();
    for g in &groups {
        let members: Vec<&Stroke> = g.iter().map(|id| strokes.iter().find(|s| s.id == *id).expect("grouped")).collect();
        debug_assert!(members.iter().all(|s| s.role() == Role::Stem));
        let f = fuse_views(&members, drawing_tolerance).ok_or_else(|| format!("stem {g:?} has no two non-parallel views"))?;
        let positions: Vec<V3> = f.points.iter().map(|q| q.0).collect();
        let kept = simplify(&positions, opts.tolerance);
        let name = format!("s{}", g.iter().map(|id| id.to_string()).collect::<Vec<_>>().join("+"));
        for k in 0..kept.len().saturating_sub(1) {
            let (ia, ib) = (kept[k], kept[k + 1]);
            let (a, b) = (f.points[ia].0, f.points[ib].0);
            let d = sub(b, a);
            let l = length(d);
            if l == 0.0 {
                continue;
            }
            let mut w = 0.0;
            for q in &f.points[ia..=ib] {
                w += q.1;
            }
            w /= (ib - ia + 1) as f64;
            description.seeds.push(SeedSpec {
                id: format!("{name}.{k}"),
                start: a,
                dir: [d[0] / l, d[1] / l, d[2] / l],
                len: l,
                radius: Some(opts.min_radius.max(opts.radius * w)),
                kind: None,
                grow: Some(true),
                stroke: Some(g[0]),
            });
        }
        stems.push((g.clone(), f));
    }
    fit.seeds = description.seeds.len();
    Ok(SessionFit { description, stems, fit })
}
