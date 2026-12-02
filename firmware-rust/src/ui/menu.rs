//! Native UI geometry derived from stackchan-super 31a06776:
//! chat-status-bar.ts, drawer.ts, mini-app-launcher.ts, theme.ts.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(u8)]
pub enum Screen{Face=0,Drawer=1,Launcher=2,Wifi=3,Timer=4,FaceChoice=5,EmotionChoice=6,Alarm=7,Reservations=8,Settings=9,Volume=10,Ir=11,Head=12,ClockSetup=13,Ringing=14,Appearance=15}
impl Screen{pub fn from_u8(v:u8)->Self{match v{1=>Self::Drawer,2=>Self::Launcher,3=>Self::Wifi,4=>Self::Timer,5=>Self::FaceChoice,6=>Self::EmotionChoice,7=>Self::Alarm,8=>Self::Reservations,9=>Self::Settings,10=>Self::Volume,11=>Self::Ir,12=>Self::Head,13=>Self::ClockSetup,14=>Self::Ringing,15=>Self::Appearance,_=>Self::Face}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MenuAction{Navigate(Screen),Wifi,Qr,Timer,Sound,Expression(crate::face::Emotion),Local(super::local_apps::Action)}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum WifiState{Ap,Station,Ready,Busy,Unavailable}
pub const BAR:u16=44;
pub const DRAWER_X:u16=160;
pub const DRAWER_TOP:u16=14;
pub const ROW:u16=44;
const APPS:&[(&str,Option<Screen>)]=&[("Wi-Fi設定",Some(Screen::Wifi)),("タイマー",Some(Screen::Timer)),("アラーム",Some(Screen::Alarm)),("設定",Some(Screen::Settings)),("赤外線リモコン",Some(Screen::Ir)),("オフライン音声操作",None),("AIスケジュール",None),("見守りカメラ",None),("AIを選ぶ",None),("会話履歴",None),("話す人を選択",None),("時計設定",Some(Screen::ClockSetup))];
pub fn scrollable(s:Screen)->bool{super::drawer::is_drawer(s)||s==Screen::Launcher}
pub fn max_scroll(s:Screen)->u16{if s==Screen::Launcher{(APPS.len() as u16*ROW).saturating_sub(188)}else{super::drawer::max_scroll(s)}}
pub const APPS_X:u16=232;
pub const MENU_X:u16=276;
pub const BG:u32=0x101214;
pub const SURFACE:u32=0x202428;
pub const DIVIDER:u32=0x30363c;
pub const TEXT:u32=0xffffff;
pub const MUTED:u32=0xb8c0c8;
pub const ACCENT:u32=0x42bde8;
pub const fn rgb565(c:u32)->u16{(((c>>19)&31)<<11|((c>>10)&63)<<5|((c>>3)&31)) as u16}
pub fn hit(screen:Screen,x:u16,y:u16)->Option<MenuAction>{hit_scrolled(screen,x,y,0)}
pub fn hit_scrolled(screen:Screen,x:u16,y:u16,scroll:u16)->Option<MenuAction>{
    use MenuAction::{Navigate,Qr};use Screen::*;
    if x>=320||y>=240{return None;}
    match screen{
        Face=>if y<BAR&&x>=MENU_X{Some(Navigate(Drawer))}else if y<BAR&&x>=APPS_X{Some(Navigate(Launcher))}else{None},
        Drawer|FaceChoice|EmotionChoice=>if x<DRAWER_X||y<DRAWER_TOP{Some(Navigate(Face))}else{super::drawer::hit(screen,y-DRAWER_TOP+scroll)},
        Launcher=>if y<BAR&&x<BAR{Some(Navigate(Face))}else if y>=BAR+8{APPS.get(usize::from((y-BAR-8+scroll.min(max_scroll(screen)))/ROW)).and_then(|(_,s)|s.map(Navigate))}else{None},
        Wifi=>if y<BAR&&x<BAR{Some(Navigate(Face))}else if y>=BAR+8{match (y-BAR-8)/ROW{0=>Some(MenuAction::Wifi),1=>Some(Qr),_=>None}}else{None},
        Timer|Alarm|Reservations|Settings|Volume|Ir|Head|ClockSetup|Ringing|Appearance=>super::local_apps::hit(screen,x,y),
    }
}
// Only a stationary completed touch activates an action, as in ActionButton.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TouchEnd{Tap(u16,u16),Drag{start:(u16,u16),end:(u16,u16)}}
#[derive(Default)]
pub struct Tap{start:Option<(u16,u16)>,last:Option<(u16,u16)>,moved:bool}
impl Tap{
    pub fn reset(&mut self){*self=Self::default();}
    pub fn observe(&mut self,point:Option<(u16,u16)>)->Option<(u16,u16)>{
        match self.observe_end(point){Some(TouchEnd::Tap(x,y))=>Some((x,y)),_=>None}
    }
    pub fn observe_end(&mut self,point:Option<(u16,u16)>)->Option<TouchEnd>{
        match point{
            Some((x,y))=>{if let Some((a,b))=self.start{self.moved|=a.abs_diff(x)>6||b.abs_diff(y)>6;}else{self.start=Some((x,y));}self.last=point;None}
            None=>{let result=match (self.start,self.last){(Some(start),Some(end)) if self.moved=>Some(TouchEnd::Drag{start,end}),(Some((x,y)),_)=>Some(TouchEnd::Tap(x,y)),_=>None};self.reset();result}
        }
    }
}
use super::{font,icons::{self,Icon},status::Status};
fn wifi_label(wifi:WifiState)->&'static str{match wifi{
    WifiState::Ap=>"AP停止",WifiState::Station|WifiState::Ready=>"AP開始",
    WifiState::Busy=>"切替中",WifiState::Unavailable=>"利用不可",
}}
/// None means retain the face pixel beneath the chrome.
pub fn pixel(screen:Screen,x:u16,y:u16,wifi:WifiState)->Option<u16>{pixel_with_status(screen,x,y,wifi,Status::default())}
pub fn pixel_with_status(screen:Screen,x:u16,y:u16,wifi:WifiState,status:Status)->Option<u16>{pixel_view(screen,x,y,wifi,status,0,crate::face::Emotion::Neutral,false,super::local_apps::View::default())}
pub fn pixel_view(screen:Screen,x:u16,y:u16,wifi:WifiState,status:Status,scroll:u16,emotion:crate::face::Emotion,speaker:bool,local:super::local_apps::View)->Option<u16>{
    use Screen::*;
    if x>=320||y>=240{return None;}
    if let Some(color)=super::local_apps::pixel(screen,x,y,local){return Some(rgb565(color));}
    let drawer=super::drawer::is_drawer(screen);
    if screen==Face || (drawer&&(x<DRAWER_X||y<DRAWER_TOP)){
        if y<BAR{
            return Some(rgb565(status.color(x,y)));
        }
        return None;
    }
    if drawer{return Some(rgb565(super::drawer::pixel(screen,x-DRAWER_X,y-DRAWER_TOP+scroll,emotion,speaker)));}
    let (left,top)=(0,BAR+8);
    if screen!=Drawer&&y<BAR{
        let title=match screen{Launcher=>"ミニアプリ",Wifi=>"Wi-Fi設定",Timer=>"タイマー",_=>""};
        return Some(rgb565(if icons::pixel(Icon::Back,x as i32-22,y as i32-22)==Some(true)||font::pixel(title,x,y,48,16,12){TEXT}else{SURFACE}));
    }
    if y<top{return Some(rgb565(BG));}
    let content_y=y-top+if screen==Launcher{scroll.min(max_scroll(screen))}else{0};
    let row=content_y/ROW;
    let row_y=content_y%ROW;
    let entry=match screen{
        Drawer|FaceChoice|EmotionChoice=>None,
        Launcher=>APPS.get(usize::from(row)).map(|(label,s)|(*label,match s{Some(Wifi)=>Icon::Wifi,Some(Timer|Alarm)=>Icon::Clock,_=>Icon::Apps})),
        Wifi=>match row{0=>Some((wifi_label(wifi),Icon::Wifi)),1=>Some((if wifi==WifiState::Ap{"QRコード"}else{"APのみ"},Icon::Apps)),_=>None},
        Timer|Alarm|Reservations|Settings|Volume|Ir|Head|ClockSetup|Ringing|Appearance=>None,
        Face=>None,
    };
    let color=if let Some((label,icon))=entry{
        let disabled=(screen==Launcher&&APPS.get(usize::from(row)).is_some_and(|(_,s)|s.is_none()))||screen==Wifi&&((row==0&&matches!(wifi,WifiState::Unavailable|WifiState::Busy))||(row==1&&wifi!=WifiState::Ap));
        let ink=if disabled{MUTED}else{TEXT};
        let center=if screen==Drawer{20}else{24};
        let text_left=if screen==Drawer{36}else{42};
        match icons::pixel(icon,x as i32-i32::from(left+center),i32::from(row_y)-22){
            Some(true)=>ink,Some(false)=>BG,
            None if font::pixel(label,x,row_y,left+text_left,16,12)=>ink,
            _ if row_y==ROW-1=>DIVIDER,
            _=>SURFACE,
        }
    }else if screen==Drawer{SURFACE}else{BG};
    Some(rgb565(color))
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn existing_geometry(){
        assert_eq!(hit(Screen::Face,231,20),None);
        assert_eq!(hit(Screen::Face,232,43),Some(MenuAction::Navigate(Screen::Launcher)));
        assert_eq!(hit(Screen::Face,276,43),Some(MenuAction::Navigate(Screen::Drawer)));
        assert_eq!(hit(Screen::Face,276,44),None);
        assert_eq!(hit(Screen::Drawer,159,100),Some(MenuAction::Navigate(Screen::Face)));
        assert_eq!(hit(Screen::Drawer,160,14),Some(MenuAction::Navigate(Screen::FaceChoice)));
        assert_eq!(hit(Screen::Launcher,12,51),None);
        assert_eq!(hit(Screen::Launcher,12,52),Some(MenuAction::Navigate(Screen::Wifi)));
        assert_eq!(hit(Screen::Wifi,10,10),Some(MenuAction::Navigate(Screen::Face)));
        assert_eq!(pixel(Screen::Face,100,100,WifiState::Ap),None);
        assert!(pixel(Screen::Drawer,200,200,WifiState::Ap).is_some());
    }
    #[test]fn release_only_and_cancel_drag(){
        let mut t=Tap::default();
        assert_eq!(t.observe(Some((280,20))),None);
        assert_eq!(t.observe(None),Some((280,20)));
        assert_eq!(t.observe(None),None);
        t.observe(Some((280,20)));t.observe(Some((280,28)));
        assert_eq!(t.observe(None),None);
    }
    #[test]fn launcher_scroll_and_disabled(){assert_eq!(hit_scrolled(Screen::Launcher,50,52,176),Some(MenuAction::Navigate(Screen::Ir)));assert_eq!(hit_scrolled(Screen::Launcher,50,52,220),None);assert!(max_scroll(Screen::Launcher)>0);}
    #[test]fn colors(){assert_eq!(rgb565(TEXT),0xffff);assert_eq!(rgb565(0xff0000),0xf800);}
}
