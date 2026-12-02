//! Bounded asynchronous API jobs. One active or retained result at a time.
//! Camera and prompt work never occupies an HTTP request while queued/running.
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::{Duration,Instant,Timer};
use stackchan_super_core::Error;
use crate::api;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Phase{Queued,Running,Completed,Failed,Cancelled}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Kind{Camera,Prompt}
enum Work{Camera,Prompt(heapless::String<192>)}
enum Output{Camera(alloc::vec::Vec<u8>),Prompt(api::Answer)}
struct Entry{id:u32,kind:Kind,phase:Phase,work:Option<Work>,output:Option<Output>,error:Option<Error>,finished:u64}
struct State{next:u32,entry:Option<Entry>}
static STATE:Mutex<RefCell<State>>=Mutex::new(RefCell::new(State{next:1,entry:None}));
const RETAIN_MS:u64=60_000;
fn now()->u64{Instant::now().as_millis()}
fn terminal(p:Phase)->bool{matches!(p,Phase::Completed|Phase::Failed|Phase::Cancelled)}
fn expire(){
    let time=now();
    let old=critical_section::with(|cs|{
        let mut s=STATE.borrow(cs).borrow_mut();
        if s.entry.as_ref().is_some_and(|e|terminal(e.phase)&&time.saturating_sub(e.finished)>=RETAIN_MS){s.entry.take()}else{None}
    });
    drop(old);
}
fn submit(kind:Kind,work:Work)->Result<u32,Error>{
    if crate::storage::request::commit_requested(){return Err(Error::Busy);}
    expire();
    critical_section::with(|cs|{
        let mut s=STATE.borrow(cs).borrow_mut();
        if s.entry.is_some(){return Err(Error::Busy);}
        let id=s.next;s.next=id.checked_add(1).ok_or(Error::Overflow)?;
        s.entry=Some(Entry{id,kind,phase:Phase::Queued,work:Some(work),output:None,error:None,finished:0});
        Ok(id)
    })
}
pub fn camera()->Result<u32,Error>{submit(Kind::Camera,Work::Camera)}
pub fn prompt(text:&str)->Result<u32,Error>{
    stackchan_super_core::ai::local_intent(text)?;
    let mut p=heapless::String::new();p.push_str(text).map_err(|_|Error::InvalidInput)?;
    submit(Kind::Prompt,Work::Prompt(p))
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Snapshot{pub id:u32,pub kind:Kind,pub phase:Phase,pub error:Option<Error>}
pub fn status(id:u32)->Option<Snapshot>{
    expire();
    critical_section::with(|cs|STATE.borrow(cs).borrow().entry.as_ref().filter(|e|e.id==id).map(|e|Snapshot{id:e.id,kind:e.kind,phase:e.phase,error:e.error}))
}
pub fn busy()->bool{critical_section::with(|cs|STATE.borrow(cs).borrow().entry.as_ref().is_some_and(|e|!terminal(e.phase)))}
pub fn cancel(id:u32)->Result<(),Error>{
    let time=now();
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();let e=s.entry.as_mut().filter(|e|e.id==id).ok_or(Error::InvalidInput)?;
        if e.phase==Phase::Cancelled{return Ok(());}
        if e.phase!=Phase::Queued{return Err(Error::Busy);}
        e.work=None;e.phase=Phase::Cancelled;e.finished=time;Ok(())
    })
}
pub fn answer(id:u32)->Result<api::Answer,Error>{
    expire();critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();let e=s.entry.as_ref().filter(|e|e.id==id).ok_or(Error::InvalidInput)?;
        match e.output.as_ref(){Some(Output::Prompt(a))=>Ok(api::Answer{handled:a.handled,reply:a.reply.clone()}),_=>Err(Error::Busy)}
    })
}
/// Explicit consume. Transfer ownership to the caller; no second frame buffer.
pub fn take_frame(id:u32)->Result<alloc::vec::Vec<u8>,Error>{
    expire();critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
        let e=s.entry.as_mut().filter(|e|e.id==id).ok_or(Error::InvalidInput)?;
        if !matches!(e.output,Some(Output::Camera(_))){return Err(Error::Busy);}
        if let Some(Output::Camera(data))=e.output.take(){s.entry=None;Ok(data)}else{Err(Error::Busy)}
    })
}
pub fn release(id:u32)->Result<(),Error>{
    let old=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
        let e=s.entry.as_ref().filter(|e|e.id==id).ok_or(Error::InvalidInput)?;
        if !terminal(e.phase){return Err(Error::Busy);}
        Ok(s.entry.take())
    })?;drop(old);Ok(())
}
#[embassy_executor::task]
pub async fn run(){
    loop{
        expire();
        let next=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();let e=s.entry.as_mut()?;
            if e.phase!=Phase::Queued{return None;}
            let w=e.work.take()?;e.phase=Phase::Running;Some((e.id,w))
        });
        if let Some((id,work))=next{
            let result=match work{Work::Camera=>api::capture().await.map(Output::Camera),Work::Prompt(p)=>api::prompt(&p).map(Output::Prompt)};
            let time=now();
            use stackchan_super_core::system::events::{Kind,Outcome};
            api::event(Kind::Job,if result.is_ok(){Outcome::Completed}else{Outcome::Failed},Some(id));
            critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if let Some(e)=s.entry.as_mut().filter(|e|e.id==id){
                match result{Ok(output)=>{e.output=Some(output);e.phase=Phase::Completed;},Err(error)=>{e.error=Some(error);e.phase=Phase::Failed;}}
                e.finished=time;
            }});
        }
        Timer::after(Duration::from_millis(25)).await;
    }
}
