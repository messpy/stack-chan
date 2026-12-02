//! Face AppBar, same positions as chat-status-bar.ts. No invented battery value.
use super::{font,icons::{self,Icon},menu::{SURFACE,TEXT,MUTED,APPS_X,MENU_X}};
#[derive(Clone,Copy,Debug,PartialEq,Eq,Default)]
pub enum Network{#[default] Offline,Connecting,Connected,Ap}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Default)]
pub struct Clock(Option<(u8,u8)>);
impl Clock{
    pub fn from_epoch(input:Option<(u64,i16)>)->Self{
        let Some((epoch,offset))=input else{return Self(None);};
        if epoch<=1672722071||epoch>i64::MAX as u64||!(-840..=840).contains(&offset){return Self(None);}
        let minutes=((epoch/60) as i64+i64::from(offset)).rem_euclid(1440);
        Self(Some(((minutes/60) as u8,(minutes%60) as u8)))
    }
    pub fn bytes(self)->[u8;5]{
        if let Some((h,m))=self.0{[b'0'+h/10,b'0'+h%10,b':',b'0'+m/10,b'0'+m%10]}else{*b"--:--"}
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Default)]
pub struct Status{pub clock:Clock,pub network:Network,pub battery:Option<u8>,pub charging:bool}
impl Status{
    pub fn color(self,x:u16,y:u16)->u32{
        let (label,ink)=match self.network{Network::Offline=>("OFF",0xb8c0c8),Network::Connecting=>("WAIT",0xf0b44c),Network::Connected=>("Wi-Fi",0x42c878),Network::Ap=>("AP",0x42bde8)};
        if y<14&&font::pixel(label,x,y,28,0,12){return ink;}
        let fill=if self.charging{0x42c878}else{TEXT};
        if (2..24).contains(&x)&&(19..30).contains(&y){
            if x==2||x==23||y==19||y==29{return MUTED;}
            if self.battery.is_some_and(|n|u32::from(x-3)*100<u32::from(n)*20){return fill;}
        }
        if x==24&&(22..27).contains(&y){return MUTED;}
        let mut digits=[b'0',b'0',b'0',b'%'];
        if let Some(n)=self.battery.filter(|&n|n<=100){digits[0]+=n/100;digits[1]+=n/10%10;digits[2]+=n%10;let t=core::str::from_utf8(&digits).unwrap_or("--");let t=if n==0{"0%"}else{t.trim_start_matches('0')};if font::pixel(t,x,y,28,18,12){return TEXT;}}
        else if font::pixel("--",x,y,28,18,12){return MUTED;}
        let b=self.clock.bytes();let t=core::str::from_utf8(&b).unwrap_or("--:--");
        let left=160u16.saturating_sub(font::width(t,24)/2);
        if font::pixel(t,x,y,left,10,24){return TEXT;}
        if x>=APPS_X{
            let (left,icon)=if x>=MENU_X{(MENU_X,Icon::Menu)}else{(APPS_X,Icon::Apps)};
            if icons::pixel(icon,i32::from(x-left)-22,i32::from(y)-22)==Some(true){return TEXT;}
        }
        SURFACE
    }
}
#[cfg(test)]mod tests{use super::*;#[test]fn clock_offsets_and_unknown(){
    assert_eq!(Clock::from_epoch(None).bytes(),*b"--:--");
    let day=20000*86400;
    assert_eq!(Clock::from_epoch(Some((day,540))).bytes(),*b"09:00");
    assert_eq!(Clock::from_epoch(Some((day,-60))).bytes(),*b"23:00");
}}
