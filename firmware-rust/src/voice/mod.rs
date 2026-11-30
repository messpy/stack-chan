//! Text commands, separate from speech recognition and synthesis.
pub mod command;
pub mod offline;
pub use command::{Command, Controller, Decision};
pub use offline::{offline_text, LocalAction};
#[cfg(test)]
mod tests;
