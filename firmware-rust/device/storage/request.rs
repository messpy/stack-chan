//! Single pending request. Network owner consumes only after radio shutdown.
use core::cell::RefCell;
use critical_section::Mutex;
use stackchan_super_core::storage::{multi::Settings, StorageError};
#[derive(Clone,Copy,PartialEq,Eq)]
pub enum Status { Idle, Pending, Saving, Saved, Failed }
struct Mailbox { pending:Option<Settings>, current:Option<Settings>, status:Status }
static MAILBOX:Mutex<RefCell<Mailbox>>=Mutex::new(RefCell::new(Mailbox{pending:None,current:None,status:Status::Idle}));
pub fn initialize(settings: Settings) {
    critical_section::with(|cs| MAILBOX.borrow(cs).borrow_mut().current = Some(settings));
}
pub fn stage_wifi(body: &str, remove: bool) -> Result<(), StorageError> {
    critical_section::with(|cs| {
        let mut m = MAILBOX.borrow(cs).borrow_mut();
        if matches!(m.status, Status::Pending | Status::Saving) { return Err(StorageError::Exhausted); }
        let mut settings = m.current.ok_or(StorageError::Unavailable)?;
        stackchan_super_core::network::profiles::apply_web_change(&mut settings.profiles, body, remove)?;
        settings.encode()?;
        m.pending = Some(settings);
        m.status = Status::Pending;
        Ok(())
    })
}
pub fn submit(settings:Settings)->Result<(),StorageError>{
    settings.encode()?;
    critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        if matches!(m.status,Status::Pending|Status::Saving){return Err(StorageError::Exhausted);}
        m.pending=Some(settings);m.status=Status::Pending;Ok(())
    })
}
/// Discard a staged change without modifying the current settings or flash.
pub fn cancel()->Result<(),StorageError>{
    critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        if m.status==Status::Saving{return Err(StorageError::Exhausted);}
        m.pending=None;
        m.status=Status::Idle;
        Ok(())
    })
}
pub fn available()->bool{critical_section::with(|cs|MAILBOX.borrow(cs).borrow().current.is_some())}
pub fn status()->Status{critical_section::with(|cs|MAILBOX.borrow(cs).borrow().status)}
// Restricted to network owner. Call only after confirmed radio shutdown.
pub(crate) fn save_after_shutdown(store:&mut Option<super::SettingsStore>)->Result<(),StorageError>{
    let settings=critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        let s=m.pending.take().ok_or(StorageError::Unavailable)?;
        m.status=Status::Saving;Ok(s)
    })?;
    let result=match store.as_mut(){Some(s)=>s.save(settings),None=>Err(StorageError::Unavailable)};
    critical_section::with(|cs| {
        let mut m = MAILBOX.borrow(cs).borrow_mut();
        if result.is_ok() { m.current = Some(settings); m.status = Status::Saved; }
        else { m.status = Status::Failed; }
    });
    result
}
