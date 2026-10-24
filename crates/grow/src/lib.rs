//! Objects that grow from what you draw.
//!
//! An object is stored as the rules that make it, never as its geometry: a few
//! seed vectors, knots (relationships between seeds) and growth rules. Every
//! vector, surface and mesh is regrown from that description on demand
//! (log 0006, spikes 015-020 on `origin/unity`).
//!
//! Three properties make a description a representation rather than a sim:
//!
//! - **deterministic**: the same description gives the same vectors, bit for
//!   bit, on any machine. Only `+ - * / sqrt` touch geometry and randomness is
//!   a hash of each vector's id.
//! - **additive**: growing level N+1 never moves anything in level N.
//! - **local**: detail grown in one region equals the whole expansion there.
//!
//! Ids are structural paths from the seed (`trunk.2.0.1`), never counters, so
//! the same vector has the same name however much of the object was grown.
//!
//! `vectors` ports spike 015's grower, `strokes` spike 018's stroke fitter
//! (pen strokes to seeds, knots and mass), `surface` spike 017's mesher and
//! `views` spikes 019c/020 (several views of a stem fused into one 3D stem). Their tests check each port
//! against output the JS spike itself wrote (`tests/*.json`).

pub mod strokes;
pub mod surface;
pub mod vectors;
pub mod views;

pub use vectors::{
    Attractor, Description, Growth, Knot, KnotKind, Options, RuleOverrides, Rules, SeedSpec, Vector,
    canonical, expand, expand_region, expand_where, max_len_at, stage, stage_with,
};
