use embassy_time::{Duration,Instant,Timer};
use stackchan_super_core::{touch::{Gesture,Action},face::Emotion};
use crate::{board::TouchTy,face};
#[embassy_executor::task]
pub async fn input(mut touch:TouchTy){
    let mut gesture=Gesture::default();let mut failed=false;
    loop{
        match touch.touch_point(){
            Ok(point)=>{failed=false;
                if let Some(action)=gesture.observe(Instant::now().as_millis(),point.map(|p|(p.x as u16,p.y as u16))){
                    match action{
                        Action::ToggleTimer=>super::toggle_timer(),
                        Action::ToggleQr=>{let _=face::toggle_qr();},
                        Action::ToggleAp=>{
                            let result=crate::network::control::toggle_ap();
                            log::info!("[wifi] local_ap_request={:?}",result);
                        },
                        Action::CycleExpression=>{
                            if face::qr_visible(){let _=face::toggle_qr();continue;}
                            let (old,_)=face::expression_status();
                            let next=match old{Emotion::Neutral=>Emotion::Happy,Emotion::Happy=>Emotion::Angry,Emotion::Angry=>Emotion::Sad,Emotion::Sad=>Emotion::Sleepy,_=>Emotion::Neutral};
                            face::request_expression(next);
                        }
                    }
                }
            }
            Err(_)=>{gesture.reset();if !failed{log::warn!("[touch] state=read_failed");failed=true;}}
        }
        Timer::after(Duration::from_millis(33)).await;
    }
}
