//! Single pending request. Network owner consumes only after radio shutdown.
use core::cell::RefCell;
use critical_section::Mutex;
use stackchan_super_core::storage::{multi::Settings, StorageError};
#[derive(Clone,Copy,PartialEq,Eq)]
pub enum Status { Idle, Pending, Saving, Saved, Failed }
struct Mailbox { pending:Option<Settings>, status:Status }
static MAILBOX:Mutex<RefCell<Mailbox>>=Mutex::new(RefCell::new(Mailbox{pending:None,status:Status::Idle}));
pub fn submit(settings:Settings)->Result<(),StorageError>{
    settings.encode()?;
    critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        if matches!(m.status,Status::Pending|Status::Saving){return Err(StorageError::Exhausted);}
        m.pending=Some(settings);m.status=Status::Pending;Ok(())
    })
}
pub fn status()->Status{critical_section::with(|cs|MAILBOX.borrow(cs).borrow().status)}
// Restricted to network owner. Call only after confirmed radio shutdown.
pub(crate) fn save_after_shutdown(store:&mut Option<super::SettingsStore>)->Result<(),StorageError>{
    let settings=critical_section::with(|cs|{
        let mut m=MAILBOX.borrow(cs).borrow_mut();
        let s=m.pending.take().ok_or(StorageError::Unavailable)?;
        m.status=Status::Saving;Ok(s)
    })?;
    let result=match store.as_mut(){Some(s)=>s.save(settings),None=>Err(StorageError::Unavailable)};
    critical_section::with(|cs|MAILBOX.borrow(cs).borrow_mut().status=if result.is_ok(){Status::Saved}else{Status::Failed});
    result
}
