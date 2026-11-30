use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerState { Scheduled, Pending, Stopped }
pub struct Countdown { deadline: u64, state: TimerState }
impl Countdown {
    pub fn new(now_ms: u64, seconds: u32) -> Result<Self, Error> {
        if !(10..=7200).contains(&seconds) { return Err(Error::InvalidInput); }
        Ok(Self { deadline: now_ms.checked_add(u64::from(seconds)*1000).ok_or(Error::Overflow)?, state: TimerState::Scheduled })
    }
    pub fn remaining_ms(&self, now_ms: u64) -> u64 {
        if self.state == TimerState::Scheduled { self.deadline.saturating_sub(now_ms) } else { 0 }
    }
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.state == TimerState::Scheduled && now_ms >= self.deadline {
            self.state = TimerState::Pending; true
        } else { false }
    }
    pub fn stop(&mut self) { self.state = TimerState::Stopped; }
    pub fn state(&self) -> TimerState { self.state }
}

pub mod controller;
