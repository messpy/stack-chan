//! Validation and throttling from archive-ir.js; hardware adapter is in device/runtime/ir.rs.
use crate::Error;
pub const MAX_COMMANDS: usize = 12;
pub const LEARN_TIMEOUT_MS: u64 = 10_000;
pub fn validate_pins(confirmed:bool, tx:u8, rx:u8) -> Result<(),Error> {
    if confirmed && (1..=2).contains(&tx) && (1..=2).contains(&rx) && tx!=rx {Ok(())}
    else {Err(Error::InvalidInput)}
}
pub fn validate_record(id:&str,label:&str,pulses:&[u16],carrier:u32,phrase:&str)->Result<(),Error> {
    if !(1..=32).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-')
        || !(1..=40).contains(&label.encode_utf16().count()) || !(3..=512).contains(&pulses.len())
        || !pulses.iter().all(|p|(100..=15000).contains(p))
        || pulses.iter().map(|p|u32::from(*p)).sum::<u32>()>250000
        || !(30000..=56000).contains(&carrier) || phrase.encode_utf16().count()>60
        || (!phrase.is_empty() && (!phrase.ends_with("して") || ["?","？","しない","するな","しなく","やめて"].iter().any(|p|phrase.contains(*p)))) {
        return Err(Error::InvalidInput);
    }
    Ok(())
}
#[derive(Default)]
pub struct SendLimiter { times:[u64;20], count:usize }
impl SendLimiter {
    /// Charge a send attempt before handing it to RMT. Monotonic time required.
    pub fn reserve(&mut self,now:u64,configured:bool,learning:bool,available:bool)->Result<(),Error> {
        if !configured {return Err(Error::NotConfigured)}
        if learning || !available {return Err(Error::Busy)}
        if self.count>0 {
            let last=self.times[self.count-1];
            if now.checked_sub(last).ok_or(Error::InvalidInput)?<500 {return Err(Error::RateLimited)}
        }
        let expired=self.times[..self.count].iter().take_while(|t| now.saturating_sub(**t)>=60000).count();
        self.times.copy_within(expired..self.count,0); self.count-=expired;
        if self.count==20 {return Err(Error::RateLimited)}
        self.times[self.count]=now; self.count+=1; Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn records() {
        assert!(validate_pins(true,1,2).is_ok()); assert!(validate_pins(true,1,1).is_err());
        assert!(validate_record("tv-on","テレビ",&[9000,4500,560],38000,"テレビをつけてして").is_ok());
        assert!(validate_record("tv-on","テレビ",&[1,4500,560],38000,"").is_err());
        assert!(validate_record("tv-on","テレビ",&[9000,4500,560],38000,"しないでして").is_err());
    }
    #[test] fn limits() {
        let mut l=SendLimiter::default();
        assert_eq!(l.reserve(0,false,false,true),Err(Error::NotConfigured));
        for n in 0..20 {assert!(l.reserve(n*500,true,false,true).is_ok());}
        assert_eq!(l.reserve(10000,true,false,true),Err(Error::RateLimited));
        assert!(l.reserve(60000,true,false,true).is_ok());
        assert_eq!(l.reserve(60001,true,false,true),Err(Error::RateLimited));
    }
}

pub mod frame;
