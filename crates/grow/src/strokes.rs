//! Pen strokes fitted into a description: painting as structural input. A
//! port of spike 018's `strokes.mjs`.
//!
//! The input is data-drawing's action list (`sim/include/ddsim/action.hpp`)
//! in its JSON form. A sample's 3D point is `origin + u·right + v·up`: the
//! plane is recorded per stroke, so strokes on different planes are 3D.
//!
//! The brush decides what a stroke means:
//!
//! - **ink**: a growing stem, simplified into a chain of seeds; pressure sets radius
//! - **lead**: an anchor, the same chain with `grow: false`
//! - **clay**: mass, its samples become attractor points
//! - **rust**: a relationship, from near one stem to near another is an attract knot
//!
//! Deterministic: samples are integers, Q16.16 to f64 is exact, and fitting
//! uses only `+ - * / sqrt` in fixed orders. Seed ids are
//! `s<stroke id>.<segment>`, so a stroke's seeds keep their names when other
//! strokes are added.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::vectors::{Attractor, Description, Knot, KnotKind, RuleOverrides, SeedSpec, V3, add, dot, length, mul, sub};

const Q: f64 = 65536.0;

/// One data-drawing action, with the byte grammar's fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum Action {
    DefineBrush {
        brush_version_id: u32,
        description: String,
        mass_raw: i64,
        radius_raw: i64,
        spacing_raw: i64,
        /// 17 knots over the pressure range, values over 65536.
        curve: Vec<i64>,
    },
    StrokeBegin {
        stroke_id: u32,
        brush_version_id: u32,
        start_tick: i64,
        pressure_source: u8,
        /// origin, right and up, each three i32 Q16.16.
        plane: [i64; 9],
    },
    StrokeSamples {
        stroke_id: u32,
        samples: Vec<Sample>,
    },
    StrokeEnd {
        stroke_id: u32,
        end_tick: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub tick: i64,
    pub index: u32,
    /// u16 pressure, 0..=65535.
    pub pressure: u32,
    /// Plane coordinates, i32 Q16.16.
    pub u: i64,
    pub v: i64,
    pub tilt_x: i32,
    pub tilt_y: i32,
    pub twist: i32,
    pub flags: u32,
}

/// What a stroke becomes, decided by its brush.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Stem,
    Anchor,
    Mass,
    Knot,
}

impl Role {
    /// The brush's description names the role for now. A real build should
    /// make the role an explicit brush-version property (spike 018).
    pub fn of_brush(description: &str) -> Role {
        match description {
            "lead" => Role::Anchor,
            "clay" => Role::Mass,
            "rust" => Role::Knot,
            _ => Role::Stem,
        }
    }
}

/// An ended stroke, the way the sim's state would hold it.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub id: u32,
    pub brush: String,
    pub curve: Vec<i64>,
    pub origin: V3,
    pub right: V3,
    pub up: V3,
    pub samples: Vec<Sample>,
}

impl Stroke {
    pub fn role(&self) -> Role {
        Role::of_brush(&self.brush)
    }

    /// A sample's point in the world.
    pub fn point(&self, s: &Sample) -> V3 {
        add(self.origin, add(mul(self.right, s.u as f64 / Q), mul(self.up, s.v as f64 / Q)))
    }

    /// Points with pressure weights, consecutive duplicates dropped.
    pub fn points(&self) -> Vec<(V3, f64)> {
        let mut out: Vec<(V3, f64)> = Vec::with_capacity(self.samples.len());
        for s in &self.samples {
            let p = self.point(s);
            let w = curve_weight(&self.curve, s.pressure);
            if out.last().is_some_and(|last| length(sub(p, last.0)) == 0.0) {
                continue;
            }
            out.push((p, w));
        }
        out
    }
}

/// Pressure through the brush's 17-knot curve (data-drawing's `emit.hpp`);
/// the identity curve maps p to about p / 65536.
fn curve_weight(curve: &[i64], p: u32) -> f64 {
    let i = (p >> 12) as usize;
    let frac = (p & 4095) as i64;
    let value = curve[i] + ((curve[i + 1] - curve[i]) * frac).div_euclid(4096);
    value as f64 / 65536.0
}

/// Reads an action list into its ended strokes, sorted by id.
pub fn read_actions(actions: &[Action]) -> Result<Vec<Stroke>, String> {
    let mut brushes: HashMap<u32, (&str, &[i64])> = HashMap::new();
    let mut strokes: BTreeMap<u32, (Stroke, bool)> = BTreeMap::new();
    for a in actions {
        match a {
            Action::DefineBrush { brush_version_id, description, curve, .. } => {
                if curve.len() != 17 {
                    return Err(format!("brush {brush_version_id} has {} curve knots, not 17", curve.len()));
                }
                brushes.insert(*brush_version_id, (description, curve));
            }
            Action::StrokeBegin { stroke_id, brush_version_id, plane, .. } => {
                let &(brush, curve) = brushes
                    .get(brush_version_id)
                    .ok_or_else(|| format!("stroke {stroke_id} uses undefined brush {brush_version_id}"))?;
                let p = plane.map(|x| x as f64 / Q);
                let stroke = Stroke {
                    id: *stroke_id,
                    brush: brush.to_string(),
                    curve: curve.to_vec(),
                    origin: [p[0], p[1], p[2]],
                    right: [p[3], p[4], p[5]],
                    up: [p[6], p[7], p[8]],
                    samples: Vec::new(),
                };
                strokes.insert(*stroke_id, (stroke, false));
            }
            Action::StrokeSamples { stroke_id, samples } => {
                let (s, _) = strokes.get_mut(stroke_id).ok_or_else(|| format!("samples for unbegun stroke {stroke_id}"))?;
                s.samples.extend_from_slice(samples);
            }
            Action::StrokeEnd { stroke_id, .. } => {
                strokes.get_mut(stroke_id).ok_or_else(|| format!("end of unbegun stroke {stroke_id}"))?.1 = true;
            }
        }
    }
    Ok(strokes.into_values().filter(|(_, ended)| *ended).map(|(s, _)| s).collect())
}

/// Distance from `p` to the segment `a`-`b`.
pub fn dist_to_segment(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    let t = if l2 > 0.0 { (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
    length(sub(p, add(a, mul(ab, t))))
}

/// Ramer-Douglas-Peucker with an explicit stack: the indices of the points
/// kept, in order. Ties keep the first farthest point.
pub fn simplify(pts: &[V3], tolerance: f64) -> Vec<usize> {
    if pts.len() < 3 {
        return (0..pts.len()).collect();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut far = None;
        let mut d = tolerance;
        for i in a + 1..b {
            let di = dist_to_segment(pts[i], pts[a], pts[b]);
            if di > d {
                d = di;
                far = Some(i);
            }
        }
        if let Some(f) = far {
            keep[f] = true;
            stack.push((a, f));
            stack.push((f, b));
        }
    }
    (0..pts.len()).filter(|&i| keep[i]).collect()
}

/// Keeps the points of a polyline that hold every point within `tolerance`
/// of the kept chain, reading it front to back: a segment is extended while
/// every sample since its start stays within tolerance of it, and closed at
/// the last sample that did. Unlike Ramer-Douglas-Peucker, what it keeps of
/// a prefix never changes as more points arrive, so a stroke's early seeds
/// stay fixed while it's still being drawn.
pub fn simplify_streaming(pts: &[V3], tolerance: f64) -> Vec<usize> {
    if pts.len() < 3 {
        return (0..pts.len()).collect();
    }
    let mut keep = vec![0];
    let mut anchor = 0;
    let mut j = 2;
    while j < pts.len() {
        let holds = (anchor + 1..j).all(|i| dist_to_segment(pts[i], pts[anchor], pts[j]) <= tolerance);
        if holds {
            j += 1;
        } else {
            anchor = j - 1;
            keep.push(anchor);
            j = anchor + 2;
        }
    }
    keep.push(pts.len() - 1);
    keep
}

/// How a stroke's samples are thinned into a chain of seeds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Simplify {
    /// Ramer-Douglas-Peucker, as spike 018 fits: the fewest seeds, but each
    /// new sample can move every earlier one.
    #[default]
    Rdp,
    /// `simplify_streaming`: a few more seeds, and a stroke's early seeds
    /// never move as it continues. For growing while drawing.
    Streaming,
}

impl Simplify {
    pub fn run(self, pts: &[V3], tolerance: f64) -> Vec<usize> {
        match self {
            Simplify::Rdp => simplify(pts, tolerance),
            Simplify::Streaming => simplify_streaming(pts, tolerance),
        }
    }
}

/// How strokes are fitted.
#[derive(Clone, Debug)]
pub struct FitOptions {
    /// Largest distance from a drawn sample to its fitted chain, in world
    /// units. 0.05 is about one surface voxel; 0.18 flattened a curved trunk
    /// into one straight seed (spike 018).
    pub tolerance: f64,
    /// Seed radius per unit of pressure weight.
    pub radius: f64,
    pub min_radius: f64,
    /// How near a rust stroke's end must be to a stem to join it.
    pub knot_reach: f64,
    /// Keep every Nth clay sample as an attractor.
    pub mass_every: usize,
    pub mass_weight: f64,
    pub rules: RuleOverrides,
    pub simplify: Simplify,
    /// The description's fanout: more seeds than this can't grow. 64 is
    /// spike 018's; a drawing that keeps going wants far more.
    pub fanout: u64,
}

impl Default for FitOptions {
    fn default() -> Self {
        FitOptions {
            tolerance: 0.05,
            radius: 0.32,
            min_radius: 0.035,
            knot_reach: 1.2,
            mass_every: 6,
            mass_weight: 0.25,
            rules: RuleOverrides {
                branching: Some(vec![2, 3, 2, 2, 2, 2]),
                len_ratio: Some(0.66),
                spread: Some(0.85),
                repel: Some(1.0),
                ..Default::default()
            },
            simplify: Simplify::Rdp,
            fanout: 64,
        }
    }
}

/// What the fitter made of a drawing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FitReport {
    pub strokes: usize,
    pub samples: usize,
    #[serde(rename = "byRole")]
    pub by_role: BTreeMap<Role, usize>,
    pub seeds: usize,
    pub knots: usize,
    pub attractors: usize,
}

/// Fits ended strokes into a description the grower can expand.
pub fn fit_strokes(actions: &[Action], opts: &FitOptions) -> Result<(Description, FitReport), String> {
    let strokes = read_actions(actions)?;
    let mut seeds: Vec<SeedSpec> = Vec::new();
    let mut attractors = Vec::new();
    // A rust stroke's two ends and its mean pressure weight.
    let mut knot_strokes: Vec<(V3, V3, f64)> = Vec::new();
    let mut fit = FitReport { strokes: strokes.len(), ..Default::default() };

    for s in &strokes {
        let role = s.role();
        *fit.by_role.entry(role).or_default() += 1;
        fit.samples += s.samples.len();
        let pts = s.points();
        if pts.len() < 2 {
            continue;
        }
        match role {
            Role::Mass => {
                for (i, &(p, w)) in pts.iter().enumerate() {
                    if i % opts.mass_every == 0 {
                        attractors.push(Attractor { p, w: Some(opts.mass_weight * w) });
                    }
                }
            }
            Role::Knot => {
                let w = pts.iter().fold(0.0, |m, q| m + q.1) / pts.len() as f64;
                knot_strokes.push((pts[0].0, pts[pts.len() - 1].0, w));
            }
            Role::Stem | Role::Anchor => {
                let positions: Vec<V3> = pts.iter().map(|q| q.0).collect();
                let kept = opts.simplify.run(&positions, opts.tolerance);
                for k in 0..kept.len().saturating_sub(1) {
                    let (ia, ib) = (kept[k], kept[k + 1]);
                    let (a, b) = (pts[ia].0, pts[ib].0);
                    let d = sub(b, a);
                    let l = length(d);
                    if l == 0.0 {
                        continue;
                    }
                    let mut wsum = 0.0;
                    for q in &pts[ia..=ib] {
                        wsum += q.1;
                    }
                    let w = wsum / (ib - ia + 1) as f64;
                    seeds.push(SeedSpec {
                        id: format!("s{}.{k}", s.id),
                        start: a,
                        dir: mul(d, 1.0 / l),
                        len: l,
                        radius: Some(opts.min_radius.max(opts.radius * w)),
                        kind: None,
                        grow: Some(role != Role::Anchor),
                        stroke: Some(s.id),
                    });
                }
            }
        }
    }

    // A rust stroke joins the stems nearest its two ends (seed order on ties).
    let stems: Vec<&SeedSpec> = seeds.iter().filter(|x| x.grow == Some(true)).collect();
    let nearest = |p: V3| {
        let mut best = None;
        let mut bd = opts.knot_reach;
        for x in &stems {
            let d = dist_to_segment(p, x.start, add(x.start, mul(x.dir, x.len)));
            if d < bd {
                bd = d;
                best = Some(*x);
            }
        }
        best
    };
    let mut knots = Vec::new();
    for &(from, to, w) in &knot_strokes {
        let (Some(a), Some(b)) = (nearest(from), nearest(to)) else { continue };
        if a.stroke == b.stroke {
            continue;
        }
        // Every seed of each joined stroke feels the other stroke's nearest seed.
        for (joined, other) in [(a, b), (b, a)] {
            for x in stems.iter().filter(|y| y.stroke == joined.stroke) {
                knots.push(Knot { from: x.id.clone(), to: other.id.clone(), kind: KnotKind::Attract, w: Some(1.6 * w + 0.4) });
            }
        }
    }

    fit.seeds = seeds.len();
    fit.knots = knots.len();
    fit.attractors = attractors.len();
    let description = Description { seeds, knots, attractors, rules: opts.rules.clone(), fanout: Some(opts.fanout) };
    Ok((description, fit))
}

/// Spike 018's synthetic pen sessions as action lists, for demos: `sapling`
/// (a trunk, two limbs, a ground line, mass above and a rust knot, all on
/// one plane) and `lantern` (stems on two planes inside a ring).
pub fn demo_session(name: &str) -> Option<Vec<Action>> {
    let text = match name {
        "sapling" => include_str!("../demo/sapling.json"),
        "lantern" => include_str!("../demo/lantern.json"),
        _ => return None,
    };
    Some(serde_json::from_str(text).expect("demo sessions parse"))
}

/// data-drawing's four brush presets (`sim/include/ddsim/presets.hpp`), with
/// the identity pressure curve: ink 1, rust 2, clay 3, lead 4.
pub fn preset_brushes() -> Vec<Action> {
    let curve: Vec<i64> = (0..17).map(|i| if i == 16 { 65535 } else { i * 4096 }).collect();
    [(1, "ink", 4294967296, 3221225472, 2147483648), (2, "rust", 17179869184, 3865470566, 1932735283), (3, "clay", 68719476736, 4724464025, 1717986918), (4, "lead", 274877906944, 5583457485, 1503238553)]
        .into_iter()
        .map(|(id, description, mass_raw, radius_raw, spacing_raw)| Action::DefineBrush {
            brush_version_id: id,
            description: description.into(),
            mass_raw,
            radius_raw,
            spacing_raw,
            curve: curve.clone(),
        })
        .collect()
}
