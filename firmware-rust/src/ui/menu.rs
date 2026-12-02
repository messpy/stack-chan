//! Native UI geometry derived from stackchan-super 31a06776:
//! chat-status-bar.ts, drawer.ts, mini-app-launcher.ts, theme.ts.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(u8)]
pub enum Screen{Face=0,Drawer=1,Launcher=2,Wifi=3,Timer=4}
impl Screen{pub fn from_u8(v:u8)->Self{match v{1=>Self::Drawer,2=>Self::Launcher,3=>Self::Wifi,4=>Self::Timer,_=>Self::Face}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MenuAction{Navigate(Screen),Wifi,Qr,Timer}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum WifiState{Ap,Station,Ready,Busy,Unavailable}
pub const BAR:u16=44;
pub const DRAWER_X:u16=160;
pub const DRAWER_TOP:u16=14;
pub const ROW:u16=44;
pub const APPS_X:u16=232;
pub const MENU_X:u16=276;
pub const BG:u32=0x101214;
pub const SURFACE:u32=0x202428;
pub const DIVIDER:u32=0x30363c;
pub const TEXT:u32=0xffffff;
pub const MUTED:u32=0xb8c0c8;
pub const ACCENT:u32=0x42bde8;
pub const fn rgb565(c:u32)->u16{(((c>>19)&31)<<11|((c>>10)&63)<<5|((c>>3)&31)) as u16}
pub fn hit(screen:Screen,x:u16,y:u16)->Option<MenuAction>{
    use MenuAction::{Navigate,Qr};use Screen::*;
    if x>=320||y>=240{return None;}
    match screen{
        Face=>if y<BAR&&x>=MENU_X{Some(Navigate(Drawer))}else if y<BAR&&x>=APPS_X{Some(Navigate(Launcher))}else{None},
        Drawer=>if x<DRAWER_X||y<DRAWER_TOP{Some(Navigate(Face))}else{match (y-DRAWER_TOP)/ROW{0=>Some(Navigate(Wifi)),1=>Some(Navigate(Launcher)),2=>Some(Navigate(Timer)),_=>None}},
        Launcher=>if y<BAR&&x<BAR{Some(Navigate(Face))}else if y>=BAR+8{match (y-BAR-8)/ROW{0=>Some(Navigate(Wifi)),1=>Some(Navigate(Timer)),_=>None}}else{None},
        Wifi=>if y<BAR&&x<BAR{Some(Navigate(Face))}else if y>=BAR+8{match (y-BAR-8)/ROW{0=>Some(MenuAction::Wifi),1=>Some(Qr),_=>None}}else{None},
        Timer=>if y<BAR&&x<BAR{Some(Navigate(Face))}else if (BAR+8..BAR+8+ROW).contains(&y){Some(MenuAction::Timer)}else{None},
    }
}
// Only a stationary completed touch activates an action, as in ActionButton.
#[derive(Default)]
pub struct Tap{start:Option<(u16,u16)>,moved:bool}
impl Tap{
    pub fn reset(&mut self){*self=Self::default();}
    pub fn observe(&mut self,point:Option<(u16,u16)>)->Option<(u16,u16)>{
        match point{
            Some((x,y))=>{if let Some((a,b))=self.start{self.moved|=a.abs_diff(x)>6||b.abs_diff(y)>6;}else{self.start=Some((x,y));}None}
            None=>{let p=if self.moved{None}else{self.start};self.reset();p}
        }
    }
}
fn glyph(b:u8)->[u8;7]{
    match b{
        b'A'=>[14,17,17,31,17,17,17],
        b'B'=>[30,17,17,30,17,17,30],
        b'C'=>[14,17,16,16,16,17,14],
        b'D'=>[30,17,17,17,17,17,30],
        b'E'=>[31,16,16,30,16,16,31],
        b'F'=>[31,16,16,30,16,16,16],
        b'G'=>[14,17,16,23,17,17,14],
        b'I'=>[31,4,4,4,4,4,31],
        b'K'=>[17,18,20,24,20,18,17],
        b'L'=>[16,16,16,16,16,16,31],
        b'M'=>[17,27,21,21,17,17,17],
        b'N'=>[17,25,21,19,17,17,17],
        b'O'=>[14,17,17,17,17,17,14],
        b'P'=>[30,17,17,30,16,16,16],
        b'Q'=>[14,17,17,17,21,18,13],
        b'R'=>[30,17,17,30,20,18,17],
        b'S'=>[15,16,16,14,1,1,30],
        b'T'=>[31,4,4,4,4,4,4],
        b'U'=>[17,17,17,17,17,17,14],
        b'V'=>[17,17,17,17,17,10,4],
        b'W'=>[17,17,17,21,21,21,10],
        b'Y'=>[17,17,10,4,4,4,4],
        _=>[0;7],
    }
}
fn text_pixel(text:&[u8],x:u16,y:u16,left:u16,top:u16,scale:u16)->bool{
    if x<left||y<top{return false;}
    let dx=(x-left)/scale;let dy=(y-top)/scale;
    if dy>=7||dx%6>=5{return false;}
    let Some(&b)=text.get(usize::from(dx/6))else{return false;};
    glyph(b)[usize::from(dy)]&(1<<(4-dx%6))!=0
}

fn icon(x:u16,y:u16,left:u16,kind:u8)->bool{
    if x<left+12||x>=left+32||y<12||y>=32{return false;}
    let a=x-left-12;let b=y-12;
    match kind{
        0=> (3..17).contains(&a)&&matches!(b,4|5|9|10|14|15),
        1=> (a<8||a>=12)&&(b<8||b>=12),
        _=> (a>=3&&a<=16&&(9..=10).contains(&b))||(a>=3&&a<=11&&(a.abs_diff(3)==b.abs_diff(10)||a.abs_diff(3)==b.abs_diff(9))),
    }
}
fn wifi_label(wifi:WifiState)->&'static[u8]{match wifi{
    WifiState::Ap=>b"STOP AP",WifiState::Station|WifiState::Ready=>b"START AP",
    WifiState::Busy=>b"WIFI BUSY",WifiState::Unavailable=>b"UNAVAILABLE",
}}
/// None means retain the face pixel beneath the chrome.
pub fn pixel(screen:Screen,x:u16,y:u16,wifi:WifiState)->Option<u16>{
    use Screen::*;
    if x>=320||y>=240{return None;}
    if screen==Face || (screen==Drawer&&(x<DRAWER_X||y<DRAWER_TOP)){
        if y<BAR&&x>=APPS_X{
            let on=icon(x,y,if x>=MENU_X{MENU_X}else{APPS_X},if x>=MENU_X{0}else{1});
            return Some(rgb565(if on{TEXT}else{SURFACE}));
        }
        return None;
    }
    let (left,top)=if screen==Drawer{(DRAWER_X,DRAWER_TOP)}else{(0,BAR+8)};
    if screen!=Drawer&&y<BAR{
        let title:&[u8]=match screen{Launcher=>b"MINI APPS",Wifi=>b"WIFI",Timer=>b"TIMER",_=>b""};
        return Some(rgb565(if icon(x,y,0,2)||text_pixel(title,x,y,48,15,2){TEXT}else{SURFACE}));
    }
    if y<top{return Some(rgb565(BG));}
    let row=(y-top)/ROW;
    let label:Option<&[u8]>=match screen{
        Drawer=>match row{0=>Some(b"WIFI"),1=>Some(b"MINI APPS"),2=>Some(b"TIMER"),_=>None},
        Launcher=>match row{0=>Some(b"WIFI"),1=>Some(b"TIMER"),_=>None},
        Wifi=>match row{0=>Some(wifi_label(wifi)),1=>Some(if wifi==WifiState::Ap{b"QR CODE"}else{b"QR AP ONLY"}),_=>None},
        Timer=>if row==0{Some(b"TIMER TOGGLE")}else{None},
        Face=>None,
    };
    let color=if let Some(label)=label{
        if text_pixel(label,x,y,left+12,top+row*ROW+15,2){
            if screen==Wifi&&((row==0&&matches!(wifi,WifiState::Unavailable|WifiState::Busy))||(row==1&&wifi!=WifiState::Ap)){MUTED}else{TEXT}
        }else if (y-top)%ROW==ROW-1{DIVIDER}else{SURFACE}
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
        assert_eq!(hit(Screen::Drawer,160,14),Some(MenuAction::Navigate(Screen::Wifi)));
        assert_eq!(hit(Screen::Launcher,12,51),None);
        assert_eq!(hit(Screen::Launcher,12,52),Some(MenuAction::Navigate(Screen::Wifi)));
        assert_eq!(hit(Screen::Wifi,10,10),Some(MenuAction::Navigate(Screen::Face)));
        assert_eq!(pixel(Screen::Face,100,100,WifiState::Ap),None);
        assert_eq!(pixel(Screen::Drawer,200,200,WifiState::Ap),Some(rgb565(SURFACE)));
    }
    #[test]fn release_only_and_cancel_drag(){
        let mut t=Tap::default();
        assert_eq!(t.observe(Some((280,20))),None);
        assert_eq!(t.observe(None),Some((280,20)));
        assert_eq!(t.observe(None),None);
        t.observe(Some((280,20)));t.observe(Some((280,28)));
        assert_eq!(t.observe(None),None);
    }
    #[test]fn colors(){assert_eq!(rgb565(TEXT),0xffff);assert_eq!(rgb565(0xff0000),0xf800);}
}
