//! Bounded 24 kHz mono PCM WAV, same canonical format as legacy notification audio.
use crate::Error;
pub const MAX_BYTES:usize=48_044;
pub const HEADER:usize=44;
pub fn pcm(wav:&[u8])->Result<&[u8],Error>{
    if !(46..=MAX_BYTES).contains(&wav.len())||&wav[..4]!=b"RIFF"||&wav[8..12]!=b"WAVE"||&wav[12..16]!=b"fmt "||&wav[36..40]!=b"data"{return Err(Error::InvalidInput);}
    let u32at=|i:usize|u32::from_le_bytes(wav[i..i+4].try_into().unwrap());
    let u16at=|i:usize|u16::from_le_bytes(wav[i..i+2].try_into().unwrap());
    if u32at(4) as usize!=wav.len()-8||u32at(16)!=16||u16at(20)!=1||u16at(22)!=1||u32at(24)!=24000||u32at(28)!=48000||u16at(32)!=2||u16at(34)!=16||u32at(40) as usize!=wav.len()-44||wav.len()%2!=0{return Err(Error::InvalidInput);}
    Ok(&wav[44..])
}
/// Convert a bounded mono chunk to stereo for the one I2S speaker owner.
pub fn stereo(input:&[u8],volume:u8,out:&mut[u8])->Result<usize,Error>{
    if input.len()%2!=0||volume>100||input.len()>out.len()/2{return Err(Error::InvalidInput);}
    for (src,dst) in input.chunks_exact(2).zip(out.chunks_exact_mut(4)){
        let sample=i32::from(i16::from_le_bytes([src[0],src[1]]))*i32::from(volume)/100;
        let b=(sample as i16).to_le_bytes();dst.copy_from_slice(&[b[0],b[1],b[0],b[1]]);
    }Ok(input.len()*2)
}
#[cfg(test)]mod tests{
use super::*;
#[test]fn strict_wav_and_stereo(){
    let mut w=[0u8;48];w[..4].copy_from_slice(b"RIFF");w[4..8].copy_from_slice(&40u32.to_le_bytes());w[8..16].copy_from_slice(b"WAVEfmt ");w[16..20].copy_from_slice(&16u32.to_le_bytes());w[20..24].copy_from_slice(&[1,0,1,0]);w[24..28].copy_from_slice(&24000u32.to_le_bytes());w[28..32].copy_from_slice(&48000u32.to_le_bytes());w[32..36].copy_from_slice(&[2,0,16,0]);w[36..40].copy_from_slice(b"data");w[40..44].copy_from_slice(&4u32.to_le_bytes());w[44..].copy_from_slice(&[0,64,0,192]);
    let mut out=[0;8];assert_eq!(stereo(pcm(&w).unwrap(),50,&mut out),Ok(8));assert_eq!(out,[0,32,0,32,0,224,0,224]);w[22]=2;assert!(pcm(&w).is_err());assert!(pcm(&w[..43]).is_err());
}
}
