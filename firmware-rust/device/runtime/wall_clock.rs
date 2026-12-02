//! RAM clock anchor, with explicit RTC restore/save requests owned by the board task.
use core::cell::Cell;
use critical_section::Mutex;
use embassy_time::Instant;
use stackchan_super_core::system::rtc::valid_epoch;
static CLOCK: Mutex<Cell<Option<(u64,u64,i16)>>> = Mutex::new(Cell::new(None));
static DIRTY:Mutex<Cell<bool>>=Mutex::new(Cell::new(false));
static BATTERY:Mutex<Cell<(Option<u8>,bool)>>=Mutex::new(Cell::new((None,false)));
static RTC_STATE:Mutex<Cell<u8>>=Mutex::new(Cell::new(0));
pub fn sync(epoch:u64,offset:i16){
    if !valid_epoch(epoch)||!(-840..=840).contains(&offset){return;}
    critical_section::with(|cs|{CLOCK.borrow(cs).set(Some((epoch,Instant::now().as_millis(),offset)));DIRTY.borrow(cs).set(true);RTC_STATE.borrow(cs).set(1);});
}
pub fn restore(epoch:u64){
    if valid_epoch(epoch){critical_section::with(|cs|{if CLOCK.borrow(cs).get().is_none(){CLOCK.borrow(cs).set(Some((epoch,Instant::now().as_millis(),540)));RTC_STATE.borrow(cs).set(2);}});}
}
pub fn take_rtc_write()->bool{critical_section::with(|cs|DIRTY.borrow(cs).replace(false))}
pub fn rtc_result(ok:bool){critical_section::with(|cs|RTC_STATE.borrow(cs).set(if ok{2}else{3}));}
pub fn rtc_state()->u8{critical_section::with(|cs|RTC_STATE.borrow(cs).get())}
pub fn battery_update(value:Option<u8>,charging:bool){critical_section::with(|cs|BATTERY.borrow(cs).set((value.filter(|&n|n<=100),charging&&value.is_some())));}
pub fn battery()->(Option<u8>,bool){critical_section::with(|cs|BATTERY.borrow(cs).get())}
pub fn now()->Option<(u64,i16)>{
    let (epoch,anchor,offset)=critical_section::with(|cs| CLOCK.borrow(cs).get())?;
    Some((epoch.saturating_add(Instant::now().as_millis().saturating_sub(anchor)/1000),offset))
}
