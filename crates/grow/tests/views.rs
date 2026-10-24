//! Multi-view fusion against spikes 019c and 020.
//!
//! `views.json` was written by running the spikes' `fuse.mjs`,
//! `multiview.mjs`, `group.mjs` and `session.mjs` in Node 24 on drawn views
//! of known 3D curves (helix, hook, uneven), each view with a human's slow
//! drift. It holds the action lists, the true curves (600 samples each) and
//! what the spikes made of them.

#![allow(clippy::needless_range_loop)]

use serde_json::Value;
use sha2::{Digest, Sha256};
use tapestry_grow::strokes::{Action, FitOptions, FitReport, Stroke, read_actions};
use tapestry_grow::views::{FusedStem, fit_session, fuse_two, fuse_views, group_strokes, pair_strokes};
use tapestry_grow::{canonical, expand};

fn golden() -> Value {
    serde_json::from_str(include_str!("views.json")).unwrap()
}

fn strokes(v: &Value) -> Vec<Stroke> {
    let actions: Vec<Action> = serde_json::from_value(v["actions"].clone()).unwrap();
    read_actions(&actions).unwrap()
}

fn v3(v: &Value) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}

fn same(a: f64, b: f64, at: &str) {
    assert!(a.to_bits() == b.to_bits(), "{at}: {a} vs {b}");
}

/// Bit for bit when `exact`, else within 1e-12. The port is exact wherever
/// every view has full weight. A view outside the drawing tolerance gets
/// `(t/r)^4`, which V8 computes with fdlibm's `pow` and the port as
/// `(x*x)*(x*x)`: the weight can differ in its last bit, and the points by
/// about 1e-17.
fn same_fused(got: &FusedStem, want: &Value, at: &str) {
    same_fused_within(got, want, at, true)
}

fn same_fused_within(got: &FusedStem, want: &Value, at: &str, exact: bool) {
    let same = |a: f64, b: f64, at: &str| {
        if exact {
            same(a, b, at)
        } else {
            assert!((a - b).abs() <= 1e-12, "{at}: {a} vs {b}")
        }
    };
    let pts = want["points"].as_array().unwrap();
    assert_eq!(got.points.len(), pts.len(), "{at}: point count");
    for (k, (q, w)) in got.points.iter().zip(pts).enumerate() {
        let p = v3(&w["p"]);
        for i in 0..3 {
            same(q.0[i], p[i], &format!("{at} point {k}"));
        }
        same(q.1, w["w"].as_f64().unwrap(), &format!("{at} weight {k}"));
    }
    // The spike rounds what it reports: residuals to 4 places, weights to 3.
    for (v, w) in got.views.iter().zip(want["views"].as_array().unwrap()) {
        assert_eq!(v.id as u64, w["id"].as_u64().unwrap(), "{at}");
        assert_eq!(format!("{:.4}", v.residual), format!("{:.4}", w["residual"].as_f64().unwrap()), "{at}: view {} residual", v.id);
        assert_eq!(format!("{:.3}", v.weight), format!("{:.3}", w["weight"].as_f64().unwrap()), "{at}: view {} weight", v.id);
    }
}

/// Mean distance from the fused points to the true curve.
fn error(got: &FusedStem, truth: &Value) -> f64 {
    let truth: Vec<[f64; 3]> = truth.as_array().unwrap().iter().map(v3).collect();
    let d = |p: [f64; 3]| {
        truth
            .windows(2)
            .map(|s| tapestry_grow::strokes::dist_to_segment(p, s[0], s[1]))
            .fold(f64::INFINITY, f64::min)
    };
    got.points.iter().map(|q| d(q.0)).sum::<f64>() / got.points.len() as f64
}

#[test]
fn fuses_one_to_five_views_like_the_spike() {
    let g = golden();
    for (name, c) in g["views"].as_object().unwrap() {
        let all = strokes(c);
        for n in 2..=5usize {
            let views: Vec<&Stroke> = all[..n].iter().collect();
            let got = fuse_views(&views, 0.1).unwrap();
            same_fused(&got, &c["fused"][n.to_string()], &format!("{name} {n} views"));
        }
    }
}

#[test]
fn more_views_mean_less_error() {
    let g = golden();
    let mut by_count = [0.0; 6];
    for c in g["views"].as_object().unwrap().values() {
        let all = strokes(c);
        for n in 2..=5usize {
            let views: Vec<&Stroke> = all[..n].iter().collect();
            by_count[n] += error(&fuse_views(&views, 0.1).unwrap(), &c["truth"]) / 3.0;
        }
    }
    // Spike 020: 0.060 with two views down to 0.035 with five.
    assert!(by_count[2] < 0.08, "two views: {}", by_count[2]);
    assert!(by_count[5] < by_count[2] * 0.8, "two views {} vs five {}", by_count[2], by_count[5]);
}

#[test]
fn a_sloppy_view_barely_counts() {
    let g = golden();
    let s = &g["sloppy"];
    let all = strokes(s);
    let views: Vec<&Stroke> = all.iter().collect();
    let got = fuse_views(&views, 0.1).unwrap();
    same_fused_within(&got, &s["fused"], "sloppy", false);
    let sloppy = got.views.iter().find(|v| v.id == 4).unwrap();
    assert!(sloppy.weight < 0.05, "the 5x-drift view kept {} of the weight", sloppy.weight);
}

#[test]
fn two_oblique_planes_are_enough() {
    let g = golden();
    let o = &g["oblique"];
    let all = strokes(o);
    let views: Vec<&Stroke> = all.iter().collect();
    let got = fuse_views(&views, 0.1).unwrap();
    same_fused(&got, &o["fused"], "oblique");
    // Spike 020: a 45° plane and a 30° tilt alone give 0.08-0.13, because
    // shallow planes condition depth less well. Adding a side view fixes it.
    let e = error(&got, &o["truth"]);
    assert!(e < 0.14, "oblique pair error {e}");
}

#[test]
fn pairs_and_two_view_fusion_match_019c() {
    let g = golden();
    let all = strokes(&g["grouping"]);
    let refs: Vec<&Stroke> = all.iter().collect();
    let pairs = pair_strokes(&refs);
    let want = g["pairs"].as_array().unwrap();
    assert_eq!(pairs.len(), want.len());
    for (p, w) in pairs.iter().zip(want) {
        assert_eq!((p.a as u64, p.b as u64), (w["a"].as_u64().unwrap(), w["b"].as_u64().unwrap()));
        same(p.mismatch, w["mismatch"].as_f64().unwrap(), "mismatch");
        let a = all.iter().find(|s| s.id == p.a).unwrap();
        let b = all.iter().find(|s| s.id == p.b).unwrap();
        let f = fuse_two(a, b).unwrap();
        let pts = w["fused"].as_array().unwrap();
        assert_eq!(f.points.len(), pts.len());
        for (q, w) in f.points.iter().zip(pts) {
            let w = v3(w);
            for i in 0..3 {
                same(q.0[i], w[i], &format!("pair {}+{}", p.a, p.b));
            }
        }
    }
}

#[test]
fn strokes_drawn_in_any_order_group_into_their_stems() {
    let g = golden();
    let gr = &g["grouping"];
    let groups = group_strokes(&strokes(gr), 0.3, 0.1);
    let want: Vec<Vec<u32>> = serde_json::from_value(gr["groups"].clone()).unwrap();
    assert_eq!(groups, want);
    // Views 1, 4, 6, 8 drew the helix and 2, 3, 5, 7 the hook; 20 is alone.
    assert_eq!(want, vec![vec![1, 4, 6, 8], vec![2, 3, 5, 7], vec![20]]);
}

#[test]
fn a_session_fits_and_grows_like_the_spike() {
    let g = golden();
    let gr = &g["grouping"];
    let actions: Vec<Action> = serde_json::from_value(gr["actions"].clone()).unwrap();
    let got = fit_session(&actions, &FitOptions::default(), 0.1).unwrap();
    let want = &gr["description"];
    let seeds = want["seeds"].as_array().unwrap();
    assert_eq!(got.description.seeds.len(), seeds.len());
    for (s, w) in got.description.seeds.iter().zip(seeds) {
        assert_eq!(s.id, w["id"].as_str().unwrap());
        for i in 0..3 {
            same(s.start[i], v3(&w["start"])[i], &s.id);
            same(s.dir[i], v3(&w["dir"])[i], &s.id);
        }
        same(s.len, w["len"].as_f64().unwrap(), &s.id);
        same(s.radius.unwrap(), w["radius"].as_f64().unwrap(), &s.id);
    }
    let mut fit: Value = gr["fit"].clone();
    assert_eq!(fit["stems"].as_u64().unwrap() as usize, got.stems.len());
    fit.as_object_mut().unwrap().remove("stems");
    assert_eq!(got.fit, serde_json::from_value::<FitReport>(fit).unwrap());

    let growth = expand(&got.description, 4).unwrap();
    let (ids, buf) = canonical(&growth);
    assert_eq!(ids.len() as u64, gr["vectors_l4"].as_u64().unwrap());
    let hash: String = Sha256::digest(&buf).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hash, gr["sha256_l4"].as_str().unwrap());
}

