use super::Emotion;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Eye {
    /// Official eyelid quantization: 0..=12.
    pub open: u8,
    /// Screen pixel offset (already converted from the official gaze units).
    pub gaze_x: i8,
    pub gaze_y: i8,
}
impl Default for Eye {
    fn default() -> Self { Self { open: 12, gaze_x: 0, gaze_y: 0 } }
}

pub(super) fn eye_pixel(x:i32,y:i32,cx:i32,cy:i32,eye:Eye,emotion:Emotion,left:bool)->bool {
    let x2 = 2*(x-cx)+1;
    let y2 = 2*(y-cy)+1;
    if !(-24..24).contains(&x2) || !(-24..24).contains(&y2) {return false}
    let dx = x2 - 2*i32::from(eye.gaze_x.clamp(-12,12));
    let dy = y2 - 2*i32::from(eye.gaze_y.clamp(-12,12));
    if dx*dx + dy*dy > 16*16 {return false}
    // Eyelid coordinates measured from the top left of the original 24x24 box.
    let lx = x2+24;
    let ly = y2+24;
    let closed = 48*(12-i32::from(eye.open.min(12)))/12;
    match emotion {
        Emotion::Angry | Emotion::Sad => {
            let high = (48+closed)/2;
            let low = closed;
            let swap = left ^ (emotion==Emotion::Sad);
            let (a,b) = if swap {(low,high)} else {(high,low)};
            ly*48 >= a*(48-lx)+b*lx
        }
        Emotion::Sleepy => ly*2 >= 48+closed,
        Emotion::Happy => ly*5 >= closed*3 && ly*5 < 48*3,
        _ => ly >= closed,
    }
}
