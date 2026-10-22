//! Shared test views: the scanned nested fixture and synthetic vaults.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use tapestry_vault::VaultIndex;
use tapestry_vault::scan::{NoteStatus, Scan, ScannedNote};

use super::Space;
use crate::vault_host::{VaultSnapshot, VaultStatus, VaultView};

/// The nested fixture vault from 03-01 (read only).
pub fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/vault/tests/fixtures/nested-vault")
}

fn ready(root: PathBuf, index: VaultIndex) -> VaultView {
    VaultView {
        status: VaultStatus::Ready,
        snapshot: Some(VaultSnapshot {
            root,
            index: Arc::new(index),
        }),
    }
}

/// Scans the nested fixture (read only) and indexes it.
pub fn nested_view() -> VaultView {
    let scan = tapestry_vault::scan(&fixture_root()).expect("scan the nested fixture");
    let root = scan.root.clone();
    ready(root, VaultIndex::build(&scan))
}

/// A synthetic vault from `(rel, text)` notes. The root folder is always listed.
pub fn view_of(folders: &[&str], notes: Vec<(&str, &str)>) -> VaultView {
    let mut all: Vec<String> = vec![String::new()];
    for folder in folders {
        if !folder.is_empty() && !all.iter().any(|f| f == folder) {
            all.push((*folder).to_owned());
        }
    }
    let notes = notes
        .into_iter()
        .map(|(rel, text)| ScannedNote {
            rel: rel.to_owned(),
            text: Some(text.to_owned()),
            status: NoteStatus::Ok,
            len: text.len() as u64,
            mtime_ms: None,
            birth_ms: None,
            hash: 0,
        })
        .collect();
    let index = VaultIndex::build(&Scan {
        root: "/vault".into(),
        folders: all,
        notes,
        skipped: Vec::new(),
        truncated: false,
    });
    ready("/vault".into(), index)
}

/// Folders `L1`, `L1/L2`, … down to `depth` levels. `L1/L1.md` puts L1 at
/// world (offset, -offset); every level, the root included, holds one card.
pub fn deep_chain_view(depth: usize, offset: f64) -> VaultView {
    let mut folders = Vec::new();
    let mut texts: Vec<(String, String)> = vec![(
        "Root card.md".to_owned(),
        "---\nx: 40\ny: -30\n---\nThe root card.\n".to_owned(),
    )];
    let mut rel = String::new();
    for level in 1..=depth {
        let name = format!("L{level}");
        rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        folders.push(rel.clone());
        let folder_note = if level == 1 {
            format!(
                "---\nworld-x: {offset}\nworld-y: {}\n---\nThe first level.\n",
                -offset
            )
        } else {
            format!("Folder note for level {level}.\n")
        };
        texts.push((format!("{rel}/{name}.md"), folder_note));
        texts.push((
            format!("{rel}/Card {level}.md"),
            format!(
                "---\nx: {}\ny: {}\n---\nA card at level {level}.\n",
                30 * level,
                -20 * level as i64
            ),
        ));
    }
    let folder_refs: Vec<&str> = folders.iter().map(String::as_str).collect();
    view_of(
        &folder_refs,
        texts
            .iter()
            .map(|(r, t)| (r.as_str(), t.as_str()))
            .collect(),
    )
}

/// An 800 × 600 canvas at the origin.
pub fn canvas() -> egui::Rect {
    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))
}

/// The index behind a ready view.
pub fn index_of(view: &VaultView) -> Arc<VaultIndex> {
    view.snapshot.as_ref().expect("ready view").index.clone()
}

/// A headless egui context with the app's fonts, kept across frames so
/// egui's own input smoothing (wheel) and memory carry over.
pub struct Headless {
    pub ctx: egui::Context,
}

impl Headless {
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        // Registers the "title" family the card titles use (research Pitfall 7).
        crate::install_fonts(&ctx);
        Headless { ctx }
    }

    /// One `Space::show` frame at `now` with `events`; the painted shapes,
    /// flattened.
    pub fn frame(
        &mut self,
        space: &mut Space,
        view: &VaultView,
        canvas: egui::Rect,
        now: f64,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::Shape> {
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(canvas),
                time: Some(now),
                events,
                ..Default::default()
            },
            |ui| {
                space.show(ui, view);
            },
        );
        // Headless: no renderer takes the font atlas upload.
        output.textures_delta.clear();
        let mut shapes = Vec::new();
        for clipped in output.shapes {
            flatten(clipped.shape, &mut shapes);
        }
        shapes
    }
}

fn flatten(shape: egui::epaint::Shape, out: &mut Vec<egui::epaint::Shape>) {
    match shape {
        egui::epaint::Shape::Vec(shapes) => {
            for shape in shapes {
                flatten(shape, out);
            }
        }
        shape => out.push(shape),
    }
}

/// Runs `Space::show` headless for one frame and returns the flattened shapes.
pub fn paint(
    space: &mut Space,
    view: &VaultView,
    canvas: egui::Rect,
    now: f64,
) -> Vec<egui::epaint::Shape> {
    Headless::new().frame(space, view, canvas, now, Vec::new())
}
