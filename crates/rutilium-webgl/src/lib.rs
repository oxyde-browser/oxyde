//! WebGL 1 and 2 drawn by the processor.
//!
//! A page's shaders never reach a graphics driver: they are compiled to the
//! instructions of a small machine ([`vm`]) and run in the process of the
//! page, where the sandbox keeps them. Nothing here is `unsafe`, needs a
//! graphics card or a C library, so the same code serves every system. The
//! price is speed: fine for the decorations, charts and small scenes of
//! ordinary pages, too slow for games.
//!
//! [`glsl`] compiles the shaders, [`draw`] turns vertices into triangles and
//! [`raster`] triangles into pixels; [`Context`] keeps the state that the
//! functions of WebGL change.

mod context;
mod draw;
mod format;
pub mod gl;
mod glsl;
mod math;
mod program;
mod raster;
#[cfg(test)]
mod tests;
mod texture;
mod vm;

pub use context::*;
