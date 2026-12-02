//! Offline, SD-backed alarm configuration. One explicitly configured alarm.
//! No write to SD or flash. Once alarms use absolute epoch, daily uses JST.
use crate::{Error,system::clock::{japanese_clock,next_daily_due}};
pub const MAX_PATH:usize=240;
pub const MAX_NAME:usize=120;
pub const MAX_SECONDS:u32=900;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Schedule{Once(i64),Daily(u8,u8)}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Name{bytes:[u8;MAX_NAME],len:u8}
impl Name{
    pub fn new(s:&str)->Result<Self,Error>{
        if s.is_empty()||s.len()>MAX_NAME||s.chars().any(|c|c.is_control()||c=='/'||c=='\\'){return Err(Error::InvalidInput)}
        let mut bytes=[0;MAX_NAME];bytes[..s.len()].copy_from_slice(s.as_bytes());Ok(Self{bytes,len:s.len() as u8})
    }
    pub fn as_str(&self)->&str{core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Config{pub schedule:Schedule,path:[u8;MAX_PATH],len:u8,pub name:Name}
impl Config{
    pub fn parse(bytes:&[u8])->Result<Self,Error>{
        if bytes.is_empty()||bytes.len()>512{return Err(Error::InvalidInput)}
        let text=core::str::from_utf8(bytes).map_err(|_|Error::InvalidInput)?;
        let mut lines=text.lines();
        let rule=lines.next().ok_or(Error::InvalidInput)?;
        let path=lines.next().ok_or(Error::InvalidInput)?;
        if lines.any(|s|!s.is_empty())||!path.starts_with('/')||path.len()>MAX_PATH
            ||path[1..].split('/').any(|s|s.is_empty()||s=="."||s==".."||s.chars().any(|c|c.is_control()||c=='\\'))
            ||!path.get(path.len().saturating_sub(4)..).is_some_and(|s|s.eq_ignore_ascii_case(".wav")){return Err(Error::InvalidInput)}
        let schedule=if let Some(s)=rule.strip_prefix("once "){
            let secs=s.parse::<i64>().map_err(|_|Error::InvalidInput)?;
            if !(1_700_000_000..4_102_444_800).contains(&secs)||secs%60!=0{return Err(Error::InvalidInput)}
            Schedule::Once(secs*1000)
        }else if let Some(s)=rule.strip_prefix("daily "){
            let (h,m)=s.split_once(':').ok_or(Error::InvalidInput)?;
            if h.len()!=2||m.len()!=2||!h.bytes().chain(m.bytes()).all(|b|b.is_ascii_digit()){return Err(Error::InvalidInput)}
            let h=h.parse::<u8>().map_err(|_|Error::InvalidInput)?;let m=m.parse::<u8>().map_err(|_|Error::InvalidInput)?;
            if h>=24||m>=60{return Err(Error::InvalidInput)}Schedule::Daily(h,m)
        }else{return Err(Error::InvalidInput)};
        let name=Name::new(path.rsplit('/').next().ok_or(Error::InvalidInput)?)?;
        let mut buf=[0;MAX_PATH];buf[..path.len()].copy_from_slice(path.as_bytes());
        Ok(Self{schedule,path:buf,len:path.len() as u8,name})
    }
    pub fn encode(&self,out:&mut [u8;300])->Result<usize,Error>{
        use core::fmt::Write;
        struct Writer<'a>{out:&'a mut[u8],n:usize}
        impl Write for Writer<'_>{fn write_str(&mut self,s:&str)->core::fmt::Result{let end=self.n+s.len();if end>self.out.len(){return Err(core::fmt::Error)}self.out[self.n..end].copy_from_slice(s.as_bytes());self.n=end;Ok(())}}
        let mut w=Writer{out,n:0};
        match self.schedule{Schedule::Once(d)=>write!(w,"once {}\n",d/1000),Schedule::Daily(h,m)=>write!(w,"daily {:02}:{:02}\n",h,m)}.map_err(|_|Error::InvalidInput)?;
        write!(w,"{}\n",self.path()).map_err(|_|Error::InvalidInput)?;Ok(w.n)
    }
    pub fn path(&self)->&str{core::str::from_utf8(&self.path[..self.len as usize]).unwrap_or("")}
    pub fn clock(&self)->(u8,u8){match self.schedule{Schedule::Once(d)=>japanese_clock(d).unwrap_or((0,0)),Schedule::Daily(h,m)=>(h,m)}}
}
/// Flash setting overrides the optional legacy SD manifest only if explicitly set.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Setting{Manifest,Disabled,Configured(Config)}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Planner{schedule:Schedule,due:Option<i64>,initialized:bool}
impl Planner{
    pub const fn new(schedule:Schedule)->Self{Self{schedule,due:None,initialized:false}}
    pub fn due(&self)->Option<i64>{self.due}
    /// Return true only once for an occurrence; never ring an old alarm.
    pub fn tick(&mut self,epoch:Option<i64>)->bool{
        let Some(now)=epoch.filter(|n|(1_700_000_000_000..4_102_444_800_000).contains(n))else{return false};
        if !self.initialized{
            self.initialized=true;
            self.due=match self.schedule{Schedule::Once(d)=>if d>now{Some(d)}else{None},Schedule::Daily(h,m)=>next_daily_due(now,h,m).ok()};
        }
        let Some(due)=self.due else{return false};
        if now<due{return false}
        self.due=match self.schedule{Schedule::Once(_)=>None,Schedule::Daily(h,m)=>next_daily_due(now,h,m).ok()};
        now.saturating_sub(due)<60_000
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn exact_config_and_basename(){
        let c=Config::parse("daily 07:10\r\n/music/スーパーにして.wav\r\n".as_bytes()).unwrap();
        assert_eq!(c.clock(),(7,10));assert_eq!(c.name.as_str(),"スーパーにして.wav");
        assert_eq!(c.path(),"/music/スーパーにして.wav");
        for s in ["daily 25:10\n/a.wav","daily 7:10\n/a.wav","daily 07:10\n/../a.wav","daily 07:10\n/a.mp3","daily 07:10\n/a.wav\nb","daily 07:10\n/a\\b.wav"]{assert!(Config::parse(s.as_bytes()).is_err())}
    }
    #[test]fn once_never_rearms_and_daily_repeats(){
        let now=1_800_000_000_000;let due=next_daily_due(now,7,10).unwrap();
        let mut p=Planner::new(Schedule::Once(due));assert!(!p.tick(None));assert!(!p.tick(Some(due-1)));
        assert!(p.tick(Some(due)));assert!(!p.tick(Some(due+10)));assert_eq!(p.due(),None);
        let mut stale=Planner::new(Schedule::Once(due));assert!(!stale.tick(Some(due+1)));assert!(!stale.tick(Some(due+60_000)));
        let mut daily=Planner::new(Schedule::Daily(7,10));assert!(!daily.tick(Some(due-1)));assert!(daily.tick(Some(due)));assert!(daily.tick(Some(due+86_400_000)));
    }
}
