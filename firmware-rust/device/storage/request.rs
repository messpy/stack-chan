//! Single owner settings transaction; radio must be inactive at commit.
use core::cell::RefCell;
use critical_section::Mutex;
use stackchan_super_core::storage::{multi::Settings, StorageError};
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum Status { Idle, Pending, Saving, Saved, Failed }
struct Mailbox { pending:Option<Settings>, current:Option<Settings>, status:Status, commit:bool,ready_at:u64 }
static MAILBOX:Mutex<RefCell<Mailbox>>=Mutex::new(RefCell::new(Mailbox{pending:None,current:None,status:Status::Idle,commit:false,ready_at:0}));
pub fn initialize(settings: Settings) {
    critical_section::with(|cs| MAILBOX.borrow(cs).borrow_mut().current = Some(settings));
}
pub fn stage_wifi(body: &str, remove: bool) -> Result<(), StorageError> {
    if !remove{
        let (ssid,password)=body.split_once('\n').ok_or(StorageError::Invalid)?;
        if ssid==crate::network::config::AP_SSID||password==crate::network::config::AP_PASSWORD{return Err(StorageError::Invalid);}
    }
    critical_section::with(|cs| {
        let mut m = MAILBOX.borrow(cs).borrow_mut();
        if m.commit||matches!(m.status, Status::Pending | Status::Saving) { return Err(StorageError::Exhausted); }
        let mut settings = m.current.ok_or(StorageError::Unavailable)?;
        stackchan_super_core::network::profiles::apply_web_change(&mut settings.profiles, body, remove)?;
        settings.wifi_configured=true;
        settings.encode()?;
        m.pending = Some(settings);
        m.status = Status::Pending;
        Ok(())
    })
}
/// Explicit save, including a snapshot of the local application settings.
/// Wi-Fi credentials require the separate browser plaintext-at-rest consent.
pub fn request_commit(allow_wifi:bool)->Result<(),StorageError>{
    if !crate::runtime::save_safe(){return Err(StorageError::Exhausted);}
    let (volume,sounds,alarms)=crate::runtime::settings_snapshot();
    critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        if m.commit||m.status==Status::Saving{return Err(StorageError::Exhausted);}
        if m.pending.is_some()&&!allow_wifi{return Err(StorageError::Exhausted);}
        let mut s=m.pending.or(m.current).ok_or(StorageError::Unavailable)?;
        s.volume=volume;s.sounds=sounds;s.alarms=alarms;s.appearance=crate::face::appearance();
        s.encode()?;
        m.pending=Some(s);m.commit=true;m.ready_at=embassy_time::Instant::now().as_millis().saturating_add(800);m.status=Status::Saving;Ok(())
    })
}
/// Atomic settings-only change; no SD writes or Wi-Fi changes. Explicit
/// commit request (radio shutdown + readback + reboot), not an armed alarm yet.
pub fn save_sd_alarm(setting:stackchan_super_core::apps::reminder::sd_alarm::Setting)->Result<(),StorageError>{
    if !crate::runtime::save_safe(){return Err(StorageError::Exhausted)}
    use stackchan_super_core::apps::reminder::sd_alarm::{Setting,Schedule};
    if let Setting::Configured(c)=setting{
        if !crate::runtime::status().speaker||crate::storage::sd::find_media(c.path()).is_none(){return Err(StorageError::Invalid)}
        let (epoch,_)=crate::runtime::wall_clock::now().ok_or(StorageError::Invalid)?;
        if crate::runtime::wall_clock::rtc_state()!=2{return Err(StorageError::Unavailable)}
        let now=(epoch as i64)*1000;
        let due=match c.schedule{Schedule::Once(d)=>d,Schedule::Daily(h,m)=>stackchan_super_core::system::clock::next_daily_due(now,h,m).map_err(|_|StorageError::Invalid)?};
        if due-now<60_000{return Err(StorageError::Invalid)}
    }
    let (volume,sounds,alarms)=crate::runtime::settings_snapshot();
    critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        if m.commit||m.pending.is_some()||m.status==Status::Saving{return Err(StorageError::Exhausted)}
        let mut s=m.current.ok_or(StorageError::Unavailable)?;
        s.volume=volume;s.sounds=sounds;s.alarms=alarms;s.appearance=crate::face::appearance();s.sd_alarm=setting;s.encode()?;
        m.pending=Some(s);m.commit=true;m.ready_at=embassy_time::Instant::now().as_millis().saturating_add(800);m.status=Status::Saving;Ok(())
    })
}
/// Discard a staged change without modifying the current settings or flash.
pub fn cancel()->Result<(),StorageError>{
    critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        if m.commit||m.status==Status::Saving{return Err(StorageError::Exhausted);}
        m.pending=None;m.status=Status::Idle;Ok(())
    })
}
pub fn available()->bool{critical_section::with(|cs|MAILBOX.borrow(cs).borrow().current.is_some())}
pub fn generation()->u32{critical_section::with(|cs|MAILBOX.borrow(cs).borrow().current.map_or(0,|s|s.generation))}
pub fn status()->Status{critical_section::with(|cs|MAILBOX.borrow(cs).borrow().status)}
pub fn commit_requested()->bool{critical_section::with(|cs|MAILBOX.borrow(cs).borrow().commit)}
pub fn commit_ready()->bool{let now=embassy_time::Instant::now().as_millis();critical_section::with(|cs|{let m=MAILBOX.borrow(cs).borrow();m.commit&&now>=m.ready_at})}
pub(crate) fn disable(){critical_section::with(|cs|{let mut m=MAILBOX.borrow(cs).borrow_mut();m.current=None;m.pending=None;m.commit=false;m.status=Status::Failed;});}
pub(crate) fn fail(){critical_section::with(|cs|{let mut m=MAILBOX.borrow(cs).borrow_mut();m.pending=None;m.commit=false;m.status=Status::Failed;});}
/// Network owner only, after checked terminal shutdown or before radio init.
pub(crate) fn save_after_shutdown(store:&mut Option<super::SettingsStore>)->Result<(),StorageError>{
    let settings=critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        if !m.commit{return Err(StorageError::Unavailable);}
        let s=m.pending.take().ok_or(StorageError::Unavailable)?;
        m.status=Status::Saving;Ok(s)
    })?;
    let result=match store.as_mut(){Some(s)=>s.save(settings),None=>Err(StorageError::Unavailable)};
    critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();m.commit=false;
        if result.is_ok(){m.current=Some(settings);m.status=Status::Saved;}else{m.status=Status::Failed;}
    });
    result
}
