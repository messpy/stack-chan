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
