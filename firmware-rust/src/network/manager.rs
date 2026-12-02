//! Radio-independent policy. Driver must acknowledge transitions and enforce timeouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target { Station, AccessPoint }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State { Offline, Switching(Target), Station, AccessPoint }
pub struct Manager { state: State, profiles: bool }
impl Manager {
    pub const fn new(profiles: bool) -> Self { Self { state: State::Offline, profiles } }
    pub fn state(&self) -> State { self.state }
    pub fn set_profiles(&mut self, present: bool) { self.profiles = present; }
    fn switch(&mut self, target: Target) -> Target {
        self.state = State::Switching(target); target
    }
    pub fn boot(&mut self) -> Target {
        self.switch(if self.profiles { Target::Station } else { Target::AccessPoint })
    }
    pub fn start_ap(&mut self) -> Target { self.switch(Target::AccessPoint) }
    pub fn stop_ap(&mut self) -> Option<Target> {
        if self.profiles { Some(self.switch(Target::Station)) }
        else { self.state = State::Offline; None }
    }
    pub fn complete(&mut self, target: Target, success: bool) -> Option<Target> {
        if self.state != State::Switching(target) { return None; }
        if success {
            self.state = match target { Target::Station => State::Station, Target::AccessPoint => State::AccessPoint };
            None
        } else if target == Target::Station { Some(self.switch(Target::AccessPoint)) }
        else { self.state = State::Offline; None }
    }
    pub fn disconnected(&mut self) -> Option<Target> {
        if self.state == State::Station { Some(self.boot()) } else { None }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn fallback_and_manual_ap() {
        let mut m = Manager::new(true);
        assert_eq!(m.boot(), Target::Station);
        assert_eq!(m.complete(Target::Station,false), Some(Target::AccessPoint));
        m.complete(Target::AccessPoint,true);
        assert_eq!(m.state(),State::AccessPoint);
        assert_eq!(m.stop_ap(),Some(Target::Station));
        m.complete(Target::Station,true);
        assert_eq!(m.disconnected(),Some(Target::Station));
    }
    #[test] fn no_profiles() {
        let mut m=Manager::new(false);
        assert_eq!(m.boot(),Target::AccessPoint);
        m.complete(Target::AccessPoint,true);
        assert_eq!(m.stop_ap(),None);
        assert_eq!(m.state(),State::Offline);
    }
}
