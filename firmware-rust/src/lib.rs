#![no_std]
#![forbid(unsafe_code)]

pub mod ai;
pub mod apps;
pub mod audio;
pub mod camera;
pub mod face;
pub mod infrared;
pub mod memory;
pub mod motion;
pub mod network;
pub mod power;
pub mod storage;
pub mod stt;
pub mod system;
pub mod touch;
pub mod tts;
pub mod ui;
pub mod voice;

// Stable compatibility paths for the initial device overlay and tests.
pub mod playback;
pub mod policy;
pub use system::error::Error;
