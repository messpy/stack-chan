#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IdleStage { #[default] Awake, Drowsy, Deep }
#[derive(Default)]
pub struct IdlePolicy { ms: u32, stage: IdleStage }
impl IdlePolicy {
    pub fn stage(&self) -> IdleStage { self.stage }
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        self.ms = self.ms.saturating_add(elapsed_ms).min(1_800_000);
        let next = if self.ms >= 1_800_000 { IdleStage::Deep }
            else if self.ms >= 600_000 { IdleStage::Drowsy } else { IdleStage::Awake };
        let changed = next != self.stage;
        self.stage = next; changed
    }
    pub fn activity(&mut self) -> bool {
        let changed = self.stage != IdleStage::Awake;
        *self = Self::default(); changed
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
