//! Ports of archive-memory-policy, archive-offline-policy, archive-idle-policy,
//! archive-reminder-time and archive-ai-schedule. No device I/O.
use crate::Error;

#[derive(Debug, PartialEq, Eq)]
pub struct Heap { pub internal_free: u32, pub internal_largest: u32 }
#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    Unmeasured,
    Pass,
    Blocked { free_shortfall: u32, largest_shortfall: u32 },
}
pub fn voice_memory_admission(heap: Option<Heap>, opus: bool) -> Admission {
    let Some(h) = heap else { return Admission::Unmeasured };
    let free_shortfall = ((if opus {112u32} else {80}) * 1024).saturating_sub(h.internal_free);
    let largest_shortfall = (24u32 * 1024).saturating_sub(h.internal_largest);
    if free_shortfall == 0 && largest_shortfall == 0 { Admission::Pass }
    else { Admission::Blocked { free_shortfall, largest_shortfall } }
}

#[derive(Default, Debug)]
pub struct OfflinePolicy { age: u32, absent: u8, entered: bool }
#[derive(Default)]
pub struct Observation { pub enabled: bool, pub usb: bool, pub wifi: bool, pub setup: bool, pub busy: bool }
impl OfflinePolicy {
    /// Call once per second. Returns a request to enter, never to enable cloud AI.
    pub fn observe(&mut self, o: Observation) -> bool {
        self.age = self.age.saturating_add(1);
        if !o.enabled || o.usb || o.wifi {
            self.absent = 0; self.entered = false; return false;
        }
        if self.age < 30 || o.setup { self.absent = 0; return false; }
        self.absent = self.absent.saturating_add(1).min(10);
        self.absent >= 10 && !self.entered && !o.busy
    }
    pub fn entered_offline(&mut self) { self.entered = true; }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IdleStage { #[default] Awake, Drowsy, Deep }
#[derive(Default)]
pub struct IdlePolicy { ms: u32, stage: IdleStage }
impl IdlePolicy {
    pub fn stage(&self) -> IdleStage { self.stage }
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        self.ms = self.ms.saturating_add(elapsed_ms).min(1_800_000);
        let next = if self.ms >= 1_800_000 { IdleStage::Deep }
            else if self.ms >= 600_000 { IdleStage::Drowsy } else { IdleStage::Awake };
        let changed = next != self.stage;
        self.stage = next; changed
    }
    pub fn activity(&mut self) -> bool {
        let changed = self.stage != IdleStage::Awake;
        *self = Self::default(); changed
    }
}

const JST_MS: i64 = 9 * 3_600_000;
const DAY_MS: i64 = 86_400_000;
pub fn next_daily_due(now_ms: i64, hour: u8, minute: u8) -> Result<i64, Error> {
    if hour > 23 || minute > 59 { return Err(Error::InvalidInput); }
    let local = now_ms.checked_add(JST_MS).ok_or(Error::Overflow)?;
    let day = local.div_euclid(DAY_MS);
    let start = day.checked_mul(DAY_MS).and_then(|x| x.checked_sub(JST_MS)).ok_or(Error::Overflow)?;
    let due = start.checked_add(i64::from(hour)*3_600_000 + i64::from(minute)*60_000).ok_or(Error::Overflow)?;
    if due > now_ms { Ok(due) } else { due.checked_add(DAY_MS).ok_or(Error::Overflow) }
}
pub fn japanese_clock(epoch_ms: i64) -> Result<(u8,u8), Error> {
    let ms = epoch_ms.checked_add(JST_MS).ok_or(Error::Overflow)?.rem_euclid(DAY_MS);
    Ok(((ms / 3_600_000) as u8, ((ms / 60_000) % 60) as u8))
}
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn memory_thresholds() {
        assert_eq!(voice_memory_admission(None, true), Admission::Unmeasured);
        assert_eq!(voice_memory_admission(Some(Heap {internal_free:101135,internal_largest:24576}),true),Admission::Blocked{free_shortfall:13553,largest_shortfall:0});
        assert_eq!(voice_memory_admission(Some(Heap {internal_free:81920,internal_largest:24576}),false),Admission::Pass);
    }
    #[test] fn offline_debounce_and_reconnect() {
        let mut p=OfflinePolicy::default();
        for _ in 0..38 { assert!(!p.observe(Observation{enabled:true,..Default::default()})); }
        assert!(p.observe(Observation{enabled:true,..Default::default()}));
        p.entered_offline();
        assert!(!p.observe(Observation{enabled:true,..Default::default()}));
        assert!(!p.observe(Observation{enabled:true,wifi:true,..Default::default()}));
        for _ in 0..9 { assert!(!p.observe(Observation{enabled:true,..Default::default()})); }
        assert!(p.observe(Observation{enabled:true,..Default::default()}));
    }
    #[test] fn idle_and_timer() {
        let mut p=IdlePolicy::default();
        assert!(!p.advance(599999)); assert!(p.advance(1)); assert_eq!(p.stage(),IdleStage::Drowsy);
        assert!(p.advance(u32::MAX)); assert_eq!(p.stage(),IdleStage::Deep); assert!(p.activity());
        let mut t=Countdown::new(100,10).unwrap(); assert_eq!(t.remaining_ms(1000),9100);
        assert!(!t.tick(10099)); assert!(t.tick(10100)); assert!(!t.tick(10101)); t.stop();
        assert_eq!(t.state(),TimerState::Stopped);
    }
    #[test] fn jst_alarm_and_schedule() {
        assert_eq!(japanese_clock(0),Ok((9,0)));
        assert_eq!(next_daily_due(0,9,0),Ok(86400000));
        assert_eq!(next_daily_due(0,9,1),Ok(60000));
        assert_eq!(next_daily_due(0,24,0),Err(Error::InvalidInput));
        let s=AiSchedule::new(true,0,1439).unwrap(); let mut t=ScheduleTracker::default();
        assert_eq!(t.tick(Some(1438),s,false),None);
        assert_eq!(t.tick(Some(1439),s,false),Some(false));
        assert_eq!(t.tick(Some(1440),s,false),Some(true));
        assert_eq!(t.tick(Some(2880),s,false),None);
        assert_eq!(t.tick(None,s,false),None);
        assert_eq!(t.tick(Some(4320),s,false),None);
    }
}
