//! The mesher against spike 017.
//!
//! `surface.json` was written by running the spike's `fast.mjs` in Node 24:
//! the SHA-256 of each mesh's positions (f64) then indices (u32), for the
//! three presets at levels 3 and 4 (whole, and a sphere of radius 0.8), the
//! two pen sessions of spike 018, gradient normals at level 2, and the
//! spike's negative control (a band too thin to hold the surface).

use serde_json::Value;
use sha2::{Digest, Sha256};
use tapestry_grow::strokes::{Action, FitOptions, fit_strokes};
use tapestry_grow::surface::{Mesh, SurfaceOptions, mesh};
use tapestry_grow::{Description, expand};

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(m: &Mesh) -> String {
    let mut h = Sha256::new();
    for x in &m.positions {
        h.update(x.to_le_bytes());
    }
    for i in &m.indices {
        h.update(i.to_le_bytes());
    }
    hex(h.finalize())
}

fn check(m: &Mesh, want: &Value, at: &str) {
    assert_eq!(m.vertex_count() as u64, want["vertices"].as_u64().unwrap(), "{at}: vertices");
    assert_eq!(m.triangle_count() as u64, want["triangles"].as_u64().unwrap(), "{at}: triangles");
    assert_eq!(m.stats.bricks_kept as u64, want["stats"]["bricksKept"].as_u64().unwrap(), "{at}: bricks kept");
    assert_eq!(m.stats.crossing_cells as u64, want["stats"]["crossingCells"].as_u64().unwrap(), "{at}: crossing cells");
    assert_eq!(hash(m), want["sha256"].as_str().unwrap(), "{at}: hash");
    assert_eq!(m.is_watertight(), want["watertight"].as_bool().unwrap(), "{at}: watertight");
}

fn presets() -> Vec<(String, Description)> {
    let g = json(include_str!("golden.json"));
    g["presets"].as_object().unwrap().iter().map(|(n, d)| (n.clone(), serde_json::from_value(d.clone()).unwrap())).collect()
}

#[test]
fn meshes_the_presets_like_the_spike() {
    let g = json(include_str!("surface.json"));
    for (name, desc) in presets() {
        for level in [3u32, 4] {
            let want = &g["presets"][&name][level.to_string()];
            let growth = expand(&desc, level).unwrap();
            check(&mesh(growth.all(), &SurfaceOptions::default()), &want["whole"], &format!("{name} L{level}"));
            assert!(want["whole"]["watertight"].as_bool().unwrap());

            let r = &want["region"];
            let center: [f64; 3] = serde_json::from_value(r["center"].clone()).unwrap();
            let opts = SurfaceOptions { region: Some((center, r["radius"].as_f64().unwrap())), ..Default::default() };
            check(&mesh(growth.all(), &opts), r, &format!("{name} L{level} region"));
        }
    }
}

#[test]
fn gradient_normals_match_the_spike() {
    let g = json(include_str!("surface.json"));
    for (name, desc) in presets() {
        let growth = expand(&desc, 2).unwrap();
        let m = mesh(growth.all(), &SurfaceOptions { normals: true, ..Default::default() });
        let normals = m.normals.unwrap();
        assert_eq!(normals.len(), m.positions.len());
        let bytes: Vec<u8> = normals.iter().flat_map(|x| x.to_le_bytes()).collect();
        assert_eq!(hex(Sha256::digest(&bytes)), g["presets"][&name]["normals_l2"].as_str().unwrap(), "{name}");
    }
}

#[test]
fn meshes_drawn_sessions_like_the_spike() {
    let g = json(include_str!("surface.json"));
    let s = json(include_str!("strokes.json"));
    for (name, session) in s["sessions"].as_object().unwrap() {
        let actions: Vec<Action> = serde_json::from_value(session["actions"].clone()).unwrap();
        let (desc, _) = fit_strokes(&actions, &FitOptions::default()).unwrap();
        let growth = expand(&desc, 4).unwrap();
        let m = mesh(growth.all(), &SurfaceOptions { cell: 0.05, ..Default::default() });
        check(&m, &g["sessions"][name], name);
        assert!(m.is_watertight(), "{name}");
    }
}

#[test]
fn a_band_too_thin_loses_the_surface() {
    // The negative control: if this matched the whole mesh, the band test
    // would be proving nothing.
    let g = json(include_str!("surface.json"));
    let (_, tree) = presets().into_iter().find(|(n, _)| n == "tree").unwrap();
    let growth = expand(&tree, 4).unwrap();
    let thin = mesh(growth.all(), &SurfaceOptions { margin: -3.5, ..Default::default() });
    check(&thin, &g["control"], "control");
    assert_ne!(hash(&thin), g["presets"]["tree"]["4"]["whole"]["sha256"].as_str().unwrap());
}

#[test]
fn a_region_has_the_whole_meshs_vertices() {
    let (_, tree) = presets().into_iter().find(|(n, _)| n == "tree").unwrap();
    let growth = expand(&tree, 4).unwrap();
    let whole = mesh(growth.all(), &SurfaceOptions::default());
    let center = growth.levels[3][10].end();
    let part = mesh(growth.all(), &SurfaceOptions { region: Some((center, 0.8)), ..Default::default() });
    let all: std::collections::HashSet<[u64; 3]> =
        whole.positions.as_chunks::<3>().0.iter().map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]).collect();
    assert!(part.vertex_count() > 0);
    for p in part.positions.as_chunks::<3>().0 {
        assert!(all.contains(&[p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]), "{p:?} is not on the whole mesh");
    }
}
