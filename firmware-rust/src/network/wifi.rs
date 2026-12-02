//! Wi-Fi mode and credentials validation, independent of ESP hardware.
use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Station, AccessPoint }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Disabled, Starting, Associating, WaitingForIp, Connected, AccessPoint, Retry, Failed }

pub const RETRY_MS: u64 = 3000;
pub const DHCP_NOTICE_MS: u64 = 15000;
pub const DHCP_TIMEOUT_MS: u64 = 30000;

/// A continuous associated link without an IP must not block profile fallback.
#[derive(Default)]
pub struct DhcpWait { since: Option<u64> }
impl DhcpWait {
    pub fn elapsed(&mut self, now:u64, link:bool, has_ip:bool)->Option<u64>{
        if !link || has_ip {self.since=None;return None;}
        Some(now.saturating_sub(*self.since.get_or_insert(now)))
    }
}

/// This prototype supports WPA2 passphrases, not open networks or raw PSKs.
/// No credentials are stored by this function.
pub fn validate(mode: Mode, ssid: &str, password: &str) -> Result<(), Error> {
    if mode == Mode::Off {
        return if ssid.is_empty() && password.is_empty() { Ok(()) } else { Err(Error::InvalidInput) };
    }
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(char::is_control)
        || !(8..=63).contains(&password.len())
        || !password.bytes().all(|b| (32..=126).contains(&b)) {
        return Err(Error::InvalidInput);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn dhcp_deadline_resets_on_ip_or_disconnect(){
        let mut wait=DhcpWait::default();
        assert_eq!(wait.elapsed(100,true,false),Some(0));
        assert_eq!(wait.elapsed(30100,true,false),Some(DHCP_TIMEOUT_MS));
        assert_eq!(wait.elapsed(30200,true,true),None);
        assert_eq!(wait.elapsed(40000,true,false),Some(0));
        assert_eq!(wait.elapsed(45000,false,false),None);
        assert_eq!(wait.elapsed(50000,true,false),Some(0));
    }
    #[test] fn mode_validation() {
        assert_eq!(validate(Mode::Off, "", ""), Ok(()));
        assert_eq!(validate(Mode::Off, "x", "12345678"), Err(Error::InvalidInput));
        assert_eq!(validate(Mode::Station, "home", "12345678"), Ok(()));
        assert_eq!(validate(Mode::AccessPoint, "StackWiFi", "12345678"), Ok(()));
        assert!(validate(Mode::Station, "home", "short").is_err());
        assert!(validate(Mode::AccessPoint, "home", "１２３４５６７８").is_err());
        assert!(validate(Mode::Station, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "12345678").is_err());
        assert!(validate(Mode::Station, "bad\nssid", "12345678").is_err());
    }
}


/// Fixed-memory QR for the provisioning AP only. No web token or STA data.
const QR_VERSION: qrcodegen_no_heap::Version = qrcodegen_no_heap::Version::new(10);
const QR_BUFFER: usize = QR_VERSION.buffer_len();
const MAX_PAYLOAD: usize = 2 * (32 + 63) + 18;
pub const AP_WEB_URL: &str = "http://192.168.4.1/";

fn wifi_payload(ssid: &str, password: &str, out: &mut [u8; MAX_PAYLOAD]) -> Result<usize, Error> {
    validate(Mode::AccessPoint, ssid, password)?;
    let mut n = 0;
    for (part, escape) in [
        ("WIFI:T:WPA;S:", false), (ssid, true), (";P:", false),
        (password, true), (";;", false),
    ] {
        for b in part.bytes() {
            if escape && matches!(b, b'\\' | b';' | b',' | b':' | b'"') {
                out[n] = b'\\';
                n += 1;
            }
            out[n] = b;
            n += 1;
        }
    }
    Ok(n)
}

/// Packed QR modules, independent of LCD or radio state.
pub struct WifiQr {
    modules: [u8; 407],
    side: i32,
}
impl WifiQr {
    pub fn new(ssid: &str, password: &str) -> Result<Self, Error> {
        let mut payload = [0u8; MAX_PAYLOAD];
        let len = wifi_payload(ssid, password, &mut payload)?;
        Self::encode(core::str::from_utf8(&payload[..len]).map_err(|_| Error::InvalidInput)?)
    }
    /// Public local URL only: never include the web token or Wi-Fi password.
    pub fn browser() -> Result<Self, Error> {
        Self::encode(AP_WEB_URL)
    }
    fn encode(text: &str) -> Result<Self, Error> {
        use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};
        let mut temp = [0u8; QR_BUFFER];
        let mut encoded = [0u8; QR_BUFFER];
        let qr = QrCode::encode_text(
            text,
            &mut temp, &mut encoded, QrCodeEcc::Medium, Version::MIN,
            QR_VERSION, None, true,
        ).map_err(|_| Error::InvalidInput)?;
        let side = qr.size();
        let mut image = Self { modules: [0; 407], side };
        for y in 0..side {
            for x in 0..side {
                if qr.get_module(x, y) {
                    let i = (y * side + x) as usize;
                    image.modules[i / 8] |= 1 << (i % 8);
                }
            }
        }
        Ok(image)
    }
    pub fn side(&self) -> i32 { self.side }
    pub fn dark(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.side || y >= self.side { return false; }
        let i = (y * self.side + x) as usize;
        self.modules[i / 8] & (1 << (i % 8)) != 0
    }
    /// Center the symbol within 320x240, with four white modules of quiet zone.
    /// Integer scaling, black outside the symbol, endian-neutral RGB565.
    pub fn white_pixel(&self, x: i32, y: i32) -> bool {
        self.white_pixel_in(x, y, 0, 240)
    }
    /// Center in a vertical LCD region, reserving space for navigation.
    pub fn white_pixel_in(&self, x:i32, y:i32, top:i32, height:i32) -> bool {
        self.pixel_in(x,y,0,top,320,height).unwrap_or(false)
    }
    /// Some(true) is white, Some(false) is dark, None is outside the symbol.
    /// Includes a four-module quiet zone and uses integer scaling only.
    pub fn pixel_in(&self,x:i32,y:i32,left:i32,top:i32,width:i32,height:i32)->Option<bool>{
        let total=self.side+8;
        let scale=width.min(height)/total;
        if scale<1{return None;}
        let size=total*scale;
        let dx=x-left-(width-size)/2;
        let dy=y-top-(height-size)/2;
        if dx<0||dy<0||dx>=size||dy>=size{return None;}
        Some(!self.dark(dx/scale-4,dy/scale-4))
    }
}

#[cfg(test)]
mod qr_tests {
    use super::*;
    #[test]
    fn payload_escapes_reserved_chars_and_keeps_utf8() {
        let mut buf = [0; MAX_PAYLOAD];
        let n = wifi_payload("日本;A", "ab:cd\\ef\"", &mut buf).unwrap();
        assert_eq!(&buf[..n], "WIFI:T:WPA;S:日本\\;A;P:ab\\:cd\\\\ef\\\";;".as_bytes());
    }
    #[test]
    fn max_escaped_credentials_fit_and_quiet_zone_is_white() {
        let ssid = ";;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;;";
        let password = [b';'; 63];
        let qr = WifiQr::new(ssid, core::str::from_utf8(&password).unwrap()).unwrap();
        assert!(qr.side() <= 57);
        let scale = 240 / (qr.side() + 8);
        let size = (qr.side() + 8) * scale;
        let x = (320 - size) / 2;
        let y = (240 - size) / 2;
        assert!(qr.white_pixel(x, y));
        assert!(qr.white_pixel(x + 3 * scale, y + 3 * scale));
        assert!(!qr.white_pixel(x + 4 * scale, y + 4 * scale));
        assert!(!qr.white_pixel(x - 1, y));
    }
    #[test]
    fn browser_qr_matches_public_url_and_fits_navigation_region() {
        assert_eq!(AP_WEB_URL, "http://192.168.4.1/");
        let qr = WifiQr::browser().unwrap();
        let direct = WifiQr::encode(AP_WEB_URL).unwrap();
        assert_eq!(qr.side, direct.side);
        assert_eq!(qr.modules, direct.modules);
        let scale = 196 / (qr.side() + 8);
        let size = scale * (qr.side() + 8);
        let x = (320 - size) / 2;
        let y = 22 + (196 - size) / 2;
        assert!(qr.white_pixel_in(x, y, 22, 196));
        assert!(!qr.white_pixel_in(x + 4*scale, y + 4*scale, 22, 196));
        assert!(!qr.white_pixel_in(x, 21, 22, 196));
    }
    #[test]
    fn reject_invalid_credentials() {
        assert!(WifiQr::new("", "12345678").is_err());
        assert!(WifiQr::new("StackWiFi", "short").is_err());
    }
}
