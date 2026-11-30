//! Gesture policy independent of hardware.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action{CycleExpression,ToggleTimer}
#[derive(Default)]
pub struct Gesture{down:Option<u64>,corner:bool,fired:bool}
impl Gesture{
    pub fn reset(&mut self){*self=Self::default();}
    pub fn observe(&mut self,now:u64,point:Option<(u16,u16)>)->Option<Action>{
        let Some((x,y))=point else{self.reset();return None};
        let corner=x>=280&&x<320&&y<=40;
        if let Some(start)=self.down{
            self.corner &= corner;
            if self.corner&&!self.fired&&now.saturating_sub(start)>=3000{self.fired=true;return Some(Action::ToggleTimer)}
        }else{self.down=Some(now);self.corner=corner;if !corner{self.fired=true;return Some(Action::CycleExpression)}}
        None
    }
}
#[cfg(test)]mod tests{use super::*;#[test]fn gesture(){
    let mut g=Gesture::default();assert_eq!(g.observe(0,Some((100,100))),Some(Action::CycleExpression));
    assert_eq!(g.observe(1,Some((100,100))),None);g.reset();
    assert_eq!(g.observe(100,Some((300,20))),None);
    assert_eq!(g.observe(3100,Some((300,20))),Some(Action::ToggleTimer));
    assert_eq!(g.observe(4000,Some((300,20))),None);g.reset();
    g.observe(5000,Some((300,20)));g.observe(6000,Some((100,100)));
    assert_eq!(g.observe(8000,Some((300,20))),None);
}}
