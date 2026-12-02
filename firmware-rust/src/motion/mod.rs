//! Calibrated absolute head directions from stackchan-super archive-head-motion.js.
//! Units are raw SCS steps; do not substitute the reference BSP's center=512.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Direction { Left,Right,Up,Down,Center }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Target {pub pan:u16,pub tilt:u16}
pub const PAN_MIN:u16=51;
pub const PAN_MAX:u16=869;
pub const TILT_MIN:u16=636;
pub const TILT_MAX:u16=892;
pub const MAX_MOVE_DELTA:u16=120;
pub const PERIOD_MS:u16=500;
pub const TOLERANCE:u16=8;
pub fn direction(s:&str)->Option<Direction>{
    match s{"left"=>Some(Direction::Left),"right"=>Some(Direction::Right),"up"=>Some(Direction::Up),"down"=>Some(Direction::Down),"center"=>Some(Direction::Center),_=>None}
}
pub fn target(d:Direction)->Target{
    // Original yaw zero 460, pitch zero 620, scale 0.32 step per 0.1 degree.
    // Original center pitch=-0.25 rad, pitch conversion reverses sign.
    match d{
        Direction::Left=>Target{pan:514,tilt:665},
        Direction::Right=>Target{pan:406,tilt:665},
        Direction::Up=>Target{pan:460,tilt:720},
        Direction::Down=>Target{pan:460,tilt:638},
        Direction::Center=>Target{pan:460,tilt:665},
    }
}
pub fn in_bounds(p:Target)->bool{(PAN_MIN..=PAN_MAX).contains(&p.pan)&&(TILT_MIN..=TILT_MAX).contains(&p.tilt)}
pub fn allowed_move(from:Target,to:Target)->bool{
    in_bounds(from)&&in_bounds(to)&&from.pan.abs_diff(to.pan)<=MAX_MOVE_DELTA&&from.tilt.abs_diff(to.tilt)<=MAX_MOVE_DELTA
}
pub fn reached(actual:Target,wanted:Target)->bool{
    in_bounds(actual)&&in_bounds(wanted)&&actual.pan.abs_diff(wanted.pan)<=TOLERANCE&&actual.tilt.abs_diff(wanted.tilt)<=TOLERANCE
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn calibration_and_limits(){
        assert_eq!(target(Direction::Center),Target{pan:460,tilt:665});
        assert_eq!(target(Direction::Up),Target{pan:460,tilt:720});
        for d in [Direction::Left,Direction::Right,Direction::Up,Direction::Down,Direction::Center]{
            assert!(allowed_move(target(Direction::Center),target(d)));
        }
        assert!(!allowed_move(Target{pan:0,tilt:665},target(Direction::Center)));
        assert!(!allowed_move(Target{pan:869,tilt:665},target(Direction::Center)));
        assert!(reached(Target{pan:466,tilt:668},target(Direction::Center)));
        assert!(!reached(Target{pan:469,tilt:665},target(Direction::Center)));
        assert_eq!(direction("unknown"),None);
    }
}

pub const JOG_STEP:u16=20;
/// Each explicit request moves just one axis by at most JOG_STEP.
pub fn jog(from:Target,d:Direction)->Option<Target>{
    if !in_bounds(from){return None;}
    let to=match d{
        Direction::Left=>Target{pan:from.pan.saturating_add(JOG_STEP).min(PAN_MAX),..from},
        Direction::Right=>Target{pan:from.pan.saturating_sub(JOG_STEP).max(PAN_MIN),..from},
        Direction::Up=>Target{tilt:from.tilt.saturating_add(JOG_STEP).min(TILT_MAX),..from},
        Direction::Down=>Target{tilt:from.tilt.saturating_sub(JOG_STEP).max(TILT_MIN),..from},
        Direction::Center=>return None,
    };
    allowed_move(from,to).then_some(to)
}
#[cfg(test)]mod jog_tests{
    use super::*;
    #[test]fn jog_one_axis_and_clamps(){
        let p=Target{pan:865,tilt:665};
        assert_eq!(jog(p,Direction::Left),Some(Target{pan:869,tilt:665}));
        assert_eq!(jog(p,Direction::Up),Some(Target{pan:865,tilt:685}));
        assert_eq!(jog(Target{pan:0,tilt:665},Direction::Right),None);
        assert_eq!(jog(p,Direction::Center),None);
    }
}
