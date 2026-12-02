use embassy_time::{Duration,Instant,Timer};
use stackchan_super_core::{touch::{Gesture,Action},face::Emotion,ui::menu::{self,MenuAction}};
use crate::{board::TouchTy,face};
#[embassy_executor::task]
pub async fn input(mut touch:TouchTy){
    let mut gesture=Gesture::default();
    let mut failed=false;
    // A menu transition consumes the current contact until physical release.
    let mut blocked=false;
    let mut last_menu=false;
    loop{
        match touch.touch_point(){
            Ok(point)=>{
                failed=false;
                let point=point.map(|p|(p.x as u16,p.y as u16));
                let in_menu=face::menu_visible();
                if in_menu!=last_menu{blocked=true;gesture.reset();last_menu=in_menu;}
                if point.is_none(){blocked=false;gesture.reset();}
                if in_menu {
                    if !blocked{
                        if let Some((x,y))=point{
                            blocked=true;
                            if let Some(action)=menu::hit(x,y){
                                match action{
                                    MenuAction::Wifi=>{let r=crate::network::control::toggle_ap();log::info!("[wifi] local_ap_request={:?}",r);if r==crate::network::control::Outcome::Accepted{face::close_menu();}},
                                    MenuAction::Qr=>{if face::toggle_qr(){face::close_menu();}},
                                    MenuAction::Timer=>{super::toggle_timer();face::close_menu();},
                                    MenuAction::Back=>face::close_menu(),
                                }
                            }
                        }
                    }
                }else if !blocked{
                    if let Some(action)=gesture.observe(Instant::now().as_millis(),point){
                        match action{
                            Action::ToggleTimer=>super::toggle_timer(),
                            Action::ToggleQr=>{let _=face::toggle_qr();},
                            Action::OpenMenu=>{face::open_menu();blocked=true;},
                            Action::ToggleAp=>{
                                let result=crate::network::control::toggle_ap();
                                log::info!("[wifi] local_ap_request={:?}",result);
                            },
                            Action::CycleExpression=>{
                                if face::qr_visible(){let _=face::toggle_qr();}
                                else{
                                    let (old,_)=face::expression_status();
                                    let next=match old{Emotion::Neutral=>Emotion::Happy,Emotion::Happy=>Emotion::Angry,Emotion::Angry=>Emotion::Sad,Emotion::Sad=>Emotion::Sleepy,_=>Emotion::Neutral};
                                    face::request_expression(next);
                                }
                            }
                        }
                    }
                }
            }
            Err(_)=>{gesture.reset();blocked=true;if !failed{log::warn!("[touch] state=read_failed");failed=true;}}
        }
        Timer::after(Duration::from_millis(33)).await;
    }
}
