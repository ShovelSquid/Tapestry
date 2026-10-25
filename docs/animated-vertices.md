# Animated vertices and semantic painting

Draft, 2026-10-24, from a conversation with Kaelen on `ws/grow`. Nothing here is built yet
except what `GROW.md` lists.

## The idea

Model by drawing vertices in 3D and letting rules move them. A shape is whatever its vertices
form at a moment: you draw the starting pose, write how it behaves, and watch it move,
settle or grow. Appearance is painted on top with meaning ("wet moss", "hammered copper"),
not pixels, and rendered from that meaning, live and editable.

Three layers, kept apart (spec principle 10, authority vs appearance):

| Layer | What it is | Stored as |
|---|---|---|
| **Vertices** | points in 3D with velocity and properties, joined by edges | strokes (data-drawing action lists) |
| **Rules** | how vertices move and change | rule lines in the object's note |
| **Appearance** | what the surface looks like | semantic paint and note text; rendered images are a cache |

Only the first two decide what happens. Appearance reads them and never feeds back.

## Vertices and surfaces

- **A stroke is a vertex chain**: its samples, thinned (the streaming fit keeps early vertices
  fixed while a stroke is drawn), joined by edges in drawing order.
- **Surfaces come from vertices**, three ways:
  - *Tube*: capsules around edges, meshed by `tapestry_grow::surface` (built).
  - *Loft*: two strokes skinned into a ribbon or sheet between them.
  - *Patch*: a stroke that closes on itself, filled.
- The world pane's tools place vertices: planes (F/S/T), R to face the camera, C to centre the
  plane on a stroke, `[` `]` to move it.

## The rule vocabulary

Every rule line adds one term to each step of a deterministic simulation; the simulation is
the sum of its lines. Lines name **who** (a stroke, an object, a brush, a drawn region, all),
a **verb**, and modifiers.

| Verb | Maths | Example line |
|---|---|---|
| **holds** | distance / angle constraints (position-based dynamics) | `the rim holds` |
| **springs back** | constraint toward the drawn pose | `the stem springs back softly` |
| **falls** | constant acceleration | `everything falls` |
| **pulls / pushes** | pairwise force with a falloff | `moons pull moons by 1/d²` |
| **follows** | match neighbours' velocity | `fish follow fish within 2` |
| **flows along** | advection by a field or a drawn path | `leaves flow along the wind stroke` |
| **spreads** | diffusion over neighbours | `heat spreads 0.4` |
| **grows / decays** | rate of change, dX/dt | `length grows 10%/s while warm` |
| **becomes** | conversion at a threshold | `water becomes ice at heat -1` |
| **makes** | spawning | `the cloud makes drops 5/s` |
| **branches** | spike 015's growth, as one verb | `the trunk branches 4 levels` |

Modifiers: `within <d> of <who>`, `where <region>`, `while <condition>`, `at <rate>`, and
`by <falloff>`. A rate may be a small expression (`u·v²`). A falloff or a region may be
**drawn**: a curve stroke is a function, a closed stroke is a region, a path stroke is a flow.

### Ten simulations, written in it

The test for the vocabulary: each should read cleanly in a few lines. Gaps found so far are
marked.

1. **Rope**: `the strand holds` · `the strand falls` · `the strand's first vertex stays`.
   *Gap: pinning needs a word; `stays` is a candidate (holds to a fixed point).*
2. **Cloth**: loft two strokes, then `the sheet holds` · `the sheet falls` · `the top edge stays`.
3. **Jelly**: `the blob holds softly` · `the blob springs back` · `the blob falls`.
4. **Orbits**: `moons pull moons by 1/d²` · `the sun stays`.
5. **Flock**: `birds push birds within 1` · `birds follow birds within 3` · `birds pull birds within 6`.
6. **Heat**: `heat spreads 0.4` · `the stove makes heat 2/s` · `heat decays 1%/s`.
7. **Gray–Scott patterns**: `u spreads 1.0` · `v spreads 0.5` · `u becomes v at rate u·v²` ·
   `u grows 0.055·(1−u)` · `v decays 0.117·v`. *Gap: needs fields (values over a surface or
   grid), not only vertices.*
8. **Predator–prey**: `rabbits grow 0.6·rabbits` · `rabbits decay 0.02·rabbits·foxes` ·
   `foxes grow 0.01·rabbits·foxes` · `foxes decay 0.4·foxes`. *Works on quantities alone;
   spatially, add `rabbits spread`, `foxes flow along rabbits`.*
9. **Waves**: `the surface springs back` · `each vertex pulls its neighbours` (a membrane).
   *Gap: second-order dynamics need velocity kept between steps (it is, under PBD).*
10. **Fire on a drawn tree**: `heat spreads 0.3 where wood` · `wood becomes ash at heat 1 ±60%`
    (today's canvas rule, lifted to vertices).

## Semantic painting

Paint meaning onto vertices and surfaces: every vertex (or region, or object) carries a short
description from a semantic brush or its note ("wet moss", "rusted iron", "glowing at the
tips"). A renderer turns geometry plus meaning into an image:

1. Render the authoritative passes from the 3D scene: depth, normals, and an ID mask whose
   regions each carry a description.
2. A diffusion model draws the frame, guided by the depth and normal passes (ControlNet) and
   by region prompts from the ID mask.
3. Editing a description or repainting a region regenerates only that region (masked
   inpainting), so changes are quick and the rest holds still.
4. Keeping it steady as the camera moves: fixed seeds, img2img from the previous frame, and
   eventually baking generated appearance back onto the surface (vertex colours or textures)
   as a cache that's regenerated when its meaning changes.

### Running it

Findings from a search on 2026-10-24 (third-party numbers, unverified here):

- **Local, real time**: single-step distilled models converted to CoreML reach about 15 fps at
  512² on an M4 Max and about 23 fps on an M3 Ultra for img2img (SDXS-512). Estimates for
  smaller chips are lower (about 5–8 fps on M1/M2). StreamDiffusion reaches about 94 fps
  with SD-Turbo on an RTX 4090. On a MacBook Air, expect a few frames a second: fine for
  "edit and see it a moment later", not yet a fluid 60 fps.
- **Free cloud**: nothing real-time and unlimited. Cloudflare Workers AI gives 10,000
  neurons a day free (FLUX.1 schnell, tens to a couple of hundred images a day by differing
  estimates); Pollinations.ai needs no key but is rate-limited; Gemini's AI Studio free tier
  allows about 500 image requests a day. These suit stills and keyframes, not live preview.

Recommended split: local single-step model for live preview while editing, a stronger model
(local or a free tier) for settled frames.

## First slices

1. **Vertices that move**: strokes become vertex chains; `holds`, `springs back`, `pulls`,
   `falls`; a rule card beside the world that reloads live; play and scrub. Success: draw a
   hoop and hanging strands, write "the strands hold and fall", press play, watch them drape.
2. **Lofts**: two strokes skinned into a sheet, so cloth and membranes work.
3. **Semantic paint, offline**: a semantic brush stores descriptions on vertices; export
   depth, normal and ID passes plus region prompts; render a still through a local model.
4. **Semantic paint, live**: the preview loop on a single-step model, masked regeneration on
   edits.

## Photos as views (idea, 2026-10-24)

Kaelen: take real photos, paint on them, and keep the data with the image so future renderers
can render that exact point and angle; read the pixels to guess depth, materials and objects.

A photo is a **view**: a camera with a pose, like a drawing plane but a frustum. That makes it
fit what's built:

- **Painting on a photo lifts into 3D.** With a depth map, every pen sample on the photo has a
  depth, so a stroke drawn on the image becomes a 3D stroke where the thing really is. Without
  depth, a stroke constrains a ray; several photos of one scene are then multi-view fusion
  (spike 020) with rays instead of planes.
- **Semantic paint on a photo** labels regions ("rusted gate", "wet stone"); projected through
  depth it lands on the 3D surface, ready for the semantic renderer.
- **Reading the photo** (models that run locally, as of mid-2026 knowledge): metric depth and
  focal length from one image (Apple Depth Pro, Depth Anything V2); object masks (Segment
  Anything 2); normals and material maps (Marigold, intrinsic decomposition such as RGB↔X);
  region descriptions from a vision-language model; whole scenes from several photos as
  Gaussian splats (Brush, written in Rust on wgpu, runs on a Mac); single objects to 3D meshes
  (TRELLIS, Stable Fast 3D).

What's stored, following "store inputs":

| Kind | Example | Stored |
|---|---|---|
| Input | the photo, untouched; your strokes and semantic paint; your corrections | yes |
| Derived | estimated depth, normals, masks, materials, camera pose | as a cache, with the model and version that made it, regenerable |

Where: a note per photo (Obsidian-readable) pointing at the photo and its layers (16-bit depth
PNG, ID mask, normals), and, for portability, the same written into exported images as XMP
metadata (iPhone portrait photos and Google's dynamic-depth JPEGs already carry depth this way;
OpenEXR holds any number of channels for a full layer stack).

First experiment: one photo, depth estimated locally, shown in the World pane as a relief seen
from its own camera; strokes painted on it land in 3D.

## Regions as objects (idea, 2026-10-24)

Beyond depth: select a general region of any image (photo, sketch, abstract piece) and say
what it is. The selection becomes an **object with a note**, the same loop as everything
else:

- **Select**: lasso or brush a region by hand (no model needed); later, click and let a
  segmenter (Segment Anything) propose the outline, then correct it.
- **Define**: the region's note says *what* it is (name, description, material, mood), *where*
  it is (in front of, behind, on, inside other regions; a depth order; or nothing, for
  abstract work), and *how* it behaves (rule lines).
- **Relate**: described links between region notes are relations: `[[gate]]` "leans on"
  `[[wall]]`, `[[sun]]` "behind" `[[hills]]`. Relations about position can order and place
  regions in 3D without any depth model; others are just meaning.
- **Use**: the semantic renderer reads each region's description as its prompt; the world
  reads positions and relations; the simulation reads the rule lines.

Stored as inputs: the image untouched, and each region's note, its outline in the
frontmatter (`outline: "x y, x y, ..."` in image pixels, a plain string Obsidian won't read as
links). A segmenter's mask would sit beside the note as a PNG, a cache until you accept it.

Built (2026-10-24): **Regions** in the Cmd-K palette (`apps/canvas/src/regions.rs`). Open an
image by path or drop it on the window; it's copied to `<vault>/Regions/<name>/` with a note of
its own. Left-drag lassos, Enter names the region and writes its note, click selects, and the
side panel edits the note and adds relations (`- leans on [[Wall]]`), drawn as labelled arrows.
"Move to trash" uses the vault's `.trash`. Edits made elsewhere show within a second.

Built (2026-10-24): **diorama**. The Regions pane's "diorama" button stands the image's
regions up in World (`apps/canvas/src/diorama.rs`): each region cut from the picture and puffed
from its outline (sketch inflation, as in Teddy and Monster Mash), in front of the whole
picture as a backdrop. Depth: `depth:` in a note's frontmatter places it outright; otherwise
"behind", "in front of" and "on"/"against" relations order the layers; regions nothing relates
stand by size, bigger further back. Puff and layer spacing are sliders in World. The backdrop
still shows what a region covered, so it repeats behind a piece that moved forward: filling
that hole is a natural first job for the neural renderer (inpainting).
