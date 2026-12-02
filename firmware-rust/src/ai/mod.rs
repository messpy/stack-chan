//! AI conversation and scheduling. Only schedule policy is implemented.
pub mod schedule;
use crate::Error;

pub trait Conversation {
    /// Returns the number of UTF-8 bytes written to reply, or an explicit error.
    fn respond(&mut self, prompt: &str, reply: &mut [u8]) -> Result<usize, Error>;
}

pub const MAX_PROMPT_BYTES:usize=192;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Intent { Hello, Time, Status, Stop, Unknown }
/// Explicit offline fallback; never pretend to be a generative model.
pub fn local_intent(text:&str)->Result<Intent,Error>{
    if text.is_empty()||text.len()>MAX_PROMPT_BYTES||text.trim().is_empty()||text.chars().any(char::is_control){return Err(Error::InvalidInput);}
    use crate::voice::{offline_text,LocalAction};
    Ok(match offline_text(text){
        Some(LocalAction::Hello)=>Intent::Hello,
        Some(LocalAction::Time)=>Intent::Time,
        Some(LocalAction::Status)=>Intent::Status,
        Some(LocalAction::Stop)=>Intent::Stop,
        None=>Intent::Unknown,
    })
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Provider { Offline, XiaoZhi, Gemini, Ollama }
impl Provider {
    pub fn available(self)->bool{self==Self::Offline}
    pub fn parse(s:&str)->Option<Self>{match s{"offline"=>Some(Self::Offline),"xiaozhi"=>Some(Self::XiaoZhi),"gemini"=>Some(Self::Gemini),"ollama"=>Some(Self::Ollama),_=>None}}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn offline_intents_and_unknown(){
        assert_eq!(local_intent("こんにちは！"),Ok(Intent::Hello));
        assert_eq!(local_intent("今何時？"),Ok(Intent::Time));
        assert_eq!(local_intent("タイマーを止めて"),Ok(Intent::Stop));
        assert_eq!(local_intent("今日のニュース"),Ok(Intent::Unknown));
        assert!(local_intent(" ").is_err());assert!(local_intent("hello\nworld").is_err());
    }
    #[test]fn cloud_backends_not_advertised(){
        assert!(Provider::Offline.available());
        for p in [Provider::XiaoZhi,Provider::Gemini,Provider::Ollama]{assert!(!p.available());}
        assert_eq!(Provider::parse("gemini"),Some(Provider::Gemini));
        assert_eq!(Provider::parse("other"),None);
    }
}
