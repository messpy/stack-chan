//! Connectivity policy; Wi-Fi and transport drivers are not implemented here.
pub mod offline;
pub use offline::{Observation, OfflinePolicy};
