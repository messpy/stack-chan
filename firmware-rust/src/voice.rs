//! Deterministic offline text routing and safe command execution decisions.
//! Speech recognition, TTS, and hardware execution are separate, not implemented here.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum LocalAction {Hello,Time,Status,Stop}
pub fn offline_text(text:&str)->Option<LocalAction>{
    if text.encode_utf16().count()>120{return None}
    let mut buf=[0u8;480];let mut n=0;
    for c in text.chars(){if c.is_whitespace()||"、。！？!?".contains(c){continue}
        let len=c.len_utf8();c.encode_utf8(&mut buf[n..n+len]);n+=len;}
    match core::str::from_utf8(&buf[..n]).ok()?{
        "こんにちは"|"おはよう"|"こんばんは"|"スタックちゃん"=>Some(LocalAction::Hello),
        "今何時"|"何時"|"時間を教えて"=>Some(LocalAction::Time),
        "何ができる"|"できること"|"状態を教えて"=>Some(LocalAction::Status),
        "アラーム停止"|"アラームを止めて"|"タイマー停止"|"タイマーを止めて"=>Some(LocalAction::Stop),
        _=>None
    }
}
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
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn routing(){
        assert_eq!(offline_text("今 何時？"),Some(LocalAction::Time));
        assert_eq!(offline_text("アラームを止めないで"),None);
    }
    #[test] fn confirmation(){
        let mut c=Controller::default();
        assert_eq!(c.execute(Command::ShutdownConfirm,0,50),Decision::Ignored);
        assert_eq!(c.execute(Command::ShutdownRequest,100,50),Decision::ConfirmShutdown);
        assert_eq!(c.execute(Command::ShutdownConfirm,10101,50),Decision::Ignored);
        c.execute(Command::ShutdownRequest,20000,50);
        assert_eq!(c.execute(Command::Cancel,20001,50),Decision::Cancelled);
        assert_eq!(c.execute(Command::ShutdownConfirm,20002,50),Decision::Ignored);
        c.execute(Command::ShutdownRequest,21000,50);
        assert_eq!(c.execute(Command::ShutdownConfirm,21001,50),Decision::PowerOff);
        assert_eq!(c.execute(Command::VolumeDelta(32767),30000,90),Decision::Volume(100));
    }
}
