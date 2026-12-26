//! Worlds: a whole dashboard as one `.tp` package that several devices can
//! keep open through any folder sync, with notes stored as text plus marks.

pub mod body;
pub mod markup;
pub mod notes;
pub mod world;

pub use notes::NoteInfo;
pub use world::{Manifest, World, default_cache_base, is_world};

#[cfg(test)]
mod tests;
