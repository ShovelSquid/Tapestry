# ws/grow: objects that grow while you paint them

Branched from `ws/core` at 299de66 on 2026-10-24. This is the home of Tapestry's 3D world
generation and the prototype loop that joins notes, drawing, rules, time and agents.

## The loop

> Write a note → paint a thing from one or more angles → it grows into a 3D object in a
> world → rule notes make it sway, burn or bloom → scrub time → Claude can do all of it
> from a terminal card.

## An object is a note plus its growth

Every object in a world is two things that travel together:

- **The note**: plain Markdown in the vault, like every other note. Its prose says what the
  object is ("an old oak leaning toward the river"). Its frontmatter places it in the world
  and holds rule overrides (`spread`, `tropism` and so on, the `Rules` in `crates/grow`). Its
  `[[links]]` are relationships, and a described link to another object can become a knot.
- **The growth**: the inputs that physically make the object. These are pen strokes
  (data-drawing's action list: a plane frame per stroke, samples with pressure, a brush per
  stroke) plus any hand-placed seeds. Everything else is regrown from them and never stored:
  seeds, vectors, the surface, the mesh (spec principle: store inputs, not outputs).

The brush decides what a stroke means (spike 018):

| Brush | Becomes | Does |
|---|---|---|
| ink | stem | grows branches |
| lead | anchor | takes part in forces, never grows (ground, wall, skeleton) |
| clay | mass | attractors the growth reaches for |
| rust | knot | a drawn relationship between two stems |

Painting *is* growing: each stroke is a key at a moment, so the object's growth replays on
the timeline, and growth level can follow time ("it grew over a season").

## Build order

1. **`crates/grow`, headless.** Port spikes 015 (grower), 018 (strokes to seeds), 019c/020
   (multi-view stems), 016a/017 (SDF surface and narrow-band meshing). Every port is checked
   against hashes the JS spike wrote.
   - [x] 015 grower: `crates/grow/src/vectors.rs`. It matches the spike at levels 0-6 on all
     three presets, regional growth included (`tests/golden.rs`).
   - [x] 018 strokes to seeds: `crates/grow/src/strokes.rs`. It fits the same descriptions and grows the same
     vectors as the spike on both pen sessions (`tests/strokes.rs`).
   - [x] 016a/017 surface: `crates/grow/src/surface.rs`. Its meshes are bit-identical to the spike's
     (whole, regional, gradient normals, both pen sessions; `tests/surface.rs`). Pen-up to
     surface is about 95 ms for sapling and 240 ms for lantern, single-threaded
     (`examples/pen_up.rs`), against 236 and 478 ms in the JS spike.
   - [x] 019c/020 multi-view: `crates/grow/src/views.rs`. Pairing, two-view fusion, any-view fusion,
     grouping and the session fitter match the spikes bit for bit (`tests/views.rs`). The one
     exception is a view outside the drawing tolerance: its `(t/r)^4` weight is fdlibm's `pow`
     in V8 and `(x*x)*(x*x)` here, so it can differ in the last bit (points agree to 1e-12).
2. **A world pane** in `apps/canvas`. Draw on a plane, orbit, draw again, watch it grow.
   - [x] `World` in the Cmd-K palette (`apps/canvas/src/world.rs`). Brushes ink, lead, clay, rust
     (1-4); front, side and top planes (F/S/T, `[` `]` move the plane); right-drag turns, shift
     right-drag pans, scroll zooms; growth level, join views, undo, clear, examples. Each pen-up
     regrows on a thread. The drawing is kept in `~/.local/state/tapestry/world/drawing.json`
     until step 4 gives it a note.
   - [x] `MeshRenderer` in `crates/render`: lit meshes and depth-tested guide lines, offscreen
     like the blobs (`examples/grown.rs` renders the demos to PNG).
   - [ ] Drawing by hand hasn't been tried yet; the pen-to-plane mapping is covered by a
     round-trip test. Screenshots: `TAPESTRY_FILL=world TAPESTRY_WORLD=sapling
     TAPESTRY_SHOT=out.png:4`.
   - Not yet through `WorldView`: grown objects aren't points in a world until step 3.
3. **Grown objects become points in `tapestry_core`**, so `.tree` rule notes and the
   timeline act on them.
4. **A world is a vault folder.** Each object's note card sits on the canvas; click it to fly
   to the object, and edit the note to change its rules.
5. **World verbs for agents** in `vault-mcp`: `grow`, `place`, `look`.

## Editing the surface (proposed, 2026-10-24)

Kaelen wants to edit the grown shape itself (cut sections away, shape the surface) without
erasing stroke data. Both fit "store inputs" as a third kind of input after strokes:

- **Prune**: click a branch to cut it and everything grown from it. Stored as the branch's
  structural id (`s1.0.2.1`). Ids never change when strokes are added, so a cut survives
  regrowth, and it can be undone or restored. The grower skips the pruned subtree, so growth
  nearby fills the space naturally.
- **Carve and add**: brushes that press into or build onto the surface. Stored as smooth
  subtract or union shapes in the distance field, each anchored to the nearest branch's id and a
  position along it (log 0006), so an edit moves with its branch when the strokes change.

## Open questions for Kaelen

1. **Where the strokes live.** A sidecar next to the note (`Oak.md` + `Oak.grow`, binary or
   JSON action list) keeps the note readable in Obsidian. The other option is a fenced block
   inside the note, which keeps one file per object. Proposed: the sidecar.
2. **Which links become knots.** All described links between two objects, or only ones whose
   description reads as a relationship ("leans toward", "grows away from")? Proposed: none
   automatically at first; a rust stroke makes a knot, and a link only shows it.
3. ~~**Is growth tied to time?**~~ Kaelen (2026-10-24): it should grow into the form, not
   appear formed. The World pane now shows each level extending from its parents
   (`tapestry_grow::stage`), and a new stroke grows only what it adds. Tying that to the
   timeline is step 3.
4. **Is a stroke on a new plane a new stem or another view?** Spike 018's lantern draws four
   stems on two planes; spike 020's automatic grouping reads a front and a side stroke as two
   views of one stem and grows two. Both are reasonable readings of the same strokes. Options:
   automatic (today, "join views" on), explicit (select a stem, then draw its other view), or
   automatic with a per-stem "split" to undo a wrong join. Proposed: explicit, with automatic
   as a toggle.
