//! A small software rasterizer for ink tiles: stroke meshes filled into a
//! premultiplied RGBA image, painted on ("over") or, for a mask eraser,
//! taken away ("destination-out": what was there keeps `1 − alpha`).
//!
//! On the CPU so a tile is the same everywhere and a test can read its
//! pixels. Anti-aliasing comes from the meshes themselves: their edges
//! fade to nothing over half a pixel.

use eframe::egui;
use egui::{Color32, Mesh, Vec2};

/// How a mesh meets what is already in the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Over,
    Out,
}

/// A square image, premultiplied RGBA in 0..1.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixmap {
    pub size: usize,
    pub px: Vec<[f32; 4]>,
}

impl Pixmap {
    pub fn new(size: usize) -> Pixmap {
        Pixmap { size, px: vec![[0.0; 4]; size * size] }
    }

    /// From premultiplied RGBA bytes.
    pub fn from_bytes(size: usize, bytes: &[u8]) -> Pixmap {
        let px = bytes.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]].map(|v| v as f32 / 255.0)).collect();
        Pixmap { size, px }
    }

    /// Premultiplied RGBA bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.px.iter().flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect()
    }

    #[cfg(test)]
    pub fn alpha(&self, x: usize, y: usize) -> f32 {
        self.px[y * self.size + x][3]
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.px.iter().all(|p| p[3] <= 0.0)
    }

    /// Fills `mesh` (in this image's pixels, after `offset`) with `blend`.
    pub fn fill(&mut self, mesh: &Mesh, offset: Vec2, blend: Blend) {
        let v = &mesh.vertices;
        for tri in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| &v[i as usize]);
            self.triangle(
                [a.pos + offset, b.pos + offset, c.pos + offset],
                [a.color, b.color, c.color].map(premul),
                blend,
            );
        }
    }

    fn triangle(&mut self, mut p: [egui::Pos2; 3], mut c: [[f32; 4]; 3], blend: Blend) {
        let edge = |a: egui::Pos2, b: egui::Pos2, x: f32, y: f32| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
        let mut area = edge(p[0], p[1], p[2].x, p[2].y);
        if area.abs() < 1e-9 || c.iter().all(|c| c[3] <= 0.0) {
            return;
        }
        // One winding for every triangle, so two that share an edge run it
        // in opposite directions and exactly one owns a pixel on it.
        if area < 0.0 {
            p.swap(1, 2);
            c.swap(1, 2);
            area = -area;
        }
        let owns = |a: egui::Pos2, b: egui::Pos2| b.y - a.y > 0.0 || (b.y == a.y && b.x - a.x < 0.0);
        let own = [owns(p[1], p[2]), owns(p[2], p[0]), owns(p[0], p[1])];
        let n = self.size as f32;
        let min_x = p.iter().map(|q| q.x).fold(f32::MAX, f32::min).floor().max(0.0);
        let max_x = p.iter().map(|q| q.x).fold(f32::MIN, f32::max).ceil().min(n);
        let min_y = p.iter().map(|q| q.y).fold(f32::MAX, f32::min).floor().max(0.0);
        let max_y = p.iter().map(|q| q.y).fold(f32::MIN, f32::max).ceil().min(n);
        if min_x >= max_x || min_y >= max_y {
            return;
        }
        let inv = 1.0 / area;
        for y in min_y as usize..max_y as usize {
            let fy = y as f32 + 0.5;
            for x in min_x as usize..max_x as usize {
                let fx = x as f32 + 0.5;
                let w0 = edge(p[1], p[2], fx, fy) * inv;
                let w1 = edge(p[2], p[0], fx, fy) * inv;
                let w2 = edge(p[0], p[1], fx, fy) * inv;
                let inside = |w: f32, own: bool| w > 0.0 || (w == 0.0 && own);
                if !(inside(w0, own[0]) && inside(w1, own[1]) && inside(w2, own[2])) {
                    continue;
                }
                let s: [f32; 4] = std::array::from_fn(|k| c[0][k] * w0 + c[1][k] * w1 + c[2][k] * w2);
                let d = &mut self.px[y * self.size + x];
                match blend {
                    Blend::Over => {
                        let k = 1.0 - s[3];
                        *d = std::array::from_fn(|i| s[i] + d[i] * k);
                    }
                    Blend::Out => {
                        let k = 1.0 - s[3];
                        *d = d.map(|v| v * k);
                    }
                }
            }
        }
    }
}

fn premul(c: Color32) -> [f32; 4] {
    // Color32 is premultiplied already.
    [c.r(), c.g(), c.b(), c.a()].map(|v| v as f32 / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn quad(x0: f32, y0: f32, x1: f32, y1: f32, c: Color32) -> Mesh {
        let mut m = Mesh::default();
        for p in [pos2(x0, y0), pos2(x1, y0), pos2(x1, y1), pos2(x0, y1)] {
            m.colored_vertex(p, c);
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        m
    }

    #[test]
    fn over_paints_and_out_takes_away_only_what_it_covers() {
        let mut p = Pixmap::new(16);
        p.fill(&quad(0.0, 0.0, 16.0, 16.0, Color32::BLACK), Vec2::ZERO, Blend::Over);
        assert_eq!(p.alpha(3, 3), 1.0);
        // An eraser over the left half.
        p.fill(&quad(0.0, 0.0, 8.0, 16.0, Color32::WHITE), Vec2::ZERO, Blend::Out);
        assert_eq!(p.alpha(3, 3), 0.0);
        assert_eq!(p.alpha(12, 3), 1.0);
        // A half-strength eraser halves what is there.
        let half = Color32::from_rgba_premultiplied(128, 128, 128, 128);
        p.fill(&quad(8.0, 0.0, 16.0, 16.0, half), Vec2::ZERO, Blend::Out);
        assert!((p.alpha(12, 3) - 0.498).abs() < 0.01, "{}", p.alpha(12, 3));
        // Bytes round trip.
        assert_eq!(Pixmap::from_bytes(16, &p.to_bytes()).to_bytes(), p.to_bytes());
    }

    #[test]
    fn triangles_sharing_an_edge_leave_no_gap_and_no_double() {
        let mut p = Pixmap::new(8);
        let c = Color32::from_rgba_premultiplied(0, 0, 0, 128);
        p.fill(&quad(0.0, 0.0, 8.0, 8.0, c), Vec2::ZERO, Blend::Over);
        let a = p.alpha(4, 4);
        for y in 0..8 {
            for x in 0..8 {
                assert!((p.alpha(x, y) - a).abs() < 1e-4, "({x},{y})");
            }
        }
    }
}
