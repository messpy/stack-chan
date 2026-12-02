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

/// A complete 300 ms three-note notification, synthesized before DMA starts.
/// No timer delays or DMA restarts between notes. Short envelopes suppress clicks.
pub const MELODY_SAMPLES:usize=7200;
pub const MELODY_BYTES:usize=MELODY_SAMPLES*4;
pub fn melody(freq:u32,volume:u8,out:&mut[u8])->Result<usize,Error>{
    if !(200..=1500).contains(&freq)||volume>100||out.len()<MELODY_BYTES{return Err(Error::InvalidInput);}
    const NOTE:usize=2400;
    let freqs=[freq,freq*5/4,freq*3/2];
    for (note,&hz) in freqs.iter().enumerate(){
        for i in 0..NOTE{
            let phase=(i as u32*hz)%24000;
            let triangle=if phase<12000{phase as i32*4-24000}else{72000-phase as i32*4};
            let env=i.min(NOTE-1-i).min(120) as i32;
            let value=(triangle*i32::from(volume)/100*env/120*9000/24000) as i16;
            let b=value.to_le_bytes();let off=(note*NOTE+i)*4;out[off..off+4].copy_from_slice(&[b[0],b[1],b[0],b[1]]);
        }
    }
    Ok(MELODY_BYTES)
}
#[cfg(test)]mod melody_tests{
    use super::*;
    #[test]fn entire_melody_is_one_contiguous_buffer(){
        let mut out=[0;MELODY_BYTES];assert_eq!(melody(1047,50,&mut out),Ok(MELODY_BYTES));
        for note in out.chunks_exact(9600){
            assert_eq!(&note[..4],&[0;4]);assert_eq!(&note[9596..],&[0;4]);
            assert!(note.iter().any(|&x|x!=0));assert!(note.chunks_exact(4).all(|x|x[..2]==x[2..]));
        }
        assert_eq!(melody(1047,0,&mut out),Ok(MELODY_BYTES));assert!(out.iter().all(|&v|v==0));
    }
}
