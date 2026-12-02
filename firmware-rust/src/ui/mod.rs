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


use crate::network::wifi::{WifiQr,AP_WEB_URL};
/// The AP screen mirrors the legacy white two-column layout.
/// Each QR gets its own 152-pixel wide region including its quiet zone.
pub fn qr_close_hit(x:u16,y:u16)->bool{x<320&&(204..240).contains(&y)}
pub fn qr_screen_pixel(wifi:&WifiQr,browser:Option<&WifiQr>,x:u16,y:u16)->u16{
    if x>=320||y>=240{return 0xffff;}
    let mut dark=false;
    let text=|s:&str,c:u16,t:u16|font::pixel(s,x,y,c.saturating_sub(font::width(s,12)/2),t,12);
    if y<24{
        dark=text("1. 本体へ接続",80,4)||text("2. 操作画面",240,4);
    }else if y<176{
        let qr=if x<160{Some((wifi,4))}else{browser.map(|q|(q,164))};
        if let Some((q,left))=qr{
            dark=q.pixel_in(i32::from(x),i32::from(y),left,24,152,152)==Some(false);
        }else{
            dark=text("利用不可",240,90);
        }
    }else if y<204{
        dark=text("Wi-Fi接続を維持",80,180)||text(AP_WEB_URL,240,180);
    }else{
        if y==204{return menu::rgb565(0xd7e1d8);}
        return if text("戻る",160,214){0xffff}else{menu::rgb565(0x173e3b)};
    }
    if dark{0}else{0xffff}
}
#[cfg(test)]
mod qr_screen_tests{
    use super::*;
    #[test]fn both_symbols_drawn_with_nonoverlapping_quiet_zones(){
        let wifi=WifiQr::new("StackWiFi","test-only").unwrap();
        let web=WifiQr::browser().unwrap();
        for (q,left) in [(&wifi,4),(&web,164)]{
            let scale=152/(q.side()+8);
            let size=(q.side()+8)*scale;
            let x=left+(152-size)/2;
            let y=24+(152-size)/2;
            assert!(scale>=2);
            assert_eq!(qr_screen_pixel(&wifi,Some(&web),x as u16,y as u16),0xffff);
            assert_eq!(qr_screen_pixel(&wifi,Some(&web),(x+4*scale) as u16,(y+4*scale) as u16),0);
        }
        assert_eq!(qr_screen_pixel(&wifi,Some(&web),159,100),0xffff);
        assert_eq!(qr_screen_pixel(&wifi,Some(&web),160,100),0xffff);
        assert_eq!(qr_screen_pixel(&wifi,None,200,50),0xffff);
    }
    #[test]fn largest_wifi_symbol_keeps_two_pixels_per_module(){
        let ssid=[b';';32];
        let pass=[b';';63];
        let q=WifiQr::new(core::str::from_utf8(&ssid).unwrap(),core::str::from_utf8(&pass).unwrap()).unwrap();
        assert!(152/(q.side()+8)>=2);
    }
    #[test]fn only_back_button_dismisses(){
        assert!(!qr_close_hit(80,100));assert!(!qr_close_hit(240,100));
        assert!(!qr_close_hit(160,203));assert!(qr_close_hit(160,204));
        assert!(qr_close_hit(319,239));assert!(!qr_close_hit(320,239));
    }
}
