#![no_std]
#![forbid(unsafe_code)]

pub mod policy;
pub mod playback;
pub mod infrared;
pub mod camera;
pub mod voice;
pub mod face;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    Overflow,
    Busy,
    RateLimited,
    NotConfigured,
    Unsupported,
}
