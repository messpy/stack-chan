#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Command{Cancel,ShutdownRequest,ShutdownConfirm,Volume(u8),VolumeDelta(i16),AiOff,Qr}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Decision{Ignored,Cancelled,ConfirmShutdown,PowerOff,Volume(u8),AiOff,Qr,InvalidVolume}
#[derive(Default)]
pub struct Controller{pending_until:Option<u64>}
impl Controller{
    /// Monotonic milliseconds. Returns an action, not proof it was executed.
    pub fn execute(&mut self,command:Command,now:u64,volume:u8)->Decision{
        if self.pending_until.is_some_and(|until|now>until){self.pending_until=None;}
        match command{
            Command::Cancel=>if self.pending_until.take().is_some(){Decision::Cancelled}else{Decision::Ignored},
            Command::ShutdownRequest=>match now.checked_add(10000){Some(until)=>{self.pending_until=Some(until);Decision::ConfirmShutdown},None=>Decision::Ignored},
            Command::ShutdownConfirm=>if self.pending_until.take().is_some(){Decision::PowerOff}else{Decision::Ignored},
            Command::Volume(v)=>if v<=100{Decision::Volume(v)}else{Decision::InvalidVolume},
            Command::VolumeDelta(v)=>Decision::Volume((i32::from(volume.min(100))+i32::from(v)).clamp(0,100) as u8),
            Command::AiOff=>Decision::AiOff,Command::Qr=>Decision::Qr,
        }
    }
}
