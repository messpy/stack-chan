//! Bounded PCM16 stereo test/alarm tone, 24 kHz, 60 ms.
use crate::Error;
pub const SAMPLES:usize=1440;
pub const BYTES:usize=SAMPLES*4;
pub fn synthesize(freq:u32,volume:u8,out:&mut [u8])->Result<usize,Error>{
    if !(200..=2000).contains(&freq)||volume>100||out.len()<BYTES{return Err(Error::InvalidInput)}
    for i in 0..SAMPLES{
        let p=(i as u32*freq)%24000;
        let triangle=if p<12000{p as i32*4-24000}else{72000-p as i32*4};
        let envelope=i.min(SAMPLES-1-i).min(120) as i32;
        let v=(triangle*i32::from(volume)/100*envelope/120*9000/24000) as i16;
        let b=v.to_le_bytes();out[i*4..i*4+4].copy_from_slice(&[b[0],b[1],b[0],b[1]]);
    }Ok(BYTES)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn pcm(){
        let mut b=[0;BYTES];assert_eq!(synthesize(880,50,&mut b),Ok(BYTES));
        assert_eq!(&b[..4],&[0;4]);assert_eq!(&b[BYTES-4..],&[0;4]);
        assert!(b.chunks_exact(4).all(|p|p[..2]==p[2..]));
        assert!(b.iter().any(|x|*x!=0));
        synthesize(880,0,&mut b).unwrap();assert!(b.iter().all(|x|*x==0));
        assert!(synthesize(0,50,&mut b).is_err());
    }
}
