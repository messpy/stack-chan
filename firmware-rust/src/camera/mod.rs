//! RGB565 downsampling and brightness-compensated difference from archive-camera-diff.js.
use crate::Error;
pub const WIDTH:usize=176;
pub const HEIGHT:usize=144;
pub const GRAY_LEN:usize=44*36;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Sensitivity {Low,Medium,High}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Roi {All,Center}
pub fn grayscale565(frame:&[u8],out:&mut [u8;GRAY_LEN])->Result<(),Error>{
    if frame.len()!=WIDTH*HEIGHT*2 {return Err(Error::InvalidInput)}
    // Exact integer representation of the existing 0.299/0.587/0.114 weights.
    const DEN:u64=31*63*1000*16;
    for y in 0..36 {for x in 0..44 {
        let mut sum=0u64;
        for dy in 0..4 {for dx in 0..4 {
            let idx=((y*4+dy)*WIDTH+x*4+dx)*2;
            let p=u16::from_le_bytes([frame[idx],frame[idx+1]]);
            let r=u64::from(p>>11);let g=u64::from((p>>5)&63);let b=u64::from(p&31);
            sum+=255*(r*299*63+g*587*31+b*114*63);
        }}
        out[y*44+x]=((sum+DEN/2)/DEN) as u8;
    }}
    Ok(())
}
#[derive(Debug,PartialEq)]
pub struct Difference {pub changed:usize,pub pixels:usize,pub offset:f64}
impl Difference {pub fn ratio(&self)->f64{self.changed as f64/self.pixels as f64}}
pub fn image_difference(before:&[u8;GRAY_LEN],after:&[u8;GRAY_LEN],s:Sensitivity,roi:Roi)->Difference{
    let inside=|x:usize,y:usize|roi==Roi::All||((11..33).contains(&x)&&(9..27).contains(&y));
    let mut sum=0i32;let mut n=0usize;
    for y in 0..36 {for x in 0..44 {if inside(x,y){let i=y*44+x;sum+=i32::from(after[i])-i32::from(before[i]);n+=1;}}}
    let threshold=match s{Sensitivity::Low=>36,Sensitivity::Medium=>24,Sensitivity::High=>14};
    let mut changed=0usize;
    for y in 0..36 {for x in 0..44 {if inside(x,y){let i=y*44+x;
        let delta=(i32::from(after[i])-i32::from(before[i]))*n as i32-sum;
        if delta.abs()>=threshold*n as i32{changed+=1;}
    }}}
    Difference{changed,pixels:n,offset:sum as f64/n as f64}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn white_and_black(){
        let mut out=[0;GRAY_LEN];assert!(grayscale565(&[],&mut out).is_err());
        assert!(grayscale565(&[255;WIDTH*HEIGHT*2],&mut out).is_ok());assert!(out.iter().all(|x|*x==255));
        grayscale565(&[0;WIDTH*HEIGHT*2],&mut out).unwrap();assert!(out.iter().all(|x|*x==0));
    }
    #[test] fn compensation_and_roi(){
        let before=[50;GRAY_LEN];let mut after=[80;GRAY_LEN];
        assert_eq!(image_difference(&before,&after,Sensitivity::Medium,Roi::All).changed,0);
        after[0]=255;
        assert_eq!(image_difference(&before,&after,Sensitivity::Medium,Roi::All).changed,1);
        assert_eq!(image_difference(&before,&after,Sensitivity::Medium,Roi::Center).changed,0);
    }
}
