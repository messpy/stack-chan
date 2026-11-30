//! HTTP is AP-only; assets execute in the browser, not on ESP32.
mod server;
pub use server::serve;
