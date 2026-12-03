//! Bounded SD WAV path shared by default and per-reminder sound selection.
//! No filesystem access or playback is implied by a validated path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundPath { bytes: [u8; 96], len: u8 }
impl SoundPath {
    pub fn parse(path: &str) -> Option<Self> {
        let relative = path.strip_prefix("/sd/")?;
        if path.len() > 96 || !relative.as_bytes().get(relative.len().saturating_sub(4)..).is_some_and(|suffix| suffix.eq_ignore_ascii_case(b".wav")) { return None; }
        if relative.split('/').any(|part| part.is_empty() || part == "." || part == ".." || part.chars().any(|c| c.is_control() || "\\:\"*?<>|".contains(c))) { return None; }
        let mut bytes = [0; 96];
        bytes[..path.len()].copy_from_slice(path.as_bytes());
        Some(Self { bytes, len: path.len() as u8 })
    }
    pub fn names(&self, basename: &str) -> bool {
        self.as_str().rsplit('/').next().is_some_and(|name| name.eq_ignore_ascii_case(basename))
    }

    pub fn as_str(&self) -> &str { core::str::from_utf8(&self.bytes[..usize::from(self.len)]).expect("validated UTF-8") }
}
#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    #[test] fn valid_paths() { for p in ["/sd/music/alarm.wav", "/sd/朝.WAV"] { assert_eq!(SoundPath::parse(p).unwrap().as_str(), p); } }
    #[test] fn invalid_paths() { for p in ["/etc/alarm.wav", "/sd/../a.wav", "/sd//a.wav", "/sd/a.mp3", "/sd/a\\b.wav", "/sd/a\n.wav"] { assert!(SoundPath::parse(p).is_none(), "{}", p); } }
    #[test] fn length_bound() { let p = std::format!("/sd/{}.wav", "a".repeat(89)); assert!(SoundPath::parse(&p).is_none()); }
}
