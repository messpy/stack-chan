//! Second-core servo owner. No movement until an authenticated explicit request.
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::{Duration,Instant,Timer};
use stackchan_super_core::{Error,motion::{self,Direction,Target}};
use crate::board::HeadTy;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum State{Disabled,Unavailable,Ready,Queued,Commanded,PositionReadback,Failed}
#[derive(Clone,Copy)]
struct Shared{state:State,pending:Option<(Direction,bool,u64)>,last:Option<Direction>}
static SHARED:Mutex<RefCell<Shared>>=Mutex::new(RefCell::new(Shared{state:State::Disabled,pending:None,last:None}));
fn now()->u64{Instant::now().as_millis()}
pub fn unavailable(){critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().state=State::Unavailable);}
pub fn status()->(State,Option<Direction>){critical_section::with(|cs|{let s=SHARED.borrow(cs).borrow();(s.state,s.last)})}
pub fn request(d:Direction)->Result<(),Error>{queue(d,false)}
pub fn request_jog(d:Direction)->Result<(),Error>{if d==Direction::Center{return Err(Error::InvalidInput);}queue(d,true)}
fn queue(d:Direction,jog:bool)->Result<(),Error>{critical_section::with(|cs|{
    let mut s=SHARED.borrow(cs).borrow_mut();
    match s.state{
        State::Ready|State::PositionReadback=>{},
        State::Queued|State::Commanded=>return Err(Error::Busy),
        _=>return Err(Error::Unsupported),
    }
    s.pending=Some((d,jog,now()));s.last=Some(d);s.state=State::Queued;Ok(())
})}
fn set_state(state:State){critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().state=state);}
fn take()->Option<(Direction,bool,u64)>{critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().pending.take())}
async fn move_once(head:&mut HeadTy,target:Target)->bool{
    let Some(current)=head.super_read_position() else{return false};
    if !motion::allowed_move(current,target){return false;}
    if !head.super_command(target){return false;}
    set_state(State::Commanded);
    Timer::after(Duration::from_millis(650)).await;
    for _ in 0..3{
        if head.super_read_position().is_some_and(|p|motion::reached(p,target)){return true;}
        Timer::after(Duration::from_millis(200)).await;
    }
    false
}
async fn move_request(head:&mut HeadTy,d:Direction,jog:bool)->bool{
    if !jog{return move_once(head,motion::target(d)).await;}
    let Some(from)=head.super_read_position()else{return false;};
    let Some(to)=motion::jog(from,d)else{return false;};
    if from==to{return true;}
    move_once(head,to).await
}
#[embassy_executor::task]
pub async fn run(mut head:HeadTy){
    // A failed or out-of-calibration starting pose prevents all commands.
    if !head.super_read_position().is_some_and(motion::in_bounds){
        unavailable();log::warn!("[head] state=unavailable reason=initial_position");return;
    }
    set_state(State::Ready);log::info!("[head] state=ready");
    loop{
        if let Some((direction,jog,queued))=take(){
            if now().saturating_sub(queued)>2000{set_state(State::Ready);}
            else if move_request(&mut head,direction,jog).await{
                set_state(State::PositionReadback);
                log::info!("[head] state=position_readback direction={:?} visual_verified=false",direction);
            }else{
                // Best effort torque release on fault; physical release is not confirmed.
                let released=head.super_release();
                set_state(State::Failed);
                log::warn!("[head] state=failed release_commanded={} restart_required=true",released);
            }
        }
        Timer::after(Duration::from_millis(50)).await;
    }
}
