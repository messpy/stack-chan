//! Speech-to-text boundary. No recognizer backend is implemented yet.
//! The caller supplies PCM16 mono and an output buffer; no heap is required.
use crate::Error;

pub trait Recognizer {
    /// Returns the number of UTF-8 bytes written on success.
    /// Implementations must reject unsupported sample rates or insufficient output.
    fn recognize(&mut self, pcm: &[i16], sample_rate_hz: u32, text: &mut [u8]) -> Result<usize, Error>;
}
