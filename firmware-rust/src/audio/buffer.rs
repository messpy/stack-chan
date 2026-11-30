//! PCM16 playback planner ported from archive-playback-buffer.js.
//! Producer must reserve one sample in the ring to distinguish full from empty.
//! No DMA access, allocation, or I/O; caller must keep submitted buffers owned
//! until the native output completion and account for queued hardware audio.
use crate::Error;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment { pub offset: usize, pub size: usize }
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub segments: [Segment; 2], pub count: usize, pub next: usize,
    pub available: usize, pub complete: bool, pub prebuffering: bool,
}
pub struct PlaybackBuffer { capacity: usize, threshold: usize, max_threshold: usize, primed: bool, underruns: u32 }
impl PlaybackBuffer {
    pub fn new(capacity: usize, rate: u32, prebuffer_ms: u32) -> Result<Self, Error> {
        if capacity < 4 || capacity % 4 != 0 || rate == 0 || prebuffer_ms == 0 { return Err(Error::InvalidInput); }
        let bps = u64::from(rate)*2;
        let initial = bps.checked_mul(u64::from(prebuffer_ms)).ok_or(Error::Overflow)?.div_ceil(1000);
        let max_threshold = (capacity as u64 / 2).min(bps*5) as usize;
        let threshold = (initial.min(max_threshold as u64) as usize).div_ceil(2)*2;
        Ok(Self { capacity, threshold, max_threshold, primed:false, underruns:0 })
    }
    pub fn underruns(&self) -> u32 { self.underruns }
    pub fn plan(&mut self, head:usize, tail:usize, requested:usize, finished:bool) -> Result<Plan, Error> {
        if head >= self.capacity || tail >= self.capacity || head%2 != 0 || tail%2 != 0 || requested == 0 || requested%2 != 0 { return Err(Error::InvalidInput); }
        let available = if head >= tail { head-tail } else { self.capacity-tail+head };
        if !self.primed && (available >= self.threshold || (finished && available>0)) { self.primed=true; }
        if self.primed && !finished && available < requested {
            self.primed=false; self.underruns=self.underruns.saturating_add(1);
            self.threshold=self.threshold.saturating_mul(2).min(self.max_threshold);
        }
        let count = if self.primed { available.min(requested) } else {0};
        let first = count.min(self.capacity-tail);
        let second = count-first;
        Ok(Plan { segments:[Segment{offset:tail,size:first},Segment{offset:0,size:second}],
            count, next:if second>0 {second} else {(tail+first)%self.capacity}, available,
            complete:finished && count==available,prebuffering:!self.primed })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn wrap_and_finish() {
        let mut b=PlaybackBuffer::new(32,24000,600).unwrap();
        let p=b.plan(8,24,16,true).unwrap();
        assert_eq!(p.segments,[Segment{offset:24,size:8},Segment{offset:0,size:8}]);
        assert_eq!(p.next,8); assert!(p.complete);
    }
    #[test] fn prebuffer_underrun_and_recovery() {
        let mut b=PlaybackBuffer::new(64,1000,4).unwrap();
        assert!(b.plan(4,0,4,false).unwrap().prebuffering);
        assert_eq!(b.plan(8,0,8,false).unwrap().count,8);
        assert!(b.plan(10,8,8,false).unwrap().prebuffering);
        assert_eq!(b.underruns(),1);
        assert_eq!(b.plan(12,8,8,true).unwrap().count,4);
        assert!(b.plan(12,12,8,true).unwrap().complete);
        assert_eq!(b.plan(13,12,8,false),Err(Error::InvalidInput));
    }
}
