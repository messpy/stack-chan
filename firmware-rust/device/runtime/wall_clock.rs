//! Monotonic wall-clock anchor; RTC persistence is not yet implemented.
use core::cell::Cell;
use critical_section::Mutex;
use embassy_time::Instant;
static CLOCK: Mutex<Cell<Option<(u64,u64,i16)>>> = Mutex::new(Cell::new(None));
pub fn sync(epoch:u64,offset:i16){
    critical_section::with(|cs| CLOCK.borrow(cs).set(Some((epoch,Instant::now().as_millis(),offset))));
}
pub fn now()->Option<(u64,i16)>{
    let (epoch,anchor,offset)=critical_section::with(|cs| CLOCK.borrow(cs).get())?;
    Some((epoch.saturating_add(Instant::now().as_millis().saturating_sub(anchor)/1000),offset))
}
