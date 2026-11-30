//! Text-to-speech boundary. No synthesizer backend is implemented yet.
use crate::Error;

pub trait Synthesizer {
    /// Prepare an utterance without taking ownership of caller buffers.
    fn start(&mut self, text: &str) -> Result<(), Error>;
    /// Write PCM16 mono samples; zero means the utterance is finished.
    fn read_pcm(&mut self, output: &mut [i16]) -> Result<usize, Error>;
    fn sample_rate_hz(&self) -> u32;
}
