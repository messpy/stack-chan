//! Shared fixed-capacity scheduling and notification policy.
pub use crate::system::clock::next_daily_due;
use crate::{Error,apps::{alarm::{Alarm,Phase as AlarmPhase},timer::controller::{Controller,Phase}}};
pub const CAPACITY:usize=8;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Kind{Timer,Alarm}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(u8)]
pub enum Tone{Standard=0,Low=1,High=2}
impl Tone{
    pub fn from_u8(n:u8)->Option<Self>{match n{0=>Some(Self::Standard),1=>Some(Self::Low),2=>Some(Self::High),_=>None}}
    pub fn frequency(self)->u32{match self{Self::Standard=>1047,Self::Low=>660,Self::High=>1320}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Sounds{pub timer:Tone,pub alarm:Tone}
impl Sounds{
    pub const fn new()->Self{Self{timer:Tone::Standard,alarm:Tone::Standard}}
    pub fn select(&mut self,kind:Option<Kind>,tone:Tone){if kind!=Some(Kind::Alarm){self.timer=tone;}if kind!=Some(Kind::Timer){self.alarm=tone;}}
    pub fn get(self,kind:Kind)->Tone{match kind{Kind::Timer=>self.timer,Kind::Alarm=>self.alarm}}
}
enum Entry{Timer(Controller),Alarm(Alarm)}
struct Job{id:u32,entry:Entry}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Row{pub id:u32,pub kind:Kind,pub remaining:u32,pub hour:u8,pub minute:u8,pub daily:bool,pub ringing:bool}
impl Job{
    fn row(&self,now:u64)->Row{match &self.entry{
        Entry::Timer(t)=>Row{id:self.id,kind:Kind::Timer,remaining:t.remaining(now),hour:0,minute:0,daily:false,ringing:t.phase()==Phase::Ringing},
        Entry::Alarm(a)=>Row{id:self.id,kind:Kind::Alarm,remaining:0,hour:a.hour,minute:a.minute,daily:a.daily,ringing:a.phase()==AlarmPhase::Ringing}
    }}
    fn live(&self)->bool{match &self.entry{Entry::Timer(t)=>matches!(t.phase(),Phase::Running|Phase::Ringing),Entry::Alarm(a)=>a.phase()!=AlarmPhase::Idle}}
}
pub struct Scheduler{slots:[Option<Job>;CAPACITY],next_id:u32,cursor:usize}
impl Scheduler{
    pub const fn new()->Self{Self{slots:[const{None};CAPACITY],next_id:1,cursor:0}}
    pub fn rows(&self,now:u64)->[Option<Row>;CAPACITY]{core::array::from_fn(|i|self.slots[i].as_ref().map(|j|j.row(now)))}
    pub fn count(&self)->usize{self.slots.iter().flatten().count()}
    fn insert(&mut self,entry:Entry)->Result<u32,Error>{
        let slot=self.slots.iter_mut().find(|s|s.is_none()).ok_or(Error::Busy)?;
        let id=self.next_id;self.next_id=id.checked_add(1).ok_or(Error::Busy)?;
        *slot=Some(Job{id,entry});Ok(id)
    }
    pub fn timer(&mut self,now:u64,seconds:u32)->Result<u32,Error>{let mut t=Controller::new();t.start(now,seconds)?;self.insert(Entry::Timer(t))}
    pub fn alarm(&mut self,epoch:i64,hour:u8,minute:u8,daily:bool)->Result<u32,Error>{let mut a=Alarm::new();a.arm(epoch,hour,minute,daily)?;self.insert(Entry::Alarm(a))}
    pub fn cancel(&mut self,id:u32)->bool{if let Some(s)=self.slots.iter_mut().find(|s|s.as_ref().is_some_and(|j|j.id==id)){*s=None;true}else{false}}
    pub fn cancel_kind(&mut self,kind:Kind){for s in &mut self.slots{if s.as_ref().is_some_and(|j|j.row(0).kind==kind){*s=None;}}}
    pub fn stop_ringing(&mut self){for s in &mut self.slots{if let Some(j)=s{match &mut j.entry{Entry::Timer(t) if t.phase()==Phase::Ringing=>t.stop(),Entry::Alarm(a)=>a.stop_ring(),_=>{}}if !j.live(){*s=None;}}}}
    pub fn first(&self,kind:Kind,now:u64)->Option<Row>{self.slots.iter().flatten().map(|j|j.row(now)).filter(|r|r.kind==kind).min_by_key(|r|(!r.ringing,if kind==Kind::Timer{r.remaining}else{r.id}))}
    pub fn ringing(&self)->bool{self.slots.iter().flatten().any(|j|j.row(0).ringing)}
    /// Advance every job even when audio is busy. Rotate priority for simultaneous rings.
    pub fn tick(&mut self,epoch:Option<i64>,now:u64)->Option<Kind>{
        let mut ready=[None;CAPACITY];
        for (i,s) in self.slots.iter_mut().enumerate(){if let Some(j)=s{
            let ring=match &mut j.entry{Entry::Timer(t)=>t.tick(now),Entry::Alarm(a)=>a.tick(epoch,now)};
            if ring{ready[i]=Some(j.row(now).kind);}
            if !j.live(){*s=None;}
        }}
        for n in 0..CAPACITY{let i=(self.cursor+n)%CAPACITY;if let Some(kind)=ready[i]{self.cursor=(i+1)%CAPACITY;return Some(kind);}}
        None
    }
}
#[cfg(test)]mod tests{
use super::*;
#[test]fn simultaneous_and_independent_cancel(){let mut s=Scheduler::new();let a=s.timer(0,10).unwrap();let b=s.timer(0,20).unwrap();assert!(s.cancel(a));assert_eq!(s.first(Kind::Timer,0).unwrap().id,b);assert_eq!(s.tick(None,10000),None);assert_eq!(s.tick(None,20000),Some(Kind::Timer));s.stop_ringing();assert_eq!(s.count(),0);}
#[test]fn shared_capacity_and_daily(){let mut s=Scheduler::new();let epoch=1_800_000_000_000;let due=next_daily_due(epoch,7,0).unwrap();s.alarm(epoch,7,0,true).unwrap();for _ in 1..CAPACITY{s.timer(0,10).unwrap();}assert_eq!(s.timer(0,10),Err(Error::Busy));assert!(s.tick(Some(due),10000).is_some());assert!(s.tick(Some(due),12000).is_some());s.stop_ringing();assert_eq!(s.count(),1);assert!(!s.ringing());assert_eq!(s.tick(Some(due+86_400_000),13000),Some(Kind::Alarm));}
#[test]fn sounds_shared_or_separate(){let mut s=Sounds::new();s.select(None,Tone::Low);s.select(Some(Kind::Timer),Tone::High);assert_eq!(s.get(Kind::Timer),Tone::High);assert_eq!(s.get(Kind::Alarm),Tone::Low);}
}
