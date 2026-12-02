#[derive(Debug, PartialEq, Eq)]
pub struct Heap { pub internal_free: u32, pub internal_largest: u32 }
#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    Unmeasured,
    Pass,
    Blocked { free_shortfall: u32, largest_shortfall: u32 },
}
pub fn voice_memory_admission(heap: Option<Heap>, opus: bool) -> Admission {
    let Some(h) = heap else { return Admission::Unmeasured };
    let free_shortfall = ((if opus {112u32} else {80}) * 1024).saturating_sub(h.internal_free);
    let largest_shortfall = (24u32 * 1024).saturating_sub(h.internal_largest);
    if free_shortfall == 0 && largest_shortfall == 0 { Admission::Pass }
    else { Admission::Blocked { free_shortfall, largest_shortfall } }
}
