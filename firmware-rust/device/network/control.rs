//! Single owner for local AP requests. State describes a session, not link proof.
use core::cell::Cell;
use critical_section::Mutex;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Request { StartAp, StopAp, SaveSettings }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum State { Unavailable, OfflineReady, Station, Ap, Switching, Stopped, Failed }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Outcome { Accepted, Busy, Unavailable }
#[derive(Clone,Copy)]
struct Control { state:State, allowed:bool, pending:Option<Request> }
static STA_CONNECTED:Mutex<Cell<bool>>=Mutex::new(Cell::new(false));
pub fn sta_connected()->bool{critical_section::with(|cs|STA_CONNECTED.borrow(cs).get())}
pub(crate) fn set_sta_connected(value:bool){critical_section::with(|cs|STA_CONNECTED.borrow(cs).set(value));}
static CONTROL:Mutex<Cell<Control>>=Mutex::new(Cell::new(Control{state:State::Unavailable,allowed:false,pending:None}));
pub(crate) fn publish(state:State,allowed:bool){
    critical_section::with(|cs|{STA_CONNECTED.borrow(cs).set(false);CONTROL.borrow(cs).set(Control{state,allowed,pending:None});});
}
pub fn ap_allowed()->bool{critical_section::with(|cs|CONTROL.borrow(cs).get().allowed)}
pub fn state()->State{critical_section::with(|cs|CONTROL.borrow(cs).get().state)}
pub fn toggle_ap()->Outcome{set_ap(state()!=State::Ap)}
/// Desired-state operation: repeated start/stop never reverses the request.
pub fn set_ap(enabled:bool)->Outcome{
    if crate::storage::request::commit_requested(){return Outcome::Busy;}
    critical_section::with(|cs|{
        let cell=CONTROL.borrow(cs);let mut c=cell.get();
        if c.pending.is_some()||c.state==State::Switching{return Outcome::Busy;}
        if enabled&&c.state==State::Ap||!enabled&&matches!(c.state,State::OfflineReady|State::Station|State::Stopped){return Outcome::Accepted;}
        if !c.allowed{return Outcome::Unavailable;}
        c.pending=match (enabled,c.state){
            (true,State::OfflineReady|State::Station)=>Some(Request::StartAp),
            (false,State::Ap)=>Some(Request::StopAp),
            _=>return Outcome::Unavailable,
        };
        c.state=State::Switching;cell.set(c);Outcome::Accepted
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
        if crate::storage::request::commit_ready(){return Request::SaveSettings;}
        if let Some(r)=take(){return r;}
        embassy_time::Timer::after(embassy_time::Duration::from_millis(100)).await;
    }
}
