//! Compatibility imports for the original core API.
pub use crate::memory::{voice_memory_admission, Admission, Heap};
pub use crate::network::{Observation, OfflinePolicy};
pub use crate::power::{IdlePolicy, IdleStage};
pub use crate::system::clock::{japanese_clock, next_daily_due};
pub use crate::ai::schedule::{AiSchedule, ScheduleTracker};
pub use crate::apps::timer::{Countdown, TimerState};

#[cfg(test)]
mod tests;
