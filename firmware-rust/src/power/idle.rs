use crate::Error;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IdleStage { #[default] Awake, Drowsy, Deep }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Appearance {pub drowsy_seconds:u32,pub sleep_seconds:u32,pub status_bar:bool}
impl Appearance{
    pub const fn defaults()->Self{Self{drowsy_seconds:600,sleep_seconds:1800,status_bar:true}}
    /// Zero disables that stage; nonzero stages range from 10 seconds to 24 hours.
    pub fn valid(self)->bool{
        let valid=|v|v==0||(10..=86400).contains(&v);
        valid(self.drowsy_seconds)&&valid(self.sleep_seconds)&&(self.drowsy_seconds==0||self.sleep_seconds==0||self.drowsy_seconds<self.sleep_seconds)
    }
}
impl Default for Appearance{fn default()->Self{Self::defaults()}}
#[derive(Default)]
pub struct IdlePolicy { ms: u32, stage: IdleStage, config:Appearance }
impl IdlePolicy {
    pub fn stage(&self) -> IdleStage { self.stage }
    pub fn elapsed_ms(&self)->u32{self.ms}
    pub fn configure(&mut self,config:Appearance)->Result<(),Error>{
        if !config.valid(){return Err(Error::InvalidInput);}
        if config!=self.config{self.config=config;self.activity();}
        Ok(())
    }
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        self.ms = self.ms.saturating_add(elapsed_ms).min(86_400_000);
        let next = if self.config.sleep_seconds!=0&&self.ms>=self.config.sleep_seconds*1000 { IdleStage::Deep }
            else if self.config.drowsy_seconds!=0&&self.ms>=self.config.drowsy_seconds*1000 { IdleStage::Drowsy } else { IdleStage::Awake };
        let changed = next != self.stage;
        self.stage = next; changed
    }
    pub fn activity(&mut self) -> bool {
        let changed = self.stage != IdleStage::Awake;
        self.ms=0;self.stage=IdleStage::Awake;changed
    }
}
// Pixel coordinates copied from archive-idle-face.js, baseline 31a06776.
// Only the marks region animates; the mask is static in both sleep stages.
pub fn sleep_pixel(stage:IdleStage,x:u16,y:u16,step:u8)->bool{
    if stage==IdleStage::Awake{return false;}
    let in_rect=|l:u16,t:u16,w:u16,h:u16|x>=l&&x<l+w&&y>=t&&y<t+h;
    if in_rect(83,93,14,4)||in_rect(223,93,14,4)||in_rect(135,144,50,8){return true;}
    if stage==IdleStage::Drowsy{return [282,295,308].iter().any(|&l|in_rect(l,72,4,4));}
    let rise=u16::from(step%12)*10/12;
    for (l,t,w,k) in [(249u16,99u16,8u16,2u16),(270,85,12,2),(295,73,18,3)]{
        let t=t-rise;
        if in_rect(l,t,w,k)||in_rect(l,t+w-k,w,k){return true;}
        for row in (k..w-k).step_by(2){if in_rect(l+w-k-row,t+row,k,2){return true;}}
    }
    false
}
#[cfg(test)]mod tests{use super::*;
#[test]fn boundaries_and_wake(){let mut p=IdlePolicy::default();assert!(!p.advance(599999));assert!(p.advance(1));assert_eq!(p.stage(),IdleStage::Drowsy);assert!(p.advance(1200000));assert_eq!(p.stage(),IdleStage::Deep);assert!(p.activity());assert_eq!(p.stage(),IdleStage::Awake);}
#[test]fn original_sleep_geometry(){assert!(sleep_pixel(IdleStage::Drowsy,83,93,0));assert!(sleep_pixel(IdleStage::Drowsy,282,72,0));assert!(sleep_pixel(IdleStage::Deep,249,99,0));assert!(!sleep_pixel(IdleStage::Awake,83,93,0));}
}

#[cfg(test)]mod configurable_tests{
use super::*;
#[test]fn custom_thresholds_disable_and_reset(){
let mut p=IdlePolicy::default();let cfg=Appearance{drowsy_seconds:10,sleep_seconds:20,status_bar:false};p.configure(cfg).unwrap();
assert!(p.advance(10000));assert_eq!(p.stage(),IdleStage::Drowsy);
assert!(p.advance(10000));assert_eq!(p.stage(),IdleStage::Deep);
p.activity();assert!(p.advance(10000));assert_eq!(p.stage(),IdleStage::Drowsy);
p.configure(Appearance{drowsy_seconds:0,sleep_seconds:0,..cfg}).unwrap();assert!(!p.advance(u32::MAX));
assert!(p.configure(Appearance{drowsy_seconds:20,sleep_seconds:10,..cfg}).is_err());
}}
