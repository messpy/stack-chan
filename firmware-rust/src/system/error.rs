#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    Overflow,
    Busy,
    RateLimited,
    NotConfigured,
    Unsupported,
}
