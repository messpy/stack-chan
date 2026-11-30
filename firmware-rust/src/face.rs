//! Native monochrome SimpleFace geometry from stackchan-super (31a06776):
//! behaviors/face.ts, parts/eye.ts, parts/mouth.ts, face-state.ts.
//! Binary pixel coverage; Piu's anti-aliased edge rasterization is not reproduced.
use crate::Error;

pub const WIDTH: u16 = 320;
pub const HEIGHT: u16 = 240;
pub const MAX_BAND_BYTES: usize = 90 * 8 * 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emotion { Neutral, Angry, Sad, Happy, Sleepy, Doubtful, Cold, Hot }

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub left: Eye,
    pub right: Eye,
    pub mouth_open: u8, // 0..=100
    pub breath_y: i8, // -6..=6
    pub emotion: Emotion,
}
impl Default for Pose {
    fn default() -> Self {
        Self { left: Eye::default(), right: Eye::default(), mouth_open: 0, breath_y: 0, emotion: Emotion::Neutral }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile { pub x: u16, pub y: u16, pub w: u16, pub h: u16 }
// Includes the original 24x24 eye clipping region plus +/-6 px breathing.
pub const TILES: [Tile; 3] = [
    Tile { x: 78, y: 75, w: 24, h: 36 },
    Tile { x: 218, y: 78, w: 24, h: 36 },
    Tile { x: 115, y: 113, w: 90, h: 70 },
];

fn eye_pixel(x:i32,y:i32,cx:i32,cy:i32,eye:Eye,emotion:Emotion,left:bool)->bool {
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
pub fn mouth_rect(pose:Pose)->Tile {
    let n=u16::from(pose.mouth_open.min(100));
    // Math.round of the original separate width, height and offsets.
    let w=(9000-40*n+50)/100;
    let h=(800+50*n+50)/100;
    let x=115+(40*n+100)/200;
    let y=119+(5000-50*n+100)/200;
    Tile{x,y:(i32::from(y)+i32::from(pose.breath_y.clamp(-6,6))) as u16,w,h}
}
pub fn white_pixel(pose:Pose,x:u16,y:u16)->bool {
    if x>=WIDTH||y>=HEIGHT{return false}
    let breath=i32::from(pose.breath_y.clamp(-6,6));
    if eye_pixel(i32::from(x),i32::from(y),90,93+breath,pose.left,pose.emotion,true)||
       eye_pixel(i32::from(x),i32::from(y),230,96+breath,pose.right,pose.emotion,false){return true}
    let m=mouth_rect(pose);
    x>=m.x && x<m.x+m.w && y>=m.y && y<m.y+m.h
}
/// Render at most eight scanlines of a dirty tile. RGB565 black/white are
/// endian-independent, so this needs no display-specific byte swap.
pub fn render_band(pose:Pose,tile:Tile,row:u16,rows:u16,out:&mut [u8])->Result<usize,Error>{
    if !TILES.contains(&tile)||rows==0||rows>8||row>=tile.h||rows>tile.h-row{return Err(Error::InvalidInput)}
    let len=usize::from(tile.w)*usize::from(rows)*2;
    if out.len()<len{return Err(Error::InvalidInput)}
    let mut i=0;
    for y in tile.y+row..tile.y+row+rows {for x in tile.x..tile.x+tile.w {
        let v=if white_pixel(pose,x,y){255}else{0};
        out[i]=v;out[i+1]=v;i+=2;
    }}
    Ok(len)
}

/// Bounded deterministic animation for first boot; no heap and no RNG driver.
/// Blink timing follows the original ranges and easing; gaze uses a bounded
/// discrete approximation instead of the original normal distribution.
pub struct Motion { seed:u32, blink_start:u64, blink_duration:u64, blinking:bool, gaze_due:u64, gaze_x:i8,gaze_y:i8 }
impl Motion {
    pub fn new(seed:u32)->Self{
        let mut m=Self{seed:seed.max(1),blink_start:0,blink_duration:0,blinking:false,gaze_due:0,gaze_x:0,gaze_y:0};
        m.blink_duration=m.between(400,5000);m.gaze_due=m.between(300,2000);m
    }
    fn rand(&mut self)->u32{let mut x=self.seed;x^=x<<13;x^=x>>17;x^=x<<5;self.seed=x;x}
    fn between(&mut self,lo:u64,hi:u64)->u64{lo+u64::from(self.rand())%(hi-lo+1)}
    pub fn at(&mut self,elapsed_ms:u64)->Pose{
        // Reset the phase on a large scheduling gap; never loop over missed blinks.
        if elapsed_ms.saturating_sub(self.blink_start)>=self.blink_duration{
            self.blinking=!self.blinking;
            self.blink_start=elapsed_ms;
            self.blink_duration=if self.blinking{self.between(200,400)}else{self.between(400,5000)};
        }
        let open=if self.blinking{
            let f=(elapsed_ms.saturating_sub(self.blink_start)*1000/self.blink_duration).min(1000) as i32;
            let eased=if f<250{1000-4*f}else{(f-250)*(f-250)*16/9000};
            ((2400+eased*96/10+500)/1000).clamp(2,12) as u8
        }else{12};
        if elapsed_ms>=self.gaze_due{
            self.gaze_x=(self.rand()%3) as i8-1;
            self.gaze_y=(self.rand()%3) as i8-1;
            self.gaze_due=elapsed_ms.saturating_add(self.between(300,2000));
        }
        // Six-second sine sampled at 250 ms, rounded to +/-6 pixels, then interpolated.
        const SINE:[i8;25]=[0,2,3,4,5,6,6,6,5,4,3,2,0,-2,-3,-4,-5,-6,-6,-6,-5,-4,-3,-2,0];
        let phase=(elapsed_ms%6000) as usize;
        let a=i32::from(SINE[phase/250]);let b=i32::from(SINE[phase/250+1]);
        let v=a*250+(b-a)*(phase%250) as i32;
        let breath_y=if v>=0{(v+125)/250}else{(v-125)/250};
        let eye=Eye{open,gaze_x:self.gaze_x,gaze_y:self.gaze_y};
        Pose{left:eye,right:eye,breath_y:breath_y as i8,..Pose::default()}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn official_neutral_geometry(){
        let p=Pose::default();
        assert!(white_pixel(p,90,93));assert!(white_pixel(p,230,96));
        assert!(!white_pixel(p,98,93));assert!(!white_pixel(p,90,84));
        assert_eq!(mouth_rect(p),Tile{x:115,y:144,w:90,h:8});
        assert!(white_pixel(p,204,151));assert!(!white_pixel(p,205,151));
        let p=Pose{mouth_open:100,..p};
        assert_eq!(mouth_rect(p),Tile{x:135,y:119,w:50,h:58});
    }
    #[test] fn eyelid_and_breath(){
        let p=Pose{left:Eye{open:0,..Eye::default()},breath_y:6,..Pose::default()};
        assert!(!white_pixel(p,90,99));assert!(white_pixel(p,230,102));
        assert_eq!(mouth_rect(p).y,150);
        let p=Pose{emotion:Emotion::Happy,..Pose::default()};
        assert!(white_pixel(p,90,90));assert!(!white_pixel(p,90,99));
    }
    #[test] fn tiles_contain_every_pixel(){
        for breath in [-6,0,6]{for mouth in [0,50,100]{for open in [0,6,12]{
            let eye=Eye{open,gaze_x:12,gaze_y:-12};
            let p=Pose{left:eye,right:eye,breath_y:breath,mouth_open:mouth,..Pose::default()};
            for y in 0..HEIGHT{for x in 0..WIDTH{if white_pixel(p,x,y){
                assert!(TILES.iter().any(|t|x>=t.x&&x<t.x+t.w&&y>=t.y&&y<t.y+t.h));
            }}}
        }}}
    }
    #[test] fn band_bounds_and_motion(){
        let mut buf=[0;MAX_BAND_BYTES];
        assert_eq!(render_band(Pose::default(),TILES[2],0,8,&mut buf),Ok(MAX_BAND_BYTES));
        assert!(render_band(Pose::default(),TILES[2],69,2,&mut buf).is_err());
        let mut m=Motion::new(1);
        for t in (0..60000).step_by(33){let p=m.at(t);assert!((2..=12).contains(&p.left.open));assert!((-6..=6).contains(&p.breath_y));}
    }
}
