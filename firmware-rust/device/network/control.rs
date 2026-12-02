//! Single owner for local AP requests. State describes a session, not link proof.
use core::cell::Cell;
use critical_section::Mutex;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Request { StartAp, StopAp }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum State { Unavailable, OfflineReady, Station, Ap, Switching, Stopped, Failed }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Outcome { Accepted, Busy, Unavailable }
#[derive(Clone,Copy)]
struct Control { state:State, allowed:bool, pending:Option<Request> }
static AP_LEASE:Mutex<Cell<bool>>=Mutex::new(Cell::new(false));
pub fn ap_lease()->bool{critical_section::with(|cs|AP_LEASE.borrow(cs).get())}
pub(crate) fn note_ap_lease(){critical_section::with(|cs|{if CONTROL.borrow(cs).get().state==State::Ap{AP_LEASE.borrow(cs).set(true);}});}
static STA_CONNECTED:Mutex<Cell<bool>>=Mutex::new(Cell::new(false));
pub fn sta_connected()->bool{critical_section::with(|cs|STA_CONNECTED.borrow(cs).get())}
pub(crate) fn set_sta_connected(value:bool){critical_section::with(|cs|STA_CONNECTED.borrow(cs).set(value));}
static CONTROL:Mutex<Cell<Control>>=Mutex::new(Cell::new(Control{state:State::Unavailable,allowed:false,pending:None}));
pub(crate) fn publish(state:State,allowed:bool){
    critical_section::with(|cs|{AP_LEASE.borrow(cs).set(false);STA_CONNECTED.borrow(cs).set(false);CONTROL.borrow(cs).set(Control{state,allowed,pending:None});});
}
pub fn ap_allowed()->bool{critical_section::with(|cs|CONTROL.borrow(cs).get().allowed)}
pub fn state()->State{critical_section::with(|cs|CONTROL.borrow(cs).get().state)}
pub fn toggle_ap()->Outcome{
    critical_section::with(|cs|{
        let cell=CONTROL.borrow(cs);
        let mut control=cell.get();
        if control.pending.is_some()||control.state==State::Switching{return Outcome::Busy;}
        if !control.allowed{return Outcome::Unavailable;}
        control.pending=match control.state{
            State::OfflineReady|State::Station=>Some(Request::StartAp),
            State::Ap=>Some(Request::StopAp),
            _=>return Outcome::Unavailable,
        };
        control.state=State::Switching;
        cell.set(control);
        Outcome::Accepted
    })
}
pub(crate) fn take()->Option<Request>{
    critical_section::with(|cs|{
        let cell=CONTROL.borrow(cs);
        let mut control=cell.get();
        let value=control.pending.take();
        cell.set(control);
        value
    })
}
pub(crate) async fn wait()->Request{
    loop{
        if let Some(r)=take(){return r;}
        embassy_time::Timer::after(embassy_time::Duration::from_millis(100)).await;
    }
}
