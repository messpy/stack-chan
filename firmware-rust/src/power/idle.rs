#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IdleStage { #[default] Awake, Drowsy, Deep }
#[derive(Default)]
pub struct IdlePolicy { ms: u32, stage: IdleStage }
impl IdlePolicy {
    pub fn stage(&self) -> IdleStage { self.stage }
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        self.ms = self.ms.saturating_add(elapsed_ms).min(1_800_000);
        let next = if self.ms >= 1_800_000 { IdleStage::Deep }
            else if self.ms >= 600_000 { IdleStage::Drowsy } else { IdleStage::Awake };
        let changed = next != self.stage;
        self.stage = next; changed
    }
    pub fn activity(&mut self) -> bool {
        let changed = self.stage != IdleStage::Awake;
        *self = Self::default(); changed
    }
}
