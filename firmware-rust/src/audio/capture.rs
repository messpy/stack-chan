//! PCM16 stereo diagnostic capture at 16 kHz. No allocation or hardware.
use crate::Error;
pub const RATE:u32=16_000;
pub const FRAMES:usize=4000;
pub const PCM_BYTES:usize=FRAMES*4;
pub const WAV_BYTES:usize=44+PCM_BYTES;
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Levels{pub left_peak:u16,pub right_peak:u16}
pub fn levels(pcm:&[u8])->Result<Levels,Error>{
    if pcm.len()!=PCM_BYTES{return Err(Error::InvalidInput);}
    let mut levels=Levels::default();
    for f in pcm.chunks_exact(4){
        levels.left_peak=levels.left_peak.max(i16::from_le_bytes([f[0],f[1]]).unsigned_abs());
        levels.right_peak=levels.right_peak.max(i16::from_le_bytes([f[2],f[3]]).unsigned_abs());
    }
    Ok(levels)
}
pub fn wav_header()->[u8;44]{
    let mut h=[0;44];
    h[..4].copy_from_slice(b"RIFF");h[4..8].copy_from_slice(&(36+PCM_BYTES as u32).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());h[22..24].copy_from_slice(&2u16.to_le_bytes());
    h[24..28].copy_from_slice(&RATE.to_le_bytes());h[28..32].copy_from_slice(&(RATE*4).to_le_bytes());
    h[32..34].copy_from_slice(&4u16.to_le_bytes());h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");h[40..44].copy_from_slice(&(PCM_BYTES as u32).to_le_bytes());
    h
}
/// Convert stereo into a caller-owned mono buffer for a future STT engine.
pub fn mono(pcm:&[u8],out:&mut [i16])->Result<usize,Error>{
    if pcm.len()%4!=0||out.len()<pcm.len()/4{return Err(Error::InvalidInput);}
    for (f,sample) in pcm.chunks_exact(4).zip(out.iter_mut()){
        let l=i32::from(i16::from_le_bytes([f[0],f[1]]));
        let r=i32::from(i16::from_le_bytes([f[2],f[3]]));
        *sample=((l+r)/2) as i16;
    }
    Ok(pcm.len()/4)
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn header_and_levels(){
        let h=wav_header();assert_eq!(&h[..4],b"RIFF");assert_eq!(u32::from_le_bytes(h[24..28].try_into().unwrap()),16000);
        assert_eq!(u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize+8,WAV_BYTES);
        assert_eq!(u32::from_le_bytes(h[40..44].try_into().unwrap()) as usize,PCM_BYTES);
        let mut pcm=[0u8;PCM_BYTES];pcm[..4].copy_from_slice(&[0,128,255,127]);
        assert_eq!(levels(&pcm).unwrap(),Levels{left_peak:32768,right_peak:32767});
        assert!(levels(&pcm[..4]).is_err());
        let mut out=[0i16;1];assert_eq!(mono(&pcm[..4],&mut out),Ok(1));assert_eq!(out,[0]);
        assert!(mono(&pcm[..3],&mut out).is_err());
    }
}
