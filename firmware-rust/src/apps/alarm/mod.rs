//! A single RAM-only wall-clock alarm; monotonic bounded ringing.
pub use crate::system::clock::next_daily_due;
use crate::Error;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Phase{Idle,Armed,Ringing}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Alarm{pub hour:u8,pub minute:u8,pub daily:bool,pub due:Option<i64>,ring_until:Option<u64>,next_ring:u64}
impl Alarm{
    pub const fn new()->Self{Self{hour:7,minute:0,daily:true,due:None,ring_until:None,next_ring:0}}
    pub fn phase(&self)->Phase{if self.ring_until.is_some(){Phase::Ringing}else if self.due.is_some(){Phase::Armed}else{Phase::Idle}}
    pub fn arm(&mut self,epoch:i64,hour:u8,minute:u8,daily:bool)->Result<(),Error>{
        if !(1_700_000_000_000..4_102_444_800_000).contains(&epoch){return Err(Error::InvalidInput);}
        let due=next_daily_due(epoch,hour,minute)?;
        *self=Self{hour,minute,daily,due:Some(due),ring_until:None,next_ring:0};Ok(())
    }
    pub fn cancel(&mut self){self.due=None;self.ring_until=None;}
    pub fn stop_ring(&mut self){self.ring_until=None;}
    pub fn tick(&mut self,epoch:Option<i64>,mono:u64)->bool{
        if let (Some(now),Some(due))=(epoch,self.due){
            if now>=due{
                self.due=if self.daily{next_daily_due(now,self.hour,self.minute).ok()}else{None};
                // A large forward clock correction must not ring a stale alarm.
                if now.saturating_sub(due)<60_000{self.ring_until=Some(mono.saturating_add(30_000));self.next_ring=mono;}
            }
        }
        if let Some(until)=self.ring_until{
            if mono>=until{self.ring_until=None;}
            else if mono>=self.next_ring{self.next_ring=mono.saturating_add(2000);return true;}
        }
        false
    }
}
#[cfg(test)]mod tests{use super::*;
#[test]fn once_and_daily(){
let mut a=Alarm::new();let now=1_800_000_000_000;
a.arm(now,7,0,false).unwrap();let due=a.due.unwrap();
assert!(!a.tick(Some(due-1),0));assert!(a.tick(Some(due),1));assert_eq!(a.phase(),Phase::Ringing);
assert!(!a.tick(Some(due),1000));assert!(a.tick(Some(due),2001));assert!(!a.tick(Some(due),30001));assert_eq!(a.phase(),Phase::Idle);
a.arm(now,7,0,true).unwrap();let due=a.due.unwrap();assert!(a.tick(Some(due),0));a.stop_ring();assert_eq!(a.due,Some(due+86_400_000));a.cancel();assert_eq!(a.phase(),Phase::Idle);
}
#[test]fn stale_and_invalid(){let mut a=Alarm::new();assert!(a.arm(0,7,0,true).is_err());a.arm(1_800_000_000_000,7,0,true).unwrap();let due=a.due.unwrap();assert!(!a.tick(Some(due+120000),0));assert_eq!(a.phase(),Phase::Armed);}
}
