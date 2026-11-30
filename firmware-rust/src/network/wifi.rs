//! Wi-Fi mode and credentials validation, independent of ESP hardware.
use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Off, Station, AccessPoint }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Disabled, Starting, Associating, WaitingForIp, Connected, AccessPoint, Retry, Failed }

pub const RETRY_MS: u64 = 3000;
pub const DHCP_NOTICE_MS: u64 = 15000;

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
