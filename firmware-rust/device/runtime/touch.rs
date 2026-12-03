use embassy_time::{Duration,Timer};
use stackchan_super_core::ui::menu::{self,MenuAction,Screen,Tap,TouchEnd};
use crate::{board::TouchTy,face,api::{self,Command}};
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
                if point.is_some(){face::note_activity();}
                let screen=face::visible_screen();
                let qr=face::qr_visible();
                let current=(screen,qr);
                if last!=Some(current){blocked=true;tap.reset();last=Some(current);}
                if blocked{if point.is_none(){blocked=false;}}
                else if let Some(event)=tap.observe_end(point){
                    if let TouchEnd::Drag{start,end}=event{
                        if !qr&&screen.is_some_and(stackchan_super_core::ui::menu::scrollable)&&((screen==Some(Screen::Launcher)&&start.1>=52)||(screen!=Some(Screen::Launcher)&&start.0>=160&&start.1>=14)){
                            if start.1.abs_diff(end.1)>=8{face::scroll_drawer(screen.unwrap(),i32::from(start.1)-i32::from(end.1));}
                        }
                        if !qr&&screen==Some(Screen::Volume)&& (98..150).contains(&start.1){if let Some(MenuAction::Local(action))=stackchan_super_core::ui::local_apps::volume_hit(end.0){super::local_action(action);}}
                        Timer::after(Duration::from_millis(33)).await;
                        continue;
                    }
                    let TouchEnd::Tap(x,y)=event else{continue;};
                    if screen == Some(Screen::Face) && super::sound::file_playing() {
                        if face::file_stop_hit(x, y) { let _ = api::execute(Command::StopRinging); }
                    }
                    else if qr{face::qr_tap(x,y);}
                    else if screen==Some(Screen::Face)&&!face::bar_visible(){face::reveal_bar();}
                    else if let Some(screen)=screen{
                        match menu::hit_scrolled(screen,x,y,face::drawer_scroll()){
                            Some(MenuAction::Navigate(next))=>{if next==Screen::ClockSetup{super::open_clock();}if next==Screen::Reservations{super::open_reservations();}face::navigate(next);},
                            Some(MenuAction::Wifi)=>{let r=api::execute(Command::ToggleAp);log::info!("[wifi] local_ap_request={:?}",r);},
                            Some(MenuAction::Qr)=>{if face::toggle_qr(){face::navigate(Screen::Face);}},
                            Some(MenuAction::Timer)=>super::toggle_timer(),
                            Some(MenuAction::Local(action))=>super::local_action(action),
                            Some(MenuAction::Sound)=>{if api::execute(Command::TestSound).is_ok(){face::navigate(Screen::Face);}},
                            Some(MenuAction::Expression(e))=>{let _=api::execute(Command::Expression(e));face::navigate(Screen::Drawer);},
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
