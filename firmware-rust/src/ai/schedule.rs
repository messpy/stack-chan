use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AiSchedule { enabled: bool, on: u16, off: u16 }
impl AiSchedule {
    pub fn new(enabled: bool, on: u16, off: u16) -> Result<Self, Error> {
        if on > 1439 || off > 1439 || on == off { return Err(Error::InvalidInput); }
        Ok(Self { enabled, on, off })
    }
}
#[derive(Default)]
pub struct ScheduleTracker { previous: Option<i64> }
impl ScheduleTracker {
    /// JST epoch minute, not minute-of-day. No boot catch-up or large clock-jump catch-up.
    /// Caller applies the returned edge and records hardware success/failure separately.
    pub fn tick(&mut self, current: Option<i64>, settings: AiSchedule, working: bool) -> Option<bool> {
        let before = core::mem::replace(&mut self.previous, current)?;
        let current = current?;
        if !settings.enabled || working { return None; }
        let gap = current.checked_sub(before)?;
        if !(1..=5).contains(&gap) { return None; }
        for back in 0..gap {
            let minute = current.checked_sub(back)?.rem_euclid(1440) as u16;
            if minute == settings.on { return Some(true); }
            if minute == settings.off { return Some(false); }
        }
        None
    }
}
