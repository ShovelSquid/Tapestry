//! An image's regions as a pop-up diorama: each region cut out of the picture
//! and stood at its own depth, puffed from its outline like a pillow, in front
//! of the whole picture as a backdrop.
//!
//! Depth comes from what the region notes say. `depth: 2` in a note's
//! frontmatter places it outright (bigger is nearer). Otherwise relations
//! order it: `- behind [[Hills]]` puts it further back than Hills,
//! `- in front of [[Wall]]` nearer, and `- on [[Table]]` (or "leans on",
//! "stands on", "against") just in front. Regions no relation reaches fall
//! back to size: the bigger a region, the further back, the way a backdrop
//! is bigger than what stands before it.
//!
//! Puffing follows sketch inflation (Teddy, Monster Mash): a point's height
//! grows with its distance from the outline, round like a cross-section of a
//! ball, so a drawn outline reads as a soft solid. Pure geometry; the world
//! pane draws it.

use std::collections::HashMap;

/// A region, as the diorama needs it.
pub struct Shape {
    pub name: String,
    /// Image pixels.
    pub outline: Vec<[f32; 2]>,
    /// (how, other region) from the note.
    pub relations: Vec<(String, String)>,
    /// `depth:` from the frontmatter.
    pub depth: Option<f32>,
}

/// One piece to draw: a region, or the backdrop.
pub struct Piece {
    pub name: String,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    /// Texture coordinates into the picture, 0 to 1.
    pub uvs: Vec<f32>,
    pub indices: Vec<u32>,
    /// Its depth layer: 0 is the backdrop.
    pub layer: f32,
    /// Where its name label floats: over its middle, at its front.
    pub label_at: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// How wide the picture stands, in world units.
    pub width: f32,
    /// World units between depth layers.
    pub spacing: f32,
    /// How round the pieces puff: 0 flat cards, 1 half a ball.
    pub puff: f32,
    /// Height of the picture's centre.
    pub center_y: f32,
}

impl Default for Options {
    fn default() -> Self {
        Options { width: 8.0, spacing: 0.9, puff: 0.35, center_y: 2.5 }
    }
}

/// What a relation's wording says about depth: a constraint
/// `self - other >= gap` (negative gap: `self - other <= -gap`).
fn constraint(how: &str) -> Option<f32> {
    let how = how.trim().to_lowercase();
    if how.contains("behind") || how.contains("beyond") || how.contains("in back of") {
        Some(-1.0)
    } else if how.contains("in front of") || how.contains("before") {
        Some(1.0)
    } else if how == "on" || how.ends_with(" on") || how.contains("against") || how.contains("on top of") {
        Some(0.5)
    } else {
        None
    }
}

/// Depth layers by region name, 1 and up (0 is the backdrop).
pub fn layers(shapes: &[Shape]) -> HashMap<String, f32> {
    // Start from size: the biggest region furthest back.
    let mut by_size: Vec<usize> = (0..shapes.len()).collect();
    by_size.sort_by(|&a, &b| area(&shapes[b].outline).total_cmp(&area(&shapes[a].outline)).then(shapes[a].name.cmp(&shapes[b].name)));
    let mut layer = vec![0.0f32; shapes.len()];
    for (rank, &i) in by_size.iter().enumerate() {
        layer[i] = rank as f32 * 0.25;
    }
    let index: HashMap<&str, usize> = shapes.iter().enumerate().map(|(i, s)| (s.name.as_str(), i)).collect();
    let mut rules: Vec<(usize, usize, f32)> = Vec::new();
    for (i, s) in shapes.iter().enumerate() {
        for (how, other) in &s.relations {
            if let (Some(&j), Some(gap)) = (index.get(other.as_str()), constraint(how))
                && i != j
            {
                rules.push((i, j, gap));
            }
        }
    }
    // Relax until every relation holds; a contradiction (a cycle) stops
    // after one pass per region instead of running away.
    for _ in 0..=shapes.len() {
        let mut moved = false;
        for &(i, j, gap) in &rules {
            if gap > 0.0 && layer[i] < layer[j] + gap {
                layer[i] = layer[j] + gap;
                moved = true;
            } else if gap < 0.0 && layer[i] > layer[j] + gap {
                layer[i] = layer[j] + gap;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    for (i, s) in shapes.iter().enumerate() {
        if let Some(d) = s.depth {
            layer[i] = d;
        }
    }
    let low = layer.iter().copied().fold(f32::INFINITY, f32::min);
    shapes.iter().enumerate().map(|(i, s)| (s.name.clone(), layer[i] - low + 1.0)).collect()
}

/// Polygon area in pixels (unsigned).
pub fn area(poly: &[[f32; 2]]) -> f32 {
    signed_area(poly).abs()
}

fn signed_area(poly: &[[f32; 2]]) -> f32 {
    let n = poly.len();
    (0..n).map(|i| poly[i][0] * poly[(i + 1) % n][1] - poly[(i + 1) % n][0] * poly[i][1]).sum::<f32>() * 0.5
}

/// Drops points closer than `min` to the last kept one, and a closing point
/// that repeats the first.
fn thin(poly: &[[f32; 2]], min: f32) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = Vec::new();
    for &p in poly {
        if out.last().is_none_or(|q| dist(*q, p) >= min) {
            out.push(p);
        }
    }
    while out.len() > 3 && dist(out[0], out[out.len() - 1]) < min {
        out.pop();
    }
    out
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn cross(o: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let (d1, d2, d3) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

/// Ear clipping: triangles as index triples into `poly`, all wound the way
/// `poly` is. A lasso that crosses itself can leave no ear; what remains is
/// then fanned from one corner, which covers it, if not perfectly.
pub fn triangulate(poly: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let ccw = signed_area(poly) > 0.0;
    let convex = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        let z = cross(a, b, c);
        if ccw { z > 0.0 } else { z < 0.0 }
    };
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&k| {
            let (a, b, c) = (left[(k + m - 1) % m], left[k], left[(k + 1) % m]);
            convex(poly[a], poly[b], poly[c])
                && !left.iter().any(|&q| q != a && q != b && q != c && in_triangle(poly[q], poly[a], poly[b], poly[c]))
        });
        match ear {
            Some(k) => {
                out.push([left[(k + m - 1) % m], left[k], left[(k + 1) % m]]);
                left.remove(k);
            }
            None => {
                for k in 1..m - 1 {
                    out.push([left[0], left[k], left[k + 1]]);
                }
                return out;
            }
        }
    }
    out.push([left[0], left[1], left[2]]);
    out
}

/// Splits every triangle into four, `times` times, sharing midpoints so the
/// mesh stays joined.
fn subdivide(points: &mut Vec<[f32; 2]>, tris: Vec<[usize; 3]>, times: usize) -> Vec<[usize; 3]> {
    let mut tris = tris;
    for _ in 0..times {
        let mut mids: HashMap<(usize, usize), usize> = HashMap::new();
        let mut mid = |points: &mut Vec<[f32; 2]>, a: usize, b: usize| {
            *mids.entry((a.min(b), a.max(b))).or_insert_with(|| {
                points.push([(points[a][0] + points[b][0]) * 0.5, (points[a][1] + points[b][1]) * 0.5]);
                points.len() - 1
            })
        };
        let mut next = Vec::with_capacity(tris.len() * 4);
        for [a, b, c] in tris {
            let (ab, bc, ca) = (mid(points, a, b), mid(points, b, c), mid(points, c, a));
            next.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
        }
        tris = next;
    }
    tris
}

/// Distance from `p` to the nearest edge of the closed polygon.
fn to_outline(p: [f32; 2], poly: &[[f32; 2]]) -> f32 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let ab = [b[0] - a[0], b[1] - a[1]];
            let l2 = ab[0] * ab[0] + ab[1] * ab[1];
            let t = if l2 > 0.0 { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            dist(p, [a[0] + ab[0] * t, a[1] + ab[1] * t])
        })
        .fold(f32::INFINITY, f32::min)
}

/// Per-vertex normals from the faces around each vertex.
fn normals(positions: &[f32], indices: &[u32]) -> Vec<f32> {
    let mut n = vec![0.0f32; positions.len()];
    let p = |i: u32| glam::Vec3::from_slice(&positions[3 * i as usize..3 * i as usize + 3]);
    for t in indices.chunks_exact(3) {
        let face = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
        for &i in t {
            for k in 0..3 {
                n[3 * i as usize + k] += face[k];
            }
        }
    }
    for v in n.chunks_exact_mut(3) {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if len > 0.0 {
            v.iter_mut().for_each(|x| *x /= len);
        } else {
            v.copy_from_slice(&[0.0, 0.0, 1.0]);
        }
    }
    n
}

/// The diorama: the backdrop first, then a piece per region, back to front.
pub fn build(size: [f32; 2], shapes: &[Shape], opts: Options) -> Vec<Piece> {
    let [w, h] = size;
    let s = opts.width / w.max(1.0);
    let world = |p: [f32; 2], z: f32| [(p[0] - w * 0.5) * s, (h * 0.5 - p[1]) * s + opts.center_y, z];
    let uv = |p: [f32; 2]| [p[0] / w, p[1] / h];

    let mut pieces = Vec::new();
    // The whole picture, at the back.
    let corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let mut backdrop = Piece { name: String::new(), positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), indices: vec![0, 2, 1, 0, 3, 2], layer: 0.0, label_at: world([w * 0.5, h * 0.5], 0.0) };
    for c in corners {
        backdrop.positions.extend(world(c, 0.0));
        backdrop.uvs.extend(uv(c));
        backdrop.normals.extend([0.0, 0.0, 1.0]);
    }
    pieces.push(backdrop);

    let depth = layers(shapes);
    let mut order: Vec<&Shape> = shapes.iter().collect();
    order.sort_by(|a, b| depth[&a.name].total_cmp(&depth[&b.name]));
    for shape in order {
        let layer = depth[&shape.name];
        let poly = thin(&shape.outline, (w.hypot(h) * 0.004).max(1.0));
        if poly.len() < 3 {
            continue;
        }
        let mut points = poly.clone();
        let tris = triangulate(&poly);
        let times = if tris.len() * 64 > 60_000 { 2 } else { 3 };
        let tris = subdivide(&mut points, tris, if opts.puff > 0.0 { times } else { 0 });
        let d: Vec<f32> = points.iter().map(|&p| to_outline(p, &poly)).collect();
        let inradius = d.iter().copied().fold(0.0f32, f32::max).max(1e-3);
        let z0 = layer * opts.spacing;
        let middle = poly.iter().fold([0.0, 0.0], |m, p| [m[0] + p[0] / poly.len() as f32, m[1] + p[1] / poly.len() as f32]);
        let front = z0 + opts.puff * s * inradius;
        let mut piece = Piece { name: shape.name.clone(), positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), indices: Vec::new(), layer, label_at: world(middle, front + 0.05) };
        let sides: &[f32] = if opts.puff > 0.0 { &[1.0, -1.0] } else { &[1.0] };
        for &side in sides {
            let base = (piece.positions.len() / 3) as u32;
            for (k, &p) in points.iter().enumerate() {
                let r = d[k].min(inradius);
                let height = opts.puff * s * (r * (2.0 * inradius - r)).sqrt();
                piece.positions.extend(world(p, z0 + side * height));
                piece.uvs.extend(uv(p));
            }
            for &[a, b, c] in &tris {
                let (a, b, c) = (base + a as u32, base + b as u32, base + c as u32);
                // Front faces look toward +z, back faces away.
                let pa = &piece.positions;
                let v = |i: u32| glam::Vec3::from_slice(&pa[3 * i as usize..3 * i as usize + 3]);
                let facing = (v(b) - v(a)).cross(v(c) - v(a)).z * side;
                if facing >= 0.0 {
                    piece.indices.extend([a, b, c]);
                } else {
                    piece.indices.extend([a, c, b]);
                }
            }
        }
        piece.normals = normals(&piece.positions, &piece.indices);
        pieces.push(piece);
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(name: &str, outline: Vec<[f32; 2]>, relations: &[(&str, &str)]) -> Shape {
        Shape {
            name: name.into(),
            outline,
            relations: relations.iter().map(|(h, o)| (h.to_string(), o.to_string())).collect(),
            depth: None,
        }
    }

    fn square(x: f32, y: f32, side: f32) -> Vec<[f32; 2]> {
        vec![[x, y], [x + side, y], [x + side, y + side], [x, y + side]]
    }

    #[test]
    fn relations_order_the_layers() {
        let shapes = vec![
            shape("Hills", square(0.0, 0.0, 50.0), &[]),
            shape("Sun", square(10.0, 10.0, 10.0), &[("behind", "Hills")]),
            shape("Tree", square(5.0, 5.0, 20.0), &[("in front of", "Hills")]),
            shape("Bird", square(8.0, 8.0, 3.0), &[("on", "Tree")]),
        ];
        let l = layers(&shapes);
        assert!(l["Sun"] < l["Hills"], "{l:?}");
        assert!(l["Tree"] > l["Hills"], "{l:?}");
        assert!(l["Bird"] > l["Tree"], "{l:?}");
        assert!(l.values().all(|&v| v >= 1.0), "the backdrop stays behind everything: {l:?}");
    }

    #[test]
    fn unrelated_regions_stand_by_size_and_depth_wins() {
        let mut shapes = vec![shape("Big", square(0.0, 0.0, 80.0), &[]), shape("Small", square(0.0, 0.0, 10.0), &[])];
        let l = layers(&shapes);
        assert!(l["Small"] > l["Big"]);
        shapes[0].depth = Some(9.0);
        let l = layers(&shapes);
        assert!(l["Big"] > l["Small"]);
    }

    #[test]
    fn a_contradiction_settles_instead_of_running_away() {
        let shapes = vec![shape("A", square(0.0, 0.0, 10.0), &[("in front of", "B")]), shape("B", square(0.0, 0.0, 12.0), &[("in front of", "A")])];
        let l = layers(&shapes);
        assert!(l.values().all(|v| v.is_finite() && *v < 100.0), "{l:?}");
    }

    #[test]
    fn triangles_cover_the_outline_exactly() {
        // An L shape (concave), both windings.
        let l = vec![[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [10.0, 10.0], [10.0, 30.0], [0.0, 30.0]];
        for poly in [l.clone(), l.iter().rev().copied().collect()] {
            let tris = triangulate(&poly);
            assert_eq!(tris.len(), poly.len() - 2);
            let covered: f32 = tris.iter().map(|t| area(&[poly[t[0]], poly[t[1]], poly[t[2]]])).sum();
            assert!((covered - area(&poly)).abs() < 1e-3, "{covered} vs {}", area(&poly));
        }
    }

    #[test]
    fn pieces_puff_forward_and_back_and_face_out() {
        let shapes = vec![shape("Pond", square(20.0, 20.0, 40.0), &[])];
        let opts = Options::default();
        let pieces = build([100.0, 80.0], &shapes, opts);
        assert_eq!(pieces.len(), 2, "a backdrop and the pond");
        let pond = &pieces[1];
        let z0 = pond.layer * opts.spacing;
        let zs: Vec<f32> = pond.positions.chunks_exact(3).map(|p| p[2]).collect();
        let (lo, hi) = (zs.iter().copied().fold(f32::INFINITY, f32::min), zs.iter().copied().fold(f32::NEG_INFINITY, f32::max));
        assert!(hi > z0 + 0.1 && lo < z0 - 0.1, "it puffs both ways around its layer: {lo}..{hi} about {z0}");
        // The front's normals mostly face the viewer.
        let half = pond.normals.len() / 2;
        let facing = pond.normals[..half].chunks_exact(3).filter(|n| n[2] > 0.0).count();
        assert!(facing * 10 > (half / 3) * 9, "{facing} of {}", half / 3);
        assert!(pond.uvs.iter().all(|&u| (0.0..=1.0).contains(&u)));
        // Flat, it's one card at its layer.
        let flat = build([100.0, 80.0], &shapes, Options { puff: 0.0, ..opts });
        assert!(flat[1].positions.chunks_exact(3).all(|p| (p[2] - z0).abs() < 1e-5));
    }

    /// Renders a folder of region notes as a diorama to PNGs, with no window:
    /// `TAPESTRY_DIORAMA=<folder with the image and its region notes>`,
    /// `TAPESTRY_DIORAMA_OUT=<dir>`. For looking, not for CI.
    #[test]
    #[ignore]
    fn render_a_diorama_offscreen() {
        use eframe::wgpu;
        let Some(folder) = std::env::var_os("TAPESTRY_DIORAMA").map(std::path::PathBuf::from) else { return };
        let out = std::path::PathBuf::from(std::env::var_os("TAPESTRY_DIORAMA_OUT").unwrap_or_else(|| "snapshots".into()));
        std::fs::create_dir_all(&out).unwrap();
        let regions: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().filter_map(|e| crate::regions::read_region(&e.path())).collect();
        let image_name = regions.first().and_then(|r| r.head.lines().find_map(|l| l.strip_prefix("image: ").map(|v| v.trim_matches('"').to_string()))).expect("region notes");
        let picture = image::open(folder.join(&image_name)).unwrap().to_rgba8();
        let shapes: Vec<Shape> = regions.iter().map(|r| Shape { name: r.name.clone(), outline: r.outline.clone(), relations: r.relations(), depth: None }).collect();
        let opts = Options::default();
        let pieces = build([picture.width() as f32, picture.height() as f32], &shapes, opts);

        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("a GPU");
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut r = tapestry_render::MeshRenderer::new(&device, &queue);
        r.set_picture(&device, &queue, picture.as_raw(), picture.width(), picture.height());
        let meshes: Vec<_> = pieces
            .iter()
            .map(|p| tapestry_render::MeshInput { positions: &p.positions, normals: &p.normals, indices: &p.indices, color: [1.0; 4], uvs: Some(&p.uvs) })
            .collect();
        r.set_meshes(&device, &queue, &meshes);
        let back = pieces.iter().map(|p| p.layer).fold(0.0f32, f32::max) * opts.spacing;
        for (name, yaw, pitch) in [("front", 0.0f32, 0.0f32), ("turned", 0.6, 0.15), ("side", 1.2, 0.3)] {
            let target = glam::Vec3::new(0.0, opts.center_y, back * 0.5);
            let eye = target + glam::Vec3::new(pitch.cos() * yaw.sin(), pitch.sin(), pitch.cos() * yaw.cos()) * opts.width * 1.5;
            r.render(&device, &queue, [960, 720], &tapestry_render::Camera { eye, target, fov_y: 40f32.to_radians() });
            let ([w, h], pixels) = r.read_pixels(&device, &queue).unwrap();
            image::RgbaImage::from_raw(w, h, pixels).unwrap().save(out.join(format!("diorama-{name}.png"))).unwrap();
        }
    }
}
