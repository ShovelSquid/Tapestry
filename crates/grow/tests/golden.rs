//! The port against spike 015, plus the spike's own three claims.
//!
//! `golden.json` was written by running the spike's `gen.mjs` in Node 24 on
//! its three presets: the SHA-256 of the canonical bytes at levels 0-6, and
//! a regional expansion at level 5. Matching them means Rust and V8 grow the
//! same object, bit for bit.

use std::collections::HashMap;

use serde_json::Value;
use sha2::{Digest, Sha256};
use tapestry_grow::{Description, Growth, Options, Vector, canonical, expand, expand_region, expand_where};

fn golden() -> Value {
    serde_json::from_str(include_str!("golden.json")).unwrap()
}

fn presets() -> Vec<(String, Description)> {
    let g = golden();
    g["presets"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, d)| (name.clone(), serde_json::from_value(d.clone()).unwrap()))
        .collect()
}

fn sha(growth: &Growth) -> String {
    let (_, buf) = canonical(growth);
    Sha256::digest(&buf).iter().map(|b| format!("{b:02x}")).collect()
}

fn bits_equal(a: &Vector, b: &Vector) -> bool {
    let same = |x: f64, y: f64| x.to_bits() == y.to_bits();
    (0..3).all(|i| same(a.start[i], b.start[i]) && same(a.dir[i], b.dir[i]))
        && same(a.len, b.len)
        && same(a.radius, b.radius)
}

fn by_id(g: &Growth) -> HashMap<&str, &Vector> {
    g.all().map(|v| (v.id.as_str(), v)).collect()
}

#[test]
fn matches_the_spike_at_every_level() {
    let g = golden();
    for (name, desc) in presets() {
        for level in 0..=6u32 {
            let want = &g["expand"][&name][level.to_string()];
            let got = expand(&desc, level).unwrap();
            assert_eq!(got.all().count() as u64, want["vectors"].as_u64().unwrap(), "{name} L{level} count");
            assert_eq!(sha(&got), want["sha256"].as_str().unwrap(), "{name} L{level} hash");
        }
    }
}

#[test]
fn regional_growth_matches_the_spike() {
    let g = golden();
    for (name, desc) in presets() {
        let r = &g["region"][&name];
        let center: [f64; 3] = serde_json::from_value(r["center"].clone()).unwrap();
        let radius = r["radius"].as_f64().unwrap();
        let got = expand_region(&desc, 5, center, radius).unwrap();
        assert_eq!(got.all().count() as u64, r["vectors"].as_u64().unwrap(), "{name} region count");
        assert_eq!(sha(&got), r["sha256"].as_str().unwrap(), "{name} region hash");
    }
}

#[test]
fn grid_agrees_with_brute_force() {
    for (name, desc) in presets() {
        let brute = expand_where(&desc, 5, |_, _| true, Options { brute: true, ..Default::default() }).unwrap();
        assert_eq!(sha(&brute), sha(&expand(&desc, 5).unwrap()), "{name}");
    }
}

#[test]
fn visiting_order_changes_nothing() {
    for (name, desc) in presets() {
        let fwd = expand(&desc, 5).unwrap();
        let rev = expand_where(&desc, 5, |_, _| true, Options { reverse: true, ..Default::default() }).unwrap();
        let rev = by_id(&rev);
        assert!(fwd.all().all(|v| rev.get(v.id.as_str()).is_some_and(|w| bits_equal(v, w))), "{name}");
    }
}

#[test]
fn growing_further_never_moves_what_was_grown() {
    for (name, desc) in presets() {
        for n in 0..5 {
            let small = expand(&desc, n).unwrap();
            let big = expand(&desc, n + 1).unwrap();
            let big = by_id(&big);
            for v in small.all() {
                assert!(big.get(v.id.as_str()).is_some_and(|w| bits_equal(v, w)), "{name}: {} moved at L{}", v.id, n + 1);
            }
        }
    }
}

#[test]
fn a_region_grown_alone_equals_the_whole_there() {
    for (name, desc) in presets() {
        let whole = expand(&desc, 5).unwrap();
        let leaves = &whole.levels[5];
        let probe = &leaves[leaves.len() / 3];
        let center = probe.end();
        let radius = probe.len * 3.0;
        let region = expand_region(&desc, 5, center, radius).unwrap();
        let region = by_id(&region);
        let mut inside = 0;
        for v in whole.all() {
            let d = [v.start[0] - center[0], v.start[1] - center[1], v.start[2] - center[2]];
            if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= radius {
                inside += 1;
                assert!(region.get(v.id.as_str()).is_some_and(|w| bits_equal(v, w)), "{name}: {}", v.id);
            }
        }
        assert!(inside > 0, "{name}: the probe sphere is empty");
        assert!(region.len() < whole.all().count(), "{name}: the region grew everything");
    }
}

#[test]
fn a_description_survives_json() {
    for (name, desc) in presets() {
        let back: Description = serde_json::from_str(&serde_json::to_string(&desc).unwrap()).unwrap();
        assert_eq!(sha(&expand(&back, 4).unwrap()), sha(&expand(&desc, 4).unwrap()), "{name}");
    }
}

#[test]
fn growing_into_the_form_ends_at_the_form() {
    use tapestry_grow::stage;
    for (name, desc) in presets() {
        let g = expand(&desc, 4).unwrap();
        // The last stage is the whole object.
        let last = stage(&g, |_| false, 4, 1.0);
        assert_eq!(last.len(), g.all().count(), "{name}");
        assert!(last.iter().zip(g.all()).all(|(a, b)| bits_equal(a, b)), "{name}");
        // Midway, a level's vectors start where they will and are shorter.
        let mid = stage(&g, |_| false, 2, 0.5);
        let whole = by_id(&g);
        for v in &mid {
            let w = whole[v.id.as_str()];
            assert_eq!(v.start, w.start, "{name}: {} moved", v.id);
            if v.level == 2 {
                assert!((v.len - w.len * 0.5).abs() < 1e-12, "{name}: {}", v.id);
            } else {
                assert!(v.level < 2 && bits_equal(v, w), "{name}: {}", v.id);
            }
        }
        // Settled vectors are whole from the start.
        let early = stage(&g, |v| v.seed == desc.seeds[0].id, 0, 0.0);
        assert!(early.iter().all(|v| v.seed == desc.seeds[0].id), "{name}");
        assert_eq!(early.len(), g.all().filter(|v| v.seed == desc.seeds[0].id).count(), "{name}");
    }
}

#[test]
fn staging_by_vector_matches_staging_by_level() {
    use tapestry_grow::{stage, stage_with};
    for (name, desc) in presets() {
        let g = expand(&desc, 4).unwrap();
        let by_level = stage(&g, |_| false, 3, 0.4);
        let by_vector = stage_with(&g, |v| match v.level {
            l if l < 3 => 1.0,
            3 => 0.4,
            _ => 0.0,
        });
        assert_eq!(by_level, by_vector, "{name}");
    }
}
