//! Bounded 24 kHz mono PCM WAV, same canonical format as legacy notification audio.
use crate::Error;
pub const MAX_BYTES:usize=48_044;
pub const HEADER:usize=44;
/// Validate a canonical PCM header independently of clip size. A streaming
/// reader must supply the actual file size from its trusted filesystem entry.
pub fn stream_bytes(header:&[u8],file_size:u32)->Result<u32,Error>{
    if header.len()!=HEADER||file_size<46||file_size%2!=0||&header[..4]!=b"RIFF"||&header[8..12]!=b"WAVE"||&header[12..16]!=b"fmt "||&header[36..40]!=b"data"{return Err(Error::InvalidInput);}
    let u32at=|i:usize|u32::from_le_bytes(header[i..i+4].try_into().unwrap());
    let u16at=|i:usize|u16::from_le_bytes(header[i..i+2].try_into().unwrap());
    if u32at(4)!=file_size-8||u32at(16)!=16||u16at(20)!=1||u16at(22)!=1||u32at(24)!=24000||u32at(28)!=48000||u16at(32)!=2||u16at(34)!=16||u32at(40)!=file_size-44{return Err(Error::InvalidInput);}
    Ok(file_size-44)
}
pub fn pcm(wav:&[u8])->Result<&[u8],Error>{
    if !(46..=MAX_BYTES).contains(&wav.len()){return Err(Error::InvalidInput);}
    stream_bytes(&wav[..HEADER],wav.len() as u32)?;
    Ok(&wav[HEADER..])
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

#[cfg(test)]mod streaming_tests{
    use super::*;
    #[test]fn long_file_without_full_allocation(){
        let size=48_000*180+44;let mut h=[0u8;44];
        h[..4].copy_from_slice(b"RIFF");h[4..8].copy_from_slice(&(size-8u32).to_le_bytes());h[8..16].copy_from_slice(b"WAVEfmt ");
        h[16..20].copy_from_slice(&16u32.to_le_bytes());h[20..24].copy_from_slice(&[1,0,1,0]);h[24..28].copy_from_slice(&24000u32.to_le_bytes());h[28..32].copy_from_slice(&48000u32.to_le_bytes());h[32..36].copy_from_slice(&[2,0,16,0]);h[36..40].copy_from_slice(b"data");h[40..44].copy_from_slice(&(size-44).to_le_bytes());
        assert_eq!(stream_bytes(&h,size),Ok(8_640_000));assert!(stream_bytes(&h,size-2).is_err());assert!(stream_bytes(&h[..43],size).is_err());
    }
}
