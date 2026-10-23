//! One visible list in draw order and one `pick()` over it.
//!
//! The draw pass paints [`visible`] front to back as listed; every gesture
//! (hover, click, drag start, double-click, drop, context menu) asks [`pick`],
//! which walks the same list in reverse. There are no per-card widgets.

use std::collections::{BTreeMap, HashMap};

use eframe::egui;
use egui::{Pos2, Rect};
use glam::DVec2;
use tapestry_vault::VaultIndex;
use tapestry_vault::index::NoteMeta;
use tapestry_vault::layout::{self, Frame};

use super::camera::Camera;
use super::cards::CardRows;
use super::edges::{self, EDGE_PICK_PX, EdgeGeom};
use super::frames::{self, Frames, HEADER_BAND};
use super::sources::{FooterButton, SourceFooter};

/// Card screen height below which a card is a filled block.
pub const LOD_BLOCK_PX: f32 = 8.0;
/// Card screen height from which the full card (body, ports) is drawn.
pub const LOD_TITLE_PX: f32 = 40.0;
/// Folder subtrees whose frame's larger side is under this are culled.
pub const CULL_PX: f32 = 4.0;
/// The resize zone at a full card's bottom-right corner, in screen px.
pub const RESIZE_ZONE_PX: f32 = 16.0;
/// Card padding and title row, in local units (UI-SPEC card layout).
pub const CARD_PAD: f64 = 12.0;
pub const TITLE_ROW: f64 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lod {
    Block,
    Title,
    Full,
}

pub fn lod_for_height(h: f32) -> Lod {
    if h.is_nan() || h < LOD_BLOCK_PX {
        Lod::Block
    } else if h < LOD_TITLE_PX {
        Lod::Title
    } else {
        Lod::Full
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CardPart {
    Title,
    /// The file line whose painted rows hold the point (last frame's
    /// rows); `None` below Full LOD, between rows or on the edited card.
    Body {
        line: Option<usize>,
    },
    Resize,
    /// Within PORT_HIT_PX of a linkable line's port on the right edge.
    Port {
        line: usize,
    },
    /// A source card's footer button, as last frame painted it.
    Footer {
        button: FooterButton,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    Card {
        rel: String,
        part: CardPart,
    },
    /// Index into `VaultIndex::links` of the snapshot the edges were
    /// built from.
    Edge {
        link: usize,
    },
    EdgeLabel {
        link: usize,
    },
    FolderHeader {
        folder: String,
    },
    /// The deepest folder frame under the point (the root `""` on bare
    /// ground), with the point in that folder's local units.
    Empty {
        folder: String,
        local: DVec2,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Frame { folder: String },
    Header { folder: String },
    Card { rel: String },
}

#[derive(Debug, Clone)]
pub struct Drawn {
    /// Finite screen rect.
    pub rect: egui::Rect,
    pub item: Item,
    /// The folder the item belongs to (its own folder for frames and headers).
    pub folder: String,
    /// That folder's depth below the root.
    pub depth: usize,
    pub lod: Lod,
    pub px_per_local: f32,
}

struct Walk<'a> {
    frames: &'a Frames,
    camera: &'a Camera,
    canvas: egui::Rect,
    rect_of: &'a dyn Fn(&NoteMeta) -> layout::Rect,
    raised: Option<&'a str>,
    cards: BTreeMap<&'a str, Vec<&'a NoteMeta>>,
    focus: Frame,
}

impl Walk<'_> {
    fn folder(&self, rel: &str, out: &mut Vec<Drawn>) {
        let Some(ff) = self.frames.get(rel) else {
            return;
        };
        let ppl = self.camera.px_per_local(self.focus, ff.frame) as f32;
        if !rel.is_empty() {
            let Some(r) = self.frames.screen_rect(self.camera, rel, self.canvas) else {
                return;
            };
            if !r.intersects(self.canvas) || r.width().max(r.height()) < CULL_PX {
                return;
            }
            let header_bottom = (r.min.y + HEADER_BAND as f32 * ppl).min(r.max.y);
            let header = egui::Rect::from_min_max(r.min, egui::pos2(r.max.x, header_bottom));
            for (rect, item) in [
                (
                    r,
                    Item::Frame {
                        folder: rel.to_owned(),
                    },
                ),
                (
                    header,
                    Item::Header {
                        folder: rel.to_owned(),
                    },
                ),
            ] {
                if rect.is_finite() {
                    out.push(Drawn {
                        rect,
                        item,
                        folder: rel.to_owned(),
                        depth: ff.depth,
                        lod: lod_for_height(rect.height()),
                        px_per_local: ppl,
                    });
                }
            }
        }
        for child in &ff.children {
            self.folder(child, out);
        }
        let Some(notes) = self.cards.get(rel) else {
            return;
        };
        let is_raised = |n: &&&NoteMeta| Some(n.rel.as_str()) == self.raised;
        let order = notes
            .iter()
            .filter(|n| !is_raised(n))
            .chain(notes.iter().filter(|n| is_raised(n)));
        for note in order {
            let local = (self.rect_of)(note);
            let Some(r) =
                frames::local_rect_on_screen(self.camera, self.focus, ff.frame, local, self.canvas)
            else {
                continue;
            };
            if !r.intersects(self.canvas) {
                continue;
            }
            out.push(Drawn {
                rect: r,
                item: Item::Card {
                    rel: note.rel.clone(),
                },
                folder: rel.to_owned(),
                depth: ff.depth,
                lod: lod_for_height(r.height()),
                px_per_local: ppl,
            });
        }
    }
}

/// Everything on the canvas in draw order, depth-first from the root: for
/// each folder its frame, its header, its child folders, then its cards by
/// rel with `raised` last. Off-canvas, sub-CULL_PX and non-finite subtrees
/// are culled whole; off-canvas or non-finite cards and Folder.md notes are
/// skipped.
pub fn visible(
    index: &VaultIndex,
    frames: &Frames,
    camera: &Camera,
    canvas: egui::Rect,
    rect_of: &dyn Fn(&NoteMeta) -> layout::Rect,
    raised: Option<&str>,
) -> Vec<Drawn> {
    let mut cards: BTreeMap<&str, Vec<&NoteMeta>> = BTreeMap::new();
    for note in index.notes.values() {
        if !frames::is_folder_note(&note.rel) {
            cards.entry(note.folder.as_str()).or_default().push(note);
        }
    }
    let walk = Walk {
        frames,
        camera,
        canvas,
        rect_of,
        raised,
        cards,
        focus: frames.frame(&camera.focus),
    };
    let mut out = Vec::new();
    walk.folder("", &mut out);
    out
}

/// A source card's footer button under `pos`, from last frame's footers,
/// when that card is the top item there (a card or frame drawn over it
/// hides its buttons). Only cards painted at Full LOD record buttons.
pub fn footer_hit(items: &[Drawn], footers: &HashMap<String, SourceFooter>, pos: Pos2) -> Option<Hit> {
    let top = items.iter().rev().find(|d| d.rect.contains(pos))?;
    let Item::Card { rel } = &top.item else {
        return None;
    };
    let footer = footers.get(rel)?;
    let (button, _) = footer.buttons.iter().find(|(_, r)| r.contains(pos))?;
    Some(Hit::Card {
        rel: rel.clone(),
        part: CardPart::Footer { button: *button },
    })
}

/// What is under `pos`, in reverse draw order: edge labels, then the
/// cards (a card's port before its rect, the resize zone first), then
/// edge curves within EDGE_PICK_PX, then folder headers and frames, else
/// the root on bare ground. `rows` and `edges` are last frame's.
pub fn pick(
    items: &[Drawn],
    rows: &HashMap<String, CardRows>,
    edges: &[EdgeGeom],
    frames: &Frames,
    camera: &Camera,
    canvas: Rect,
    pos: Pos2,
) -> Hit {
    let focus = frames.frame(&camera.focus);
    let on_label = |e: &&EdgeGeom| e.label_rect.is_some_and(|r| r.contains(pos));
    if let Some(e) = edges.iter().rev().find(on_label) {
        return Hit::EdgeLabel { link: e.link };
    }
    let edge = || {
        edges
            .iter()
            .rev()
            .find(|e| edges::edge_hit(e, pos, EDGE_PICK_PX))
            .map(|e| Hit::Edge { link: e.link })
    };
    for d in items.iter().rev() {
        if let Item::Card { rel } = &d.item
            && let Some(port) = rows.get(rel).and_then(|r| r.port_at(pos))
            && d.lod == Lod::Full
            && !(pos.x >= d.rect.max.x - RESIZE_ZONE_PX && pos.y >= d.rect.max.y - RESIZE_ZONE_PX)
        {
            return Hit::Card {
                rel: rel.clone(),
                part: CardPart::Port { line: port.line },
            };
        }
        if !d.rect.contains(pos) {
            continue;
        }
        return match &d.item {
            Item::Card { rel } => {
                let r = d.rect;
                let part = if d.lod == Lod::Full
                    && pos.x >= r.max.x - RESIZE_ZONE_PX
                    && pos.y >= r.max.y - RESIZE_ZONE_PX
                {
                    CardPart::Resize
                } else if pos.y - r.min.y <= (CARD_PAD + TITLE_ROW) as f32 * d.px_per_local {
                    CardPart::Title
                } else {
                    let line = rows.get(rel).and_then(|r| r.row_at(pos.y)).map(|r| r.line);
                    CardPart::Body { line }
                };
                Hit::Card {
                    rel: rel.clone(),
                    part,
                }
            }
            Item::Header { folder } => edge().unwrap_or_else(|| Hit::FolderHeader {
                folder: folder.clone(),
            }),
            Item::Frame { folder } => edge().unwrap_or_else(|| Hit::Empty {
                folder: folder.clone(),
                local: camera.from_screen(focus, frames.frame(folder), pos, canvas),
            }),
        };
    }
    edge().unwrap_or_else(|| Hit::Empty {
        folder: String::new(),
        local: camera.from_screen(focus, Frame::ROOT, pos, canvas),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::frames::{FRAME_PAD, HEADER_BAND};
    use crate::space::test_support::{canvas, index_of, nested_view, view_of};

    fn placed(n: &NoteMeta) -> layout::Rect {
        n.placed
    }

    fn none() -> HashMap<String, CardRows> {
        HashMap::new()
    }

    fn card<'a>(items: &'a [Drawn], rel: &str) -> &'a Drawn {
        items
            .iter()
            .find(|d| d.item == Item::Card { rel: rel.into() })
            .unwrap_or_else(|| panic!("{rel} is not in the visible list"))
    }

    fn has(items: &[Drawn], item: &Item) -> bool {
        items.iter().any(|d| &d.item == item)
    }

    fn deep_camera(index: &VaultIndex) -> Camera {
        let gamma = index.notes["A/B/C/Gamma.md"].placed;
        Camera {
            focus: "A/B/C".into(),
            center: DVec2::new(gamma.x + gamma.w / 2.0, gamma.y + gamma.h / 2.0),
            zoom: 2.0,
        }
    }

    #[test]
    fn pick_finds_the_depth_three_card_and_round_trips() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &placed);
        let camera = deep_camera(&index);
        let items = visible(&index, &frames, &camera, canvas(), &placed, None);
        let g = frames.frame("A/B/C");
        let gamma = index.notes["A/B/C/Gamma.md"].placed;
        let local = DVec2::new(gamma.x + gamma.w / 2.0, gamma.y + gamma.h / 2.0);
        let s = camera.to_screen(g, g, local, canvas());
        let rel = "A/B/C/Gamma.md".to_owned();
        assert_eq!(
            pick(&items, &none(), &[], &frames, &camera, canvas(), s),
            Hit::Card {
                rel: rel.clone(),
                part: CardPart::Body { line: None }
            }
        );
        let back = camera.from_screen(g, g, s, canvas());
        assert!((back - local).length() <= 1e-9 * local.length().max(1.0));

        let r = card(&items, &rel).rect;
        assert_eq!(card(&items, &rel).lod, Lod::Full);
        assert_eq!(
            pick(
                &items,
                &none(),
                &[],
                &frames,
                &camera,
                canvas(),
                r.max - egui::vec2(4.0, 4.0)
            ),
            Hit::Card {
                rel: rel.clone(),
                part: CardPart::Resize
            }
        );
        assert_eq!(
            pick(
                &items,
                &none(),
                &[],
                &frames,
                &camera,
                canvas(),
                egui::pos2(r.center().x, r.min.y + 5.0)
            ),
            Hit::Card {
                rel: rel.clone(),
                part: CardPart::Title
            }
        );
        // Every corner of the drawn rect maps back to Gamma's local corners.
        let back = camera.from_screen(g, g, r.min, canvas());
        assert!((back - DVec2::new(gamma.x, gamma.y)).length() <= 1e-9 * 300.0);
    }

    #[test]
    fn empty_points_resolve_to_the_deepest_folder_frame() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &placed);

        // Inside A/B/C's frame, below Gamma.
        let camera = deep_camera(&index);
        let items = visible(&index, &frames, &camera, canvas(), &placed, None);
        let c = frames.screen_rect(&camera, "A/B/C", canvas()).unwrap();
        let gamma = card(&items, "A/B/C/Gamma.md").rect;
        let pt = egui::pos2(c.min.x + 10.0, (gamma.max.y + c.max.y) / 2.0);
        let f = frames.frame(&camera.focus);
        assert_eq!(
            pick(&items, &none(), &[], &frames, &camera, canvas(), pt),
            Hit::Empty {
                folder: "A/B/C".into(),
                local: camera.from_screen(f, frames.frame("A/B/C"), pt, canvas())
            }
        );

        // Inside A, outside A/B: the bottom-left padding of A's frame.
        let camera = Camera::fit_folder(&frames, "A", canvas(), 0.9);
        let items = visible(&index, &frames, &camera, canvas(), &placed, None);
        let a = frames.frame("A");
        let b = frames.get("A").unwrap().bounds;
        let q = DVec2::new(b.x + FRAME_PAD / 2.0, b.y + b.h - FRAME_PAD / 2.0);
        let pt = camera.to_screen(a, a, q, canvas());
        let local = camera.from_screen(a, a, pt, canvas());
        assert!((local - q).length() <= 1e-2);
        assert_eq!(
            pick(&items, &none(), &[], &frames, &camera, canvas(), pt),
            Hit::Empty {
                folder: "A".into(),
                local
            }
        );

        // A's header band.
        let q = DVec2::new(b.x + b.w / 2.0, b.y + HEADER_BAND / 2.0);
        let pt = camera.to_screen(a, a, q, canvas());
        assert_eq!(
            pick(&items, &none(), &[], &frames, &camera, canvas(), pt),
            Hit::FolderHeader { folder: "A".into() }
        );

        // Bare ground at the root.
        let camera = Camera::default();
        let items = visible(&index, &frames, &camera, canvas(), &placed, None);
        let pt = egui::pos2(50.0, 50.0);
        assert_eq!(
            pick(&items, &none(), &[], &frames, &camera, canvas(), pt),
            Hit::Empty {
                folder: String::new(),
                local: DVec2::new(-350.0, -250.0)
            }
        );
        // And the root card there is a card.
        assert!(matches!(
            pick(&items, &none(), &[], &frames, &camera, canvas(), egui::pos2(500.0, 400.0)),
            Hit::Card { rel, .. } if rel == "Welcome.md"
        ));
    }

    #[test]
    fn visible_list_culls_and_orders() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &placed);
        let camera = Camera {
            zoom: 0.02,
            ..Camera::default()
        };
        let items = visible(&index, &frames, &camera, canvas(), &placed, None);
        let c = frames.screen_rect(&camera, "A/B/C", canvas()).unwrap();
        assert!(c.width().max(c.height()) < CULL_PX, "{c:?}");
        assert!(!has(
            &items,
            &Item::Frame {
                folder: "A/B/C".into()
            }
        ));
        assert!(!has(
            &items,
            &Item::Card {
                rel: "A/B/C/Gamma.md".into()
            }
        ));
        assert!(has(
            &items,
            &Item::Frame {
                folder: "A/B".into()
            }
        ));
        for folder_note in ["A/B/B.md", "Topic/Topic.md"] {
            assert!(!has(
                &items,
                &Item::Card {
                    rel: folder_note.into()
                }
            ));
        }
        // Draw order: frame, header, child folders, then the folder's cards.
        let at = |item: Item| items.iter().position(|d| d.item == item).unwrap();
        let frame_a = at(Item::Frame { folder: "A".into() });
        let header_a = at(Item::Header { folder: "A".into() });
        let frame_ab = at(Item::Frame {
            folder: "A/B".into(),
        });
        let alpha = at(Item::Card {
            rel: "A/Alpha.md".into(),
        });
        let beta = at(Item::Card {
            rel: "A/Beta.md".into(),
        });
        assert!(frame_a < header_a && header_a < frame_ab && frame_ab < alpha && alpha < beta);
        let welcome = at(Item::Card {
            rel: "Welcome.md".into(),
        });
        assert_eq!(
            welcome,
            items.len() - 1,
            "root cards come after every folder"
        );
        assert_eq!(card(&items, "A/B/Delta.md").lod, Lod::Block);

        // Off-canvas and non-finite cards; raised last.
        let view = view_of(
            &["F"],
            vec![
                ("a.md", "---\nx: 0\ny: 0\n---\na\n"),
                ("b.md", "---\nx: 300\ny: -200\n---\nb\n"),
                ("far.md", "---\nx: 5000\ny: 0\n---\nfar\n"),
                ("huge.md", "---\nx: 1e300\ny: 0\n---\nhuge\n"),
                ("F/F.md", "---\nworld-x: -300\nworld-y: 200\n---\nF\n"),
                ("F/c.md", "---\nx: 0\ny: 0\n---\nc\n"),
            ],
        );
        let index = index_of(&view);
        assert_eq!(index.notes["huge.md"].rect.unwrap().x, 1e300);
        let frames = Frames::build(&index, &placed);
        let camera = Camera::default();
        let cards_of = |items: &[Drawn]| -> Vec<String> {
            items
                .iter()
                .filter_map(|d| match &d.item {
                    Item::Card { rel } => Some(rel.clone()),
                    _ => None,
                })
                .collect()
        };
        let items = visible(&index, &frames, &camera, canvas(), &placed, None);
        assert!(items.iter().all(|d| d.rect.is_finite()));
        assert_eq!(cards_of(&items), ["F/c.md", "a.md", "b.md"]);
        let items = visible(&index, &frames, &camera, canvas(), &placed, Some("a.md"));
        assert_eq!(cards_of(&items), ["F/c.md", "b.md", "a.md"]);
        // The huge card does not stretch the root's bounds either.
        assert!(frames.get("").unwrap().bounds.w < 1.0e6);
    }

    #[test]
    fn lod_follows_card_screen_height() {
        assert_eq!(lod_for_height(0.0), Lod::Block);
        assert_eq!(lod_for_height(7.99), Lod::Block);
        assert_eq!(lod_for_height(LOD_BLOCK_PX), Lod::Title);
        assert_eq!(lod_for_height(39.9), Lod::Title);
        assert_eq!(lod_for_height(LOD_TITLE_PX), Lod::Full);
        assert_eq!(lod_for_height(500.0), Lod::Full);
        assert_eq!(lod_for_height(f32::NAN), Lod::Block);
    }
}
