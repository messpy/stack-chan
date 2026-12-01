//! Volatile UTC clock anchored to monotonic uptime; independent of timers.
use embassy_time::Instant;
use core::cell::Cell;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};

static CLOCK: Mutex<CriticalSectionRawMutex, Cell<Option<(u64,u64,i16)>>> =
    Mutex::new(Cell::new(None));

pub fn sync(epoch: u64, offset: i16) {
    CLOCK.lock(|clock| clock.set(Some((epoch, Instant::now().as_secs(), offset))));
}

pub fn now() -> Option<(u64,i16)> {
    CLOCK.lock(|clock| clock.get().map(|(epoch, anchor, offset)|
        (epoch.saturating_add(Instant::now().as_secs().saturating_sub(anchor)), offset)))
}
