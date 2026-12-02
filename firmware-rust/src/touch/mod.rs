//! Gesture policy independent of hardware.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action{CycleExpression,ToggleTimer,ToggleAp,ToggleQr,OpenMenu}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Corner{Left,Right,Qr,Menu}
fn corner(x:u16,y:u16)->Option<Corner>{
    if x<40&&(200..240).contains(&y){return Some(Corner::Qr);}
    if (280..320).contains(&x)&&(200..240).contains(&y){return Some(Corner::Menu);}
    if y>40{return None;}
    if x<40{Some(Corner::Left)}else if (280..320).contains(&x){Some(Corner::Right)}else{None}
}
#[derive(Default)]
pub struct Gesture{down:Option<u64>,corner:Option<Corner>,fired:bool}
impl Gesture{
    pub fn reset(&mut self){*self=Self::default();}
    pub fn observe(&mut self,now:u64,point:Option<(u16,u16)>)->Option<Action>{
        let Some((x,y))=point else{self.reset();return None};
        let here=corner(x,y);
        if let Some(start)=self.down{
            if self.corner!=here{self.corner=None;}
            if !self.fired&&now.saturating_sub(start)>=3000{
                if let Some(c)=self.corner{
                    self.fired=true;
                    return Some(match c{Corner::Left=>Action::ToggleAp,Corner::Right=>Action::ToggleTimer,Corner::Qr=>Action::ToggleQr,Corner::Menu=>Action::OpenMenu});
                }
            }
        }else{
            self.down=Some(now);self.corner=here;
            if here.is_none(){self.fired=true;return Some(Action::CycleExpression);}
        }
        None
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn timer_and_expression(){
        let mut g=Gesture::default();
        assert_eq!(g.observe(0,Some((100,100))),Some(Action::CycleExpression));
        assert_eq!(g.observe(1,Some((100,100))),None);g.reset();
        assert_eq!(g.observe(100,Some((300,20))),None);
        assert_eq!(g.observe(3100,Some((300,20))),Some(Action::ToggleTimer));
        assert_eq!(g.observe(4000,Some((300,20))),None);
    }
    #[test]fn menu_requires_hold(){
        let mut g=Gesture::default();
        assert_eq!(g.observe(0,Some((300,220))),None);
        assert_eq!(g.observe(2999,Some((300,220))),None);
        assert_eq!(g.observe(3000,Some((300,220))),Some(Action::OpenMenu));
        assert_eq!(g.observe(4000,Some((300,220))),None);
    }
    #[test]fn qr_corner_requires_hold(){
        let mut g=Gesture::default();
        assert_eq!(g.observe(0,Some((20,220))),None);
        assert_eq!(g.observe(2999,Some((20,220))),None);
        assert_eq!(g.observe(3000,Some((20,220))),Some(Action::ToggleQr));
        assert_eq!(g.observe(6000,Some((20,220))),None);
        g.observe(6001,None);
        g.observe(7000,Some((20,220)));
        g.observe(8000,Some((20,20)));
        assert_eq!(g.observe(11000,Some((20,220))),None);
    }
    #[test]fn ap_requires_continuous_hold_and_release(){
        let mut g=Gesture::default();
        assert_eq!(g.observe(0,Some((20,20))),None);
        assert_eq!(g.observe(2999,Some((20,20))),None);
        assert_eq!(g.observe(3000,Some((20,20))),Some(Action::ToggleAp));
        assert_eq!(g.observe(6000,Some((20,20))),None);
        g.observe(6001,None);
        g.observe(7000,Some((20,20)));
        g.observe(8000,Some((300,20)));
        assert_eq!(g.observe(11000,Some((20,20))),None);
        g.observe(11001,None);
        g.observe(12000,Some((20,20)));
        assert_eq!(g.observe(15000,Some((20,20))),Some(Action::ToggleAp));
    }
}
