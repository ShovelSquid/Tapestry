//! The nested-folder canvas space: f64 per-folder frames, one camera over
//! them, and one visible list that both drawing and hit testing walk.
//!
//! Named `space`, not `canvas`: `Tab::Canvas` is the particle simulation.
//! Everything is drawn in plain screen coordinates, so egui text, IME and
//! widget hit testing need no layer transform.

// Nothing outside the module uses it until 03-04 wires the view; 03-04 removes this.
#![allow(dead_code)]

pub mod camera;
pub mod frames;
pub mod pick;
#[cfg(test)]
pub mod test_support;
