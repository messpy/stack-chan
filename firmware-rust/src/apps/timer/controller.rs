//! Single monotonic timer; no hardware dependency.
use super::Countdown;
use crate::Error;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Phase { Idle,Running,Ringing,Finished }
pub struct Controller { timer:Option<Countdown>, phase:Phase, ring_since:u64,next_ring:u64 }
impl Controller {
    pub const fn new()->Self{Self{timer:None,phase:Phase::Idle,ring_since:0,next_ring:0}}
    pub fn start(&mut self,now:u64,seconds:u32)->Result<(),Error>{
        if matches!(self.phase,Phase::Running|Phase::Ringing){return Err(Error::Busy)}
        self.timer=Some(Countdown::new(now,seconds)?);self.phase=Phase::Running;Ok(())
    }
    pub fn stop(&mut self){*self=Self::new();}
    pub fn phase(&self)->Phase{self.phase}
    pub fn remaining(&self,now:u64)->u32{self.timer.as_ref().map_or(0,|t|t.remaining_ms(now).div_ceil(1000) as u32)}
    /// Request at most one tone per tick, every two seconds for up to 30 seconds.
    pub fn tick(&mut self,now:u64)->bool{
        if self.phase==Phase::Running && self.timer.as_mut().is_some_and(|t|t.tick(now)){
            self.phase=Phase::Ringing;self.ring_since=now;self.next_ring=now;
        }
        if self.phase==Phase::Ringing{
            if now.saturating_sub(self.ring_since)>=30000{self.phase=Phase::Finished;self.timer=None;}
            else if now>=self.next_ring{self.next_ring=now.saturating_add(2000);return true;}
        }false
    }
}
impl Default for Controller{fn default()->Self{Self::new()}}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn lifecycle(){
        let mut c=Controller::new();assert!(c.start(0,9).is_err());c.start(0,10).unwrap();
        assert_eq!(c.start(1,20),Err(Error::Busy));assert_eq!(c.remaining(1),10);
        assert!(!c.tick(9999));assert!(c.tick(10000));assert_eq!(c.phase(),Phase::Ringing);
        assert!(!c.tick(11999));assert!(c.tick(12000));assert!(!c.tick(40000));
        assert_eq!(c.phase(),Phase::Finished);c.start(41000,10).unwrap();c.stop();assert!(!c.tick(100000));
    }
}
