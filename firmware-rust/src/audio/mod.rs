//! PCM audio planning. Capture/playback hardware still requires a device adapter.
pub mod buffer;
pub use buffer::{Plan, PlaybackBuffer, Segment};

pub mod tone;

pub mod capture;

pub mod wav;

pub mod stream;

pub mod sound_path;
pub mod sound_selection;
