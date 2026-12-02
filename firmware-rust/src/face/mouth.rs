use super::{Pose, Tile};

pub fn mouth_rect(pose:Pose)->Tile {
    let n=u16::from(pose.mouth_open.min(100));
    // Math.round of the original separate width, height and offsets.
    let w=(9000-40*n+50)/100;
    let h=(800+50*n+50)/100;
    let x=115+(40*n+100)/200;
    let y=119+(5000-50*n+100)/200;
    Tile{x,y:(i32::from(y)+i32::from(pose.breath_y.clamp(-6,6))) as u16,w,h}
}
