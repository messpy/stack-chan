//! Native SimpleFace, migrated from stackchan-super (31a06776).
//! Geometry, pose, animation and rasterization remain independent of LCD I/O.
pub mod animation;
pub mod expression;
pub mod eye;
pub mod mouth;
pub mod renderer;
pub mod state;

pub use animation::Motion;
pub use expression::Emotion;
pub use eye::Eye;
pub use mouth::mouth_rect;
pub use renderer::{render_band, white_pixel, Tile, HEIGHT, MAX_BAND_BYTES, TILES, WIDTH};
pub use state::Pose;

#[cfg(test)]
mod tests;
