#[derive(Default, Debug)]
pub struct OfflinePolicy { age: u32, absent: u8, entered: bool }
#[derive(Default)]
pub struct Observation { pub enabled: bool, pub usb: bool, pub wifi: bool, pub setup: bool, pub busy: bool }
impl OfflinePolicy {
    /// Call once per second. Returns a request to enter, never to enable cloud AI.
    pub fn observe(&mut self, o: Observation) -> bool {
        self.age = self.age.saturating_add(1);
        if !o.enabled || o.usb || o.wifi {
            self.absent = 0; self.entered = false; return false;
        }
        if self.age < 30 || o.setup { self.absent = 0; return false; }
        self.absent = self.absent.saturating_add(1).min(10);
        self.absent >= 10 && !self.entered && !o.busy
    }
    pub fn entered_offline(&mut self) { self.entered = true; }
}
