//! Normalize demodulated active-low RMT pulses. No hardware dependencies.
use crate::Error;
pub const MAX_PULSES:usize=512;
pub const CARRIER_HZ:u32=38_000;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Pulse {pub high:bool,pub us:u16}
pub struct Frame {pulses:[u16;MAX_PULSES],len:usize,ended:bool}
impl Frame{
    pub const fn new()->Self{Self{pulses:[0;MAX_PULSES],len:0,ended:false}}
    pub fn push(&mut self,p:Pulse)->Result<(),Error>{
        if self.ended{return Err(Error::InvalidInput);}
        if p.us==0{self.ended=true;return Ok(());}
        if self.len==0&&p.high{return Ok(());} // leading idle
        if p.high&&p.us>=15000{self.ended=true;return Ok(());} // idle boundary
        if !(100..=15000).contains(&p.us)||p.high!=(self.len%2==1)||self.len==MAX_PULSES{return Err(Error::InvalidInput);}
        self.pulses[self.len]=p.us;self.len+=1;Ok(())
    }
    pub fn ended(&self)->bool{self.ended}
    pub fn finish(&self)->Result<&[u16],Error>{
        // Last high space is not a mark and need not be replayed.
        let len=if self.len%2==0{self.len.saturating_sub(1)}else{self.len};
        let p=&self.pulses[..len];
        super::validate_record("learned","IR",p,CARRIER_HZ,"")?;
        Ok(p)
    }
}
impl Default for Frame{fn default()->Self{Self::new()}}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn frame(){
        let mut f=Frame::new();
        for (high,us) in [(true,300),(false,9000),(true,4500),(false,560),(true,15000)]{
            f.push(Pulse{high,us}).unwrap();
        }
        assert!(f.ended());assert_eq!(f.finish().unwrap(),&[9000,4500,560]);
        assert!(f.push(Pulse{high:false,us:560}).is_err());
    }
    #[test]fn reject_noise_and_polarity(){
        let mut f=Frame::new();assert!(f.push(Pulse{high:false,us:20}).is_err());
        f.push(Pulse{high:false,us:9000}).unwrap();assert!(f.push(Pulse{high:false,us:560}).is_err());
        assert!(f.finish().is_err());
    }
}
