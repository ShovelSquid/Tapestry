//! Times the pen-up path (fit, grow, surface) on spike 018's sessions, the
//! number that decides whether growing while painting feels live.
//!
//!   cargo run --release -p tapestry-grow --example pen_up

use std::time::Instant;

use tapestry_grow::expand;
use tapestry_grow::strokes::{Action, FitOptions, fit_strokes};
use tapestry_grow::surface::{SurfaceOptions, mesh};

fn main() {
    let golden: serde_json::Value = serde_json::from_str(include_str!("../tests/strokes.json")).unwrap();
    for (name, session) in golden["sessions"].as_object().unwrap() {
        let actions: Vec<Action> = serde_json::from_value(session["actions"].clone()).unwrap();
        let t = Instant::now();
        let (desc, _) = fit_strokes(&actions, &FitOptions::default()).unwrap();
        let fit = t.elapsed();
        let t = Instant::now();
        let growth = expand(&desc, 4).unwrap();
        let grow = t.elapsed();
        let t = Instant::now();
        let m = mesh(growth.all(), &SurfaceOptions { cell: 0.05, normals: true, ..Default::default() });
        let surface = t.elapsed();
        println!(
            "{name}: {} vectors, {} triangles; fit {:.1} ms, grow {:.1} ms, surface {:.1} ms (with normals)",
            growth.all().count(),
            m.triangle_count(),
            fit.as_secs_f64() * 1e3,
            grow.as_secs_f64() * 1e3,
            surface.as_secs_f64() * 1e3,
        );
    }
}
