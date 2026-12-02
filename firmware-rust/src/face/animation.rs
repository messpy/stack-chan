use super::{Eye, Pose};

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
