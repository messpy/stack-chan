use super::{Emotion, Eye};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub left: Eye,
    pub right: Eye,
    pub mouth_open: u8, // 0..=100
    pub breath_y: i8, // -6..=6
    pub emotion: Emotion,
}
impl Default for Pose {
    fn default() -> Self {
        Self { left: Eye::default(), right: Eye::default(), mouth_open: 0, breath_y: 0, emotion: Emotion::Neutral }
    }
}
