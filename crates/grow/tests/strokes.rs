//! The stroke fitter against spike 018.
//!
//! `strokes.json` was written by running the spike's `strokes.mjs` and
//! `sessions.mjs` in Node 24: each synthetic pen session's action list, the
//! description the spike fitted from it, its fit report, and the SHA-256 of
//! the vectors grown from that description to level 4.

use serde_json::Value;
use sha2::{Digest, Sha256};
use tapestry_grow::strokes::{Action, FitOptions, FitReport, Role, dist_to_segment, fit_strokes, read_actions};
use tapestry_grow::{canonical, expand};

fn golden() -> Value {
    serde_json::from_str(include_str!("strokes.json")).unwrap()
}

fn sessions() -> Vec<(String, Vec<Action>, Value)> {
    let g = golden();
    g["sessions"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, s)| (name.clone(), serde_json::from_value(s["actions"].clone()).unwrap(), s.clone()))
        .collect()
}

/// JSON equality with every number compared as f64: the spike writes `0`
/// where Rust writes `0.0`.
fn same(a: &Value, b: &Value, at: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => assert_eq!(x.as_f64(), y.as_f64(), "{at}"),
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{at}: length");
            for (i, (x, y)) in x.iter().zip(y).enumerate() {
                same(x, y, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            let mut kx: Vec<_> = x.keys().collect();
            let mut ky: Vec<_> = y.keys().collect();
            kx.sort();
            ky.sort();
            assert_eq!(kx, ky, "{at}: keys");
            for (k, v) in x {
                same(v, &y[k], &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(a, b, "{at}"),
    }
}

#[test]
fn fits_the_same_description_as_the_spike() {
    for (name, actions, want) in sessions() {
        let (desc, fit) = fit_strokes(&actions, &FitOptions::default()).unwrap();
        same(&serde_json::to_value(&desc).unwrap(), &want["description"], &name);
        let want_fit: FitReport = serde_json::from_value(want["fit"].clone()).unwrap();
        assert_eq!(fit, want_fit, "{name}");
    }
}

#[test]
fn grows_the_same_vectors_as_the_spike() {
    for (name, actions, want) in sessions() {
        let (desc, _) = fit_strokes(&actions, &FitOptions::default()).unwrap();
        let growth = expand(&desc, 4).unwrap();
        let (ids, buf) = canonical(&growth);
        assert_eq!(ids.len() as u64, want["vectors_l4"].as_u64().unwrap(), "{name}");
        let hash: String = Sha256::digest(&buf).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hash, want["sha256_l4"].as_str().unwrap(), "{name}");
    }
}

#[test]
fn a_coarse_tolerance_flattens_the_drawing() {
    for (name, actions, want) in sessions() {
        let opts = FitOptions { tolerance: 0.18, ..Default::default() };
        let (desc, _) = fit_strokes(&actions, &opts).unwrap();
        assert_eq!(desc.seeds.len() as u64, want["coarse_seeds"].as_u64().unwrap(), "{name}");
    }
}

#[test]
fn every_drawn_sample_stays_within_tolerance_of_its_chain() {
    for (name, actions, _) in sessions() {
        let opts = FitOptions::default();
        let (desc, _) = fit_strokes(&actions, &opts).unwrap();
        for s in read_actions(&actions).unwrap() {
            if !matches!(s.role(), Role::Stem | Role::Anchor) {
                continue;
            }
            let chain: Vec<_> = desc.seeds.iter().filter(|x| x.stroke == Some(s.id)).collect();
            for smp in &s.samples {
                let p = s.point(smp);
                let best = chain
                    .iter()
                    .map(|x| {
                        let e = [0, 1, 2].map(|i| x.start[i] + x.dir[i] * x.len);
                        dist_to_segment(p, x.start, e)
                    })
                    .fold(f64::INFINITY, f64::min);
                assert!(best <= opts.tolerance, "{name}: stroke {} sample {} is {best} from its chain", s.id, smp.index);
            }
        }
    }
}

#[test]
fn adding_a_stroke_keeps_every_earlier_seed() {
    let extra: Vec<Action> = serde_json::from_value(golden()["extra"].clone()).unwrap();
    for (name, actions, _) in sessions() {
        let (before, _) = fit_strokes(&actions, &FitOptions::default()).unwrap();
        let mut more = actions.clone();
        more.extend(extra.iter().cloned());
        let (after, _) = fit_strokes(&more, &FitOptions::default()).unwrap();
        assert!(after.seeds.len() > before.seeds.len(), "{name}: the extra stroke added nothing");
        for s in &before.seeds {
            let t = after.seeds.iter().find(|x| x.id == s.id).unwrap_or_else(|| panic!("{name}: {} vanished", s.id));
            assert_eq!(serde_json::to_string(s).unwrap(), serde_json::to_string(t).unwrap(), "{name}: {}", s.id);
        }
    }
}

#[test]
fn actions_survive_json() {
    for (name, actions, want) in sessions() {
        same(&serde_json::to_value(&actions).unwrap(), &want["actions"], &name);
    }
}

#[test]
fn an_unfinished_stroke_is_not_fitted() {
    let (_, actions, _) = sessions().remove(0);
    let last = actions.iter().rposition(|a| matches!(a, Action::StrokeEnd { .. })).unwrap();
    let mut open = actions.clone();
    open.remove(last);
    assert_eq!(read_actions(&open).unwrap().len() + 1, read_actions(&actions).unwrap().len());
}

#[test]
fn demo_sessions_and_preset_brushes_are_the_spikes() {
    let g = golden();
    for name in ["sapling", "lantern"] {
        let demo = tapestry_grow::strokes::demo_session(name).unwrap();
        same(&serde_json::to_value(&demo).unwrap(), &g["sessions"][name]["actions"], name);
        let brushes: Vec<Action> = demo.iter().filter(|a| matches!(a, Action::DefineBrush { .. })).cloned().collect();
        assert_eq!(brushes, tapestry_grow::strokes::preset_brushes(), "{name}");
    }
}

#[test]
fn streaming_fit_keeps_every_sample_close_and_never_moves_a_prefix() {
    use tapestry_grow::strokes::{Simplify, simplify_streaming};
    for (name, actions, _) in sessions() {
        let opts = FitOptions { simplify: Simplify::Streaming, ..Default::default() };
        let (desc, _) = fit_strokes(&actions, &opts).unwrap();
        for s in read_actions(&actions).unwrap() {
            if !matches!(s.role(), Role::Stem | Role::Anchor) {
                continue;
            }
            let pts: Vec<[f64; 3]> = s.points().iter().map(|q| q.0).collect();
            // Every sample stays within tolerance of its chain.
            let chain: Vec<_> = desc.seeds.iter().filter(|x| x.stroke == Some(s.id)).collect();
            for p in &pts {
                let best = chain
                    .iter()
                    .map(|x| dist_to_segment(*p, x.start, [0, 1, 2].map(|i| x.start[i] + x.dir[i] * x.len)))
                    .fold(f64::INFINITY, f64::min);
                assert!(best <= opts.tolerance, "{name}: stroke {} sample is {best} away", s.id);
            }
            // What a prefix keeps, the whole stroke keeps too, except the
            // prefix's open end.
            let whole = simplify_streaming(&pts, opts.tolerance);
            for n in (3..pts.len()).step_by(7) {
                let part = simplify_streaming(&pts[..n], opts.tolerance);
                let closed = &part[..part.len() - 1];
                assert_eq!(&whole[..closed.len()], closed, "{name}: stroke {} prefix {n}", s.id);
            }
        }
    }
}

#[test]
fn a_fanout_beyond_64_grows_more_seeds() {
    use tapestry_grow::expand;
    let (_, actions, _) = sessions().remove(0);
    let mut many = actions.clone();
    // The sapling's trunk drawn again 40 times, side by side: hundreds of seeds.
    let trunk: Vec<Action> = actions.iter().filter(|a| matches!(a, Action::StrokeBegin { stroke_id: 1, .. } | Action::StrokeSamples { stroke_id: 1, .. } | Action::StrokeEnd { stroke_id: 1, .. })).cloned().collect();
    for k in 0..40u32 {
        for a in &trunk {
            let mut a = a.clone();
            match &mut a {
                Action::StrokeBegin { stroke_id, plane, .. } => {
                    *stroke_id = 100 + k;
                    plane[0] += (k as i64 + 1) * 3 * 65536;
                }
                Action::StrokeSamples { stroke_id, .. } | Action::StrokeEnd { stroke_id, .. } => *stroke_id = 100 + k,
                Action::DefineBrush { .. } => {}
            }
            many.push(a);
        }
    }
    let (narrow, _) = fit_strokes(&many, &FitOptions::default()).unwrap();
    assert!(narrow.seeds.len() > 64);
    assert!(expand(&narrow, 2).is_err(), "fanout 64 refuses {} seeds", narrow.seeds.len());
    let (wide, _) = fit_strokes(&many, &FitOptions { fanout: 1 << 16, ..Default::default() }).unwrap();
    let g = expand(&wide, 4).unwrap();
    assert!(g.all().count() > 1000);
}
