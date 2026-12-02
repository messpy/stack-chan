//! Single-owner PCM staging ring. Producer and consumer must serialize access.
//! No DMA descriptor manipulation: the hardware owner must copy only into
//! completed DMA regions, never reset/rearm TX for every chunk.
use crate::Error;
pub struct Ring<const N:usize>{bytes:[u8;N],read:usize,used:usize,finished:bool,underruns:u32}
impl<const N:usize> Ring<N>{
    pub const fn new()->Result<Self,Error>{
        if N<4||N%2!=0{return Err(Error::InvalidInput)}
        Ok(Self{bytes:[0;N],read:0,used:0,finished:false,underruns:0})
    }
    pub fn reset(&mut self){self.read=0;self.used=0;self.finished=false;self.underruns=0;}
    pub fn available(&self)->usize{self.used}
    pub fn free(&self)->usize{N-self.used}
    pub fn underruns(&self)->u32{self.underruns}
    pub fn finished(&self)->bool{self.finished&&self.used==0}
    pub fn finish(&mut self){self.finished=true;}
    pub fn push(&mut self,input:&[u8])->Result<(),Error>{
        if self.finished||input.len()%2!=0{return Err(Error::InvalidInput)}
        if input.len()>self.free(){return Err(Error::Busy)}
        let write=(self.read+self.used)%N;
        let first=input.len().min(N-write);
        self.bytes[write..write+first].copy_from_slice(&input[..first]);
        self.bytes[..input.len()-first].copy_from_slice(&input[first..]);
        self.used+=input.len();Ok(())
    }
    /// Fill one completed DMA region (stereo output) from mono PCM. Silence
    /// only for EOF tail or starvation; distinguish these in the counter.
    /// Return source bytes consumed; caller waits for hardware drain at EOF.
    pub fn fill_stereo(&mut self,out:&mut[u8],volume:u8)->Result<usize,Error>{
        if out.is_empty()||out.len()%4!=0||volume>100{return Err(Error::InvalidInput)}
        let count=self.used.min(out.len()/2);
        if count<out.len()/2&&!self.finished{self.underruns=self.underruns.saturating_add(1);}
        out.fill(0);
        let first=count.min(N-self.read);
        super::wav::stereo(&self.bytes[self.read..self.read+first],volume,&mut out[..first*2])?;
        super::wav::stereo(&self.bytes[..count-first],volume,&mut out[first*2..count*2])?;
        self.read=(self.read+count)%N;self.used-=count;Ok(count)
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn wrap_backpressure_and_eof(){
        let mut r=Ring::<8>::new().unwrap();r.push(&[1,0,2,0,3,0]).unwrap();
        assert_eq!(r.push(&[4,0,5,0]),Err(Error::Busy));
        let mut out=[0;8];assert_eq!(r.fill_stereo(&mut out,100),Ok(4));
        assert_eq!(out,[1,0,1,0,2,0,2,0]);
        r.push(&[4,0,5,0,6,0]).unwrap();r.finish();
        let mut out=[0;20];assert_eq!(r.fill_stereo(&mut out,100),Ok(8));
        assert_eq!(out,[3,0,3,0,4,0,4,0,5,0,5,0,6,0,6,0,0,0,0,0]);
        assert!(r.finished());assert_eq!(r.underruns(),0);
    }
    #[test]fn starvation_is_not_eof(){
        let mut r=Ring::<8>::new().unwrap();let mut out=[255;8];r.push(&[1,0]).unwrap();
        assert_eq!(r.fill_stereo(&mut out,100),Ok(2));assert_eq!(r.underruns(),1);assert!(!r.finished());
        assert_eq!(out,[1,0,1,0,0,0,0,0]);
    }
}
