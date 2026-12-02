//! Local setup overlay policy independent of the LCD driver.
pub const QR_DISPLAY_MS:u64=60_000;
#[derive(Default)]
pub struct QrWindow { ap_seen:bool, until:Option<u64> }
impl QrWindow {
    /// Auto-open once per observed AP session; a local toggle closes or reopens.
    /// Leaving AP immediately invalidates all display requests.
    pub fn observe(&mut self,now:u64,ap:bool,toggle:bool)->bool{
        if !ap{self.ap_seen=false;self.until=None;return false;}
        if !self.ap_seen{
            self.ap_seen=true;
            self.until=Some(now.saturating_add(QR_DISPLAY_MS));
            return true;
        }
        if self.until.is_some_and(|until|now>=until){self.until=None;}
        if toggle{
            self.until=if self.until.is_some(){None}else{Some(now.saturating_add(QR_DISPLAY_MS))};
        }
        self.until.is_some()
    }
    pub fn drawn(&mut self,now:u64){if self.until.is_some(){self.until=Some(now.saturating_add(QR_DISPLAY_MS));}}
    pub fn failed(&mut self){self.until=None;}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn local_toggle_and_timeout(){
        let mut q=QrWindow::default();
        assert!(!q.observe(0,false,true));
        assert!(q.observe(1,true,false));
        q.drawn(100);
        assert!(q.observe(60099,true,false));
        assert!(!q.observe(60100,true,false));
        assert!(q.observe(60101,true,true));
        assert!(!q.observe(60102,true,true));
        assert!(!q.observe(60103,true,false));
    }
    #[test]fn session_exit_and_failure(){
        let mut q=QrWindow::default();
        assert!(q.observe(0,true,false));
        q.failed();
        assert!(!q.observe(1,true,false));
        assert!(q.observe(2,true,true));
        assert!(!q.observe(3,false,true));
        assert!(q.observe(4,true,false));
    }
}

pub mod menu;

pub mod font;
pub mod icons;
pub mod status;

pub mod drawer;

pub mod local_apps;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(u8)]
pub enum QrPage { Wifi=1, Browser=2 }
impl QrPage {
    pub fn from_u8(n:u8)->Option<Self>{match n{1=>Some(Self::Wifi),2=>Some(Self::Browser),_=>None}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum QrTap { Select(QrPage), Close }
/// Top tabs select the two QR codes; bottom bar closes the overlay.
/// Taps on the QR itself are ignored, so scanning cannot dismiss it.
pub fn qr_hit(x:u16,y:u16,web_enabled:bool)->Option<QrTap>{
    if x>=320||y>=240{return None;}
    if y>=218{return Some(QrTap::Close);}
    if y>=22{return None;}
    if x<160{return Some(QrTap::Select(QrPage::Wifi));}
    if web_enabled{Some(QrTap::Select(QrPage::Browser))}else{None}
}
/// One automatic transition per AP session, only when the Wi-Fi page is visible.
#[derive(Default)]
pub struct QrAuto { handled:bool }
impl QrAuto {
    pub fn observe(&mut self,ap:bool,lease:bool,visible:bool,web_enabled:bool)->bool{
        if !ap{self.handled=false;return false;}
        if lease&&!self.handled{
            self.handled=true;
            return visible&&web_enabled;
        }
        false
    }
}
#[cfg(test)]
mod qr_page_tests{
    use super::*;
    #[test]fn tabs_and_close(){
        assert_eq!(qr_hit(159,21,true),Some(QrTap::Select(QrPage::Wifi)));
        assert_eq!(qr_hit(160,21,true),Some(QrTap::Select(QrPage::Browser)));
        assert_eq!(qr_hit(160,22,true),None);
        assert_eq!(qr_hit(160,217,true),None);
        assert_eq!(qr_hit(160,218,true),Some(QrTap::Close));
        assert_eq!(qr_hit(160,10,false),None);
    }
    #[test]fn automatic_switch_once_per_session(){
        let mut a=QrAuto::default();
        assert!(!a.observe(true,false,true,true));
        assert!(a.observe(true,true,true,true));
        assert!(!a.observe(true,true,true,true));
        assert!(!a.observe(false,false,false,true));
        assert!(!a.observe(true,true,false,true));
        assert!(!a.observe(true,true,true,true));
    }
}
