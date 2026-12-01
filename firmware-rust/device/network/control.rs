use core::cell::Cell;
use critical_section::Mutex;
#[derive(Clone,Copy,PartialEq,Eq)]
pub enum Request { StartAp, StopAp }
static REQUEST:Mutex<Cell<Option<Request>>>=Mutex::new(Cell::new(None));
pub fn request(value:Request)->bool{
    critical_section::with(|cs|{
        let cell=REQUEST.borrow(cs);
        if cell.get().is_some(){return false;}
        cell.set(Some(value));true
    })
}
pub(crate) fn take()->Option<Request>{
    critical_section::with(|cs|REQUEST.borrow(cs).take())
}
pub(crate) async fn wait()->Request{
    loop{
        if let Some(r)=take(){return r;}
        embassy_time::Timer::after(embassy_time::Duration::from_millis(100)).await;
    }
}
