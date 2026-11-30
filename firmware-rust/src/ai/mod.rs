//! AI conversation and scheduling. Only schedule policy is implemented.
pub mod schedule;
use crate::Error;

pub trait Conversation {
    /// Returns the number of UTF-8 bytes written to reply, or an explicit error.
    fn respond(&mut self, prompt: &str, reply: &mut [u8]) -> Result<usize, Error>;
}
