use embassy_time::{Duration,Timer};
use stackchan_super_core::ui::menu::{self,MenuAction,Screen,Tap};
use crate::{board::TouchTy,face};
#[embassy_executor::task]
pub async fn input(mut touch:TouchTy){
    let mut tap=Tap::default();
    let mut failed=false;
    let mut blocked=true;
    let mut last=None;
    loop{
        match touch.touch_point(){
            Ok(point)=>{
                failed=false;
                let point=point.map(|p|(p.x as u16,p.y as u16));
                let screen=face::visible_screen();
                let qr=face::qr_visible();
                let current=(screen,qr);
                if last!=Some(current){blocked=true;tap.reset();last=Some(current);}
                if blocked{if point.is_none(){blocked=false;}}
                else if let Some((x,y))=tap.observe(point){
                    if qr{let _=face::toggle_qr();}
                    else if let Some(screen)=screen{
                        match menu::hit(screen,x,y){
                            Some(MenuAction::Navigate(next))=>face::navigate(next),
                            Some(MenuAction::Wifi)=>{let r=crate::network::control::toggle_ap();log::info!("[wifi] local_ap_request={:?}",r);},
                            Some(MenuAction::Qr)=>{if face::toggle_qr(){face::navigate(Screen::Face);}},
                            Some(MenuAction::Timer)=>super::toggle_timer(),
                            None=>{},
                        }
                    }
                }
            }
            Err(_)=>{tap.reset();blocked=true;if !failed{log::warn!("[touch] state=read_failed");failed=true;}}
        }
        Timer::after(Duration::from_millis(33)).await;
    }
}
