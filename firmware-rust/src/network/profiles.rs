//! Bounded Wi-Fi profile registry. No allocation or credential logging.
use crate::storage::{WifiProfile, StorageError};

pub const MAX_PROFILES: usize = 5;

#[derive(Clone, Copy)]
pub struct Profiles {
    entries: [Option<WifiProfile>; MAX_PROFILES],
}

impl Profiles {
    pub const fn new() -> Self {
        Self { entries: [None; MAX_PROFILES] }
    }

    pub fn iter(&self) -> impl Iterator<Item = &WifiProfile> {
        self.entries.iter().flatten()
    }

    pub fn upsert(&mut self, profile: WifiProfile) -> Result<(), StorageError> {
        let n = usize::from(profile.ssid_len);
        let p = usize::from(profile.password_len);
        if n == 0 || n > 32 || p > 63 || (p != 0 && p < 8) {
            return Err(StorageError::Invalid);
        }
        let index = self.entries.iter().position(|entry| {
            entry.as_ref().is_some_and(|old| old.ssid_len == profile.ssid_len
                && old.ssid[..n] == profile.ssid[..n])
        }).or_else(|| self.entries.iter().position(Option::is_none))
          .ok_or(StorageError::Exhausted)?;
        let mut profile = profile;
        profile.ssid[n..].fill(0);
        profile.password[p..].fill(0);
        self.entries[index] = Some(profile);
        Ok(())
    }

    pub fn remove(&mut self, ssid: &[u8]) -> bool {
        if ssid.is_empty() || ssid.len() > 32 { return false; }
        if let Some(index) = self.entries.iter().position(|entry| {
            entry.as_ref().is_some_and(|p| usize::from(p.ssid_len) == ssid.len()
                && &p.ssid[..ssid.len()] == ssid)
        }) {
            self.entries[index] = None;
            true
        } else { false }
    }
}

/// Body format: SSID, LF, password for upsert; SSID alone for removal.
/// No credentials are included in the request URL or returned in errors.
pub fn apply_web_change(profiles: &mut Profiles, body: &str, remove: bool) -> Result<(), StorageError> {
    let (ssid, password) = if remove { (body, "") } else {
        body.split_once('\n').ok_or(StorageError::Invalid)?
    };
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(char::is_control) {
        return Err(StorageError::Invalid);
    }
    if remove {
        return if profiles.remove(ssid.as_bytes()) { Ok(()) } else { Err(StorageError::Invalid) };
    }
    if !(8..=63).contains(&password.len()) || !password.bytes().all(|b| (32..=126).contains(&b)) {
        return Err(StorageError::Invalid);
    }
    let mut p = WifiProfile { ssid: [0;32], ssid_len: ssid.len() as u8,
        password: [0;63], password_len: password.len() as u8 };
    p.ssid[..ssid.len()].copy_from_slice(ssid.as_bytes());
    p.password[..password.len()].copy_from_slice(password.as_bytes());
    profiles.upsert(p)
}

impl Default for Profiles {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile(id: u8) -> WifiProfile {
        let mut ssid = [0; 32];
        ssid[0] = id;
        WifiProfile { ssid, ssid_len: 1, password: [0; 63], password_len: 0 }
    }
    #[test]
    fn web_change() {
        let mut p = Profiles::new();
        assert!(apply_web_change(&mut p, "自宅\npassword123", false).is_ok());
        assert_eq!(p.iter().count(), 1);
        assert!(apply_web_change(&mut p, "自宅\nshort", false).is_err());
        assert!(apply_web_change(&mut p, "自宅\npassword456", false).is_ok());
        assert_eq!(p.iter().count(), 1);
        assert!(apply_web_change(&mut p, "自宅", true).is_ok());
        assert_eq!(p.iter().count(), 0);
    }
    #[test]
    fn bounded_registry() {
        let mut profiles = Profiles::new();
        for id in 1..=5 { profiles.upsert(profile(id)).unwrap(); }
        assert_eq!(profiles.upsert(profile(6)), Err(StorageError::Exhausted));
        profiles.upsert(profile(1)).unwrap();
        assert_eq!(profiles.iter().count(), 5);
        assert!(profiles.remove(&[2]));
        profiles.upsert(profile(6)).unwrap();
        assert_eq!(profiles.iter().count(), 5);
    }
}
