//! RAM sound selection policy. Playback and persistence are separate adapters.
use super::sound_path::SoundPath;
use crate::apps::reminder::CAPACITY;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Alarm, Timer }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source { File(SoundPath), Builtin }
#[derive(Clone, Copy)]
struct Entry { id: u32, path: SoundPath }
pub struct Selection {
    alarm: Option<SoundPath>,
    timer: Option<SoundPath>,
    entries: [Option<Entry>; CAPACITY],
}
impl Selection {
    pub const fn new() -> Self { Self { alarm: None, timer: None, entries: [None; CAPACITY] } }
    pub fn set_default(&mut self, kind: Kind, path: Option<SoundPath>) {
        match kind { Kind::Alarm => self.alarm = path, Kind::Timer => self.timer = path }
    }
    pub fn default_path(&self, kind: Kind) -> Option<SoundPath> {
        match kind { Kind::Alarm => self.alarm, Kind::Timer => self.timer }
    }
    pub fn remove(&mut self, id: u32) {
        for slot in &mut self.entries { if slot.is_some_and(|e| e.id == id) { *slot = None; } }
    }
    pub fn retain(&mut self, mut exists: impl FnMut(u32) -> bool) {
        for slot in &mut self.entries { if slot.is_some_and(|e| !exists(e.id)) { *slot = None; } }
    }
    pub fn set_alarm(&mut self, id: u32, path: SoundPath) -> Result<(), ()> {
        if let Some(slot) = self.entries.iter_mut().find(|s| s.is_some_and(|e| e.id == id)) {
            *slot = Some(Entry { id, path }); return Ok(());
        }
        let slot = self.entries.iter_mut().find(|s| s.is_none()).ok_or(())?;
        *slot = Some(Entry { id, path }); Ok(())
    }
    pub fn alarm_path(&self, id: u32) -> Option<SoundPath> {
        self.entries.iter().flatten().find(|e| e.id == id).map(|e| e.path)
    }
    pub fn references_name(&self, basename: &str) -> bool {
        self.alarm.iter().chain(&self.timer).chain(self.entries.iter().flatten().map(|entry| &entry.path))
            .any(|path| path.names(basename))
    }
    pub fn candidates(&self, kind: Kind, id: u32) -> [Option<Source>; 3] {
        let specific = if kind == Kind::Alarm { self.alarm_path(id) } else { None };
        let default = self.default_path(kind).filter(|p| Some(*p) != specific);
        [specific.map(Source::File), default.map(Source::File), Some(Source::Builtin)]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p(s: &str) -> SoundPath { SoundPath::parse(s).unwrap() }
    #[test] fn priority_and_isolation() {
        let mut s = Selection::new();
        let a = p("/sd/a.wav"); let b = p("/sd/b.wav"); let t = p("/sd/t.wav");
        s.set_default(Kind::Alarm, Some(a)); s.set_default(Kind::Timer, Some(t));
        s.set_alarm(1,b).unwrap();
        assert_eq!(s.candidates(Kind::Alarm,1), [Some(Source::File(b)),Some(Source::File(a)),Some(Source::Builtin)]);
        assert_eq!(s.candidates(Kind::Timer,1), [None,Some(Source::File(t)),Some(Source::Builtin)]);
        s.remove(1);
        assert_eq!(s.candidates(Kind::Alarm,1), [None,Some(Source::File(a)),Some(Source::Builtin)]);
    }
    #[test] fn capacity_and_cleanup() {
        let mut s = Selection::new(); let a = p("/sd/a.wav");
        for id in 0..8 { s.set_alarm(id,a).unwrap(); }
        assert!(s.set_alarm(8,a).is_err());
        s.set_alarm(0,a).unwrap(); s.retain(|id| id != 0);
        s.set_alarm(8,a).unwrap();
        s.set_default(Kind::Alarm,Some(a));
        assert_eq!(s.candidates(Kind::Alarm,8),[Some(Source::File(a)),None,Some(Source::Builtin)]);
        s.set_default(Kind::Alarm,None);
        assert_eq!(s.candidates(Kind::Alarm,99),[None,None,Some(Source::Builtin)]);
    }
}
