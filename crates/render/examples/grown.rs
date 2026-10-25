//! Renders spike 018's drawn sessions, fitted, grown and surfaced by
//! `tapestry-grow`, to PNGs with no window.
//!
//!     cargo run --release -p tapestry-render --example grown -- [out-dir]

use glam::Vec3;
use tapestry_grow::strokes::{Action, FitOptions};
use tapestry_grow::surface::{SurfaceOptions, mesh};
use tapestry_grow::{expand, views::fit_session};
use tapestry_render::{Camera, MeshInput, MeshRenderer};

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "snapshots".into()));
    std::fs::create_dir_all(&out).unwrap();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("no GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();

    let golden: serde_json::Value = serde_json::from_str(include_str!("../../grow/tests/strokes.json")).unwrap();
    let mut renderer = MeshRenderer::new(&device, &queue);
    for (name, session) in golden["sessions"].as_object().unwrap() {
        let actions: Vec<Action> = serde_json::from_value(session["actions"].clone()).unwrap();
        let fit = fit_session(&actions, &FitOptions::default(), 0.1).unwrap();
        let growth = expand(&fit.description, 4).unwrap();
        let m = mesh(growth.all(), &SurfaceOptions { cell: 0.05, normals: true, ..Default::default() });
        let positions: Vec<f32> = m.positions.iter().map(|&x| x as f32).collect();
        renderer.set_meshes(
            &device,
            &queue,
            &[MeshInput { positions: &positions, normals: m.normals.as_ref().unwrap(), indices: &m.indices, color: [0.32, 0.24, 0.16, 1.0], uvs: None }],
        );
        let camera = Camera { eye: Vec3::new(5.5, 4.5, 8.0), target: Vec3::new(0.0, 2.6, 0.0), fov_y: 45f32.to_radians() };
        renderer.render(&device, &queue, [960, 720], &camera);
        let ([w, h], pixels) = renderer.read_pixels(&device, &queue).unwrap();
        let path = out.join(format!("{name}.png"));
        let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut png = png::Encoder::new(file, w, h);
        png.set_color(png::ColorType::Rgba);
        png.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        png.write_header().unwrap().write_image_data(&pixels).unwrap();
        println!("{} ({} triangles)", path.display(), m.triangle_count());
    }
}
