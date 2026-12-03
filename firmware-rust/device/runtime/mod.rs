//! Local application state and hardware adapters.
pub mod sound;
pub mod upload;
mod touch;
pub mod head;
pub mod ir;
pub mod mic;
pub use sound::audio;
pub use touch::input;
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::{Duration,Instant,Timer};
use stackchan_super_core::{Error,apps::{timer::controller::Phase,alarm::Phase as AlarmPhase,reminder::{Scheduler,Kind,Tone,Sounds,Row,CAPACITY}}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum SoundState{Unavailable,Idle,Queued,Playing,Done,Failed}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Sound{Test,Reminder(u32,Kind,Tone,[Option<crate::sound_selection::Source>;3])}
struct State{jobs:Scheduler,sounds:Sounds,files:crate::sound_selection::Selection,selected:Option<u32>,clock_parts:stackchan_super_core::system::rtc::Parts,clock_field:u8,clock_result:u8,draft:stackchan_super_core::ui::local_apps::Draft,speaker:bool,touch:bool,volume:u8,pending:Option<Sound>,playing_reminder:Option<(u32,Kind)>,sound:SoundState}
static STATE:Mutex<RefCell<State>>=Mutex::new(RefCell::new(State{jobs:Scheduler::new(),sounds:Sounds::new(),files:crate::sound_selection::Selection::new(),selected:None,clock_parts:stackchan_super_core::system::rtc::Parts::initial(),clock_field:0,clock_result:0,draft:stackchan_super_core::ui::local_apps::Draft::new(),speaker:false,touch:false,volume:30,pending:None,playing_reminder:None,sound:SoundState::Unavailable}));
fn now()->u64{Instant::now().as_millis()}
pub fn init(speaker:bool,touch:bool){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.speaker=speaker;s.touch=touch;s.sound=if speaker{SoundState::Idle}else{SoundState::Unavailable};});}
pub fn start_timer(seconds:u32)->Result<(),Error>{if crate::storage::request::commit_requested(){return Err(Error::Busy);}critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();let id=s.jobs.timer(now(),seconds)?;s.selected=Some(id);Ok(())})}
pub fn start_alarm(hour:u8,minute:u8,daily:bool)->Result<(),Error>{
    start_alarm_with_file(hour, minute, daily, None).map(|_| ())
}
pub fn start_alarm_with_file(hour: u8, minute: u8, daily: bool,
    path: Option<crate::sound_path::SoundPath>) -> Result<u32, Error>
{
    if crate::storage::request::commit_requested() { return Err(Error::Busy); }
    let epoch = epoch_ms().ok_or(Error::InvalidInput)?;
    critical_section::with(|cs| {
        let mut s = STATE.borrow(cs).borrow_mut();
        let id = s.jobs.alarm(epoch, hour, minute, daily)?;
        if let Some(path) = path {
            if s.files.set_alarm(id, path).is_err() {
                s.jobs.cancel(id);
                return Err(Error::Busy);
            }
        }
        s.selected = Some(id);
        Ok(id)
    })
}
fn clear_pending(s:&mut State){if matches!(s.pending,Some(Sound::Reminder(..))){s.pending=None;s.sound=SoundState::Idle;}}
pub fn stop_timer(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.jobs.cancel_kind(Kind::Timer);if s.playing_reminder.is_some_and(|(_,k)|k==Kind::Timer){s.playing_reminder=None;}if matches!(s.pending,Some(Sound::Reminder(_,Kind::Timer,..))){clear_pending(&mut s);}});}
pub fn cancel_alarms(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.jobs.cancel_kind(Kind::Alarm);if s.playing_reminder.is_some_and(|(_,k)|k==Kind::Alarm){s.playing_reminder=None;}s.files.retain(|_|false);if matches!(s.pending,Some(Sound::Reminder(_,Kind::Alarm,..))){clear_pending(&mut s);}});}
pub fn stop_ringing(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.jobs.stop_ringing();s.playing_reminder=None;clear_pending(&mut s);});}
fn toggle_timer(){use crate::api::{self,Command};let cmd=if matches!(status().phase,Phase::Running|Phase::Ringing){Command::TimerStop}else{Command::TimerStart(180)};let _=api::execute(cmd);}
pub fn reminder_rows()->[Option<Row>;CAPACITY]{critical_section::with(|cs|STATE.borrow(cs).borrow().jobs.rows(now()))}
pub fn cancel_reminder(id:u32)->Result<(),Error>{critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();let playing=s.playing_reminder.is_some_and(|(active,_)|active==id);if !s.jobs.cancel(id)&&!playing{return Err(Error::InvalidInput);}if playing{s.playing_reminder=None;}s.files.remove(id);if matches!(s.pending,Some(Sound::Reminder(active,..)) if active==id){clear_pending(&mut s);}Ok(())})}
pub fn references_sound_name(name: &str) -> bool {
    critical_section::with(|cs| STATE.borrow(cs).borrow().files.references_name(name))
}
pub fn save_safe()->bool{
    let local=critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();s.jobs.first(Kind::Timer,now()).is_none()&&!s.jobs.ringing()&&s.pending.is_none()&&s.sound!=SoundState::Playing});
    local&&!upload::active()&&!jobs::busy()&&!camera::busy()&&!matches!(sound::clip_status().0,sound::ClipState::Queued|sound::ClipState::Playing|sound::ClipState::Uploading)
    &&!matches!(head::status().0,head::State::Queued|head::State::Commanded)
    &&!matches!(ir::status().0,ir::State::Learning|ir::State::Sending)
    &&!matches!(mic::status().0,mic::State::Queued|mic::State::Recording)
}
pub fn restore_volume(v:u8){critical_section::with(|cs|STATE.borrow(cs).borrow_mut().volume=v.min(100));}
pub fn snapshot_reminders(settings: &mut stackchan_super_core::storage::multi::Settings) {
    critical_section::with(|cs| {
        let state = STATE.borrow(cs).borrow();
        settings.volume = state.volume;
        settings.sounds = state.sounds;
        settings.files.alarm = state.files.default_path(file_kind(Kind::Alarm));
        settings.files.timer = state.files.default_path(file_kind(Kind::Timer));
        for (i, row) in state.jobs.saved_alarm_rows().into_iter().enumerate() {
            settings.alarms[i] = row.map(|(_, alarm)| alarm);
            settings.files.reservations[i] = row.and_then(|(id, _)| state.files.alarm_path(id));
        }
    });
}
pub fn restore_alarms(settings: &stackchan_super_core::storage::multi::Settings) {
    let epoch = epoch_ms();
    critical_section::with(|cs| {
        let mut state = STATE.borrow(cs).borrow_mut();
        state.files.set_default(file_kind(Kind::Alarm), settings.files.alarm);
        state.files.set_default(file_kind(Kind::Timer), settings.files.timer);
        for (id, path) in state.jobs.restore_alarms(settings.alarms, epoch)
            .into_iter().zip(settings.files.reservations)
        {
            if let (Some(id), Some(path)) = (id, path) {
                let _ = state.files.set_alarm(id, path);
            }
        }
    });
}
pub fn restore_sounds(sounds:Sounds){critical_section::with(|cs|STATE.borrow(cs).borrow_mut().sounds=sounds);}
pub fn reminder_sounds()->Sounds{critical_section::with(|cs|STATE.borrow(cs).borrow().sounds)}
pub fn set_reminder_sound(kind:Option<Kind>,tone:Tone){critical_section::with(|cs|STATE.borrow(cs).borrow_mut().sounds.select(kind,tone));}
fn select_relative(s:&mut State,forward:bool){let rows=s.jobs.rows(now());let old=s.selected;
    let next=if forward{rows.iter().flatten().filter(|r|old.map_or(true,|id|r.id>id)).map(|r|r.id).min()}else{rows.iter().flatten().filter(|r|old.map_or(true,|id|r.id<id)).map(|r|r.id).max()};
    s.selected=next.or_else(||if forward{rows.iter().flatten().map(|r|r.id).min()}else{rows.iter().flatten().map(|r|r.id).max()});
}
pub fn open_reservations(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();select_relative(&mut s,true);});}
pub fn set_volume(v:u8)->Result<(),Error>{
    if v>100{return Err(Error::InvalidInput)}
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if !s.speaker{return Err(Error::Unsupported)}s.volume=v;Ok(())})
}
pub fn request_sound()->Result<(),Error>{if crate::storage::request::commit_requested(){return Err(Error::Busy);}critical_section::with(|cs|{
    let mut s=STATE.borrow(cs).borrow_mut();
    if !s.speaker{return Err(Error::Unsupported)}
    if s.pending.is_some()||s.sound==SoundState::Playing||s.jobs.ringing(){return Err(Error::Busy)}
    s.pending=Some(Sound::Test);s.sound=SoundState::Queued;Ok(())
})}
fn take_sound()->Option<(Sound,u8)>{critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();let request=s.pending.take()?;if let Sound::Reminder(id,kind,..)=request{s.playing_reminder=Some((id,kind));}s.sound=SoundState::Playing;Some((request,s.volume))})}
fn sound_done(ok:bool){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.playing_reminder=None;s.sound=if ok{SoundState::Done}else{SoundState::Failed};});}
fn epoch_ms()->Option<i64>{
    let (epoch,_)=wall_clock::now()?;
    i64::try_from(epoch).ok()?.checked_mul(1000)
}
pub fn local_view()->stackchan_super_core::ui::local_apps::View{
    use stackchan_super_core::ui::local_apps::View;
    let epoch=epoch_ms();
    let ring_clock=epoch.and_then(|e|stackchan_super_core::system::clock::japanese_clock(e).ok());
    let clock_ready=epoch.is_some_and(|x|(1_700_000_000_000..4_102_444_800_000).contains(&x));
    let rtc_state=wall_clock::rtc_state();
    let (ir_state,ir_count)=ir::status();
    let (head_state,_)=head::status();
    let appearance=crate::api::appearance();
    let storage_state=if !crate::storage::request::available(){0}else{match crate::storage::request::status(){crate::storage::request::Status::Idle=>1,crate::storage::request::Status::Pending=>2,crate::storage::request::Status::Saving=>3,crate::storage::request::Status::Saved=>4,crate::storage::request::Status::Failed=>5}};
    critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();let t=s.jobs.first(Kind::Timer,now());let a=s.jobs.first(Kind::Alarm,now());let selected=s.jobs.rows(now()).into_iter().flatten().find(|r|Some(r.id)==s.selected);View{
        clock_parts:s.clock_parts,clock_field:s.clock_field,clock_result:s.clock_result,rtc_state,ir_state:ir_state as u8,ir_count,head_state:head_state as u8,draft:s.draft,phase:t.map_or(Phase::Idle,|r|if r.ringing{Phase::Ringing}else{Phase::Running}),remaining:t.map_or(0,|r|r.remaining),alarm:a.map_or(AlarmPhase::Idle,|r|if r.ringing{AlarmPhase::Ringing}else{AlarmPhase::Armed}),
        armed_hour:a.map_or(7,|r|r.hour),armed_minute:a.map_or(0,|r|r.minute),armed_daily:a.is_some_and(|r|r.daily),selected,count:s.jobs.count() as u8,sounds:s.sounds,
        clock_ready,ring_clock,volume:s.volume,speaker:s.speaker,storage_state,appearance
    }})
}
pub fn ringing()->bool{critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();s.playing_reminder.is_some()||s.jobs.ringing()})}
fn reminder_stopped()->bool{critical_section::with(|cs|STATE.borrow(cs).borrow().playing_reminder.is_none())}
pub fn open_clock(){
    let p=wall_clock::now().and_then(|(epoch,_)|stackchan_super_core::system::rtc::Parts::from_jst(epoch)).unwrap_or(stackchan_super_core::system::rtc::Parts::initial());
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.clock_parts=p;s.clock_field=0;s.clock_result=0;});
}
pub fn local_action(action:stackchan_super_core::ui::local_apps::Action){
    use stackchan_super_core::ui::local_apps::Action::*;
    use crate::api::{self,Command};
    if action==SaveSettings{let result=api::save_settings(false);log::info!("[storage] local_request={}",result.is_ok());return;}
    if crate::storage::request::commit_requested(){return;}
    if action==ClockSave{
        let parts=critical_section::with(|cs|STATE.borrow(cs).borrow().clock_parts);
        let epoch=parts.to_jst_epoch();
        let synced=epoch.is_some_and(|e|api::execute(Command::ClockSync(e,540)).is_ok());
        critical_section::with(|cs|STATE.borrow(cs).borrow_mut().clock_result=if synced{1}else{2});
        return;
    }
    // Translate local UI drafts into the same commands as HTTP and AI.
    // Release the state lock before dispatching to prevent nested borrows.
    let draft=critical_section::with(|cs|STATE.borrow(cs).borrow().draft);
    let command=match action{
        ToggleStatusBar=>{let mut a=api::appearance();a.status_bar=!a.status_bar;Some(Command::Appearance(a))},
        IdlePreset(n)=>{let mut a=api::appearance();(a.drowsy_seconds,a.sleep_seconds)=match n{0=>(60,300),1=>(300,900),2=>(600,1800),_ =>(0,0)};Some(Command::Appearance(a))},
        TimerStart=>Some(Command::TimerStart(u32::from(draft.seconds))),
        TimerCancel=>Some(Command::TimerStop),
        AlarmArm=>Some(Command::AlarmAdd(draft.hour,draft.minute,draft.daily)),
        AlarmCancel=>Some(Command::AlarmCancelAll),
        AlarmStop|StopRinging=>Some(Command::StopRinging),
        ReminderTone(k,t)=>Some(Command::ReminderTone(k,t)),
        Volume(v)=>Some(Command::Volume(v)),
        IrSend=>Some(Command::IrSend),
        Head(d)=>Some(Command::Head(d)),
        ReservationCancel=>critical_section::with(|cs|STATE.borrow(cs).borrow().selected).map(Command::ReminderCancel),
        _=>None,
    };
    if let Some(command)=command{
        let ok=api::execute(command).is_ok();
        if ok&&matches!(command,Command::Volume(_)){let _=api::execute(Command::TestSound);}
        if ok&&matches!(command,Command::ReminderCancel(_)){
            critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.selected=None;select_relative(&mut s,true);});
        }
        return;
    }
    critical_section::with(|cs|{
        let mut s=STATE.borrow(cs).borrow_mut();
        match action{
            TimerPreset(n)=>s.draft.seconds=n.clamp(10,7200),
            TimerAdjust(n)=>s.draft.seconds=(i32::from(s.draft.seconds)+i32::from(n)).clamp(10,7200) as u16,
            TimerStart|TimerCancel=>{},
            AlarmHour(n)=>s.draft.hour=(i16::from(s.draft.hour)+i16::from(n)).rem_euclid(24) as u8,
            AlarmMinute(n)=>s.draft.minute=(i16::from(s.draft.minute)+i16::from(n)).rem_euclid(60) as u8,
            AlarmRepeat=>s.draft.daily=!s.draft.daily,
            AlarmArm|AlarmCancel|AlarmStop|StopRinging=>{},
            ReservationNext=>select_relative(&mut s,true),
            ReservationPrev=>select_relative(&mut s,false),
            ReservationCancel|ReminderTone(_,_)=>{},
            ClockAdjust(n)=>{let field=s.clock_field;s.clock_parts.adjust(field,n);s.clock_result=0;},
            ClockNext=>{s.clock_field=(s.clock_field+1)%5;s.clock_result=0;},
            ClockSave|SaveSettings|IrSend|Head(_)=>{},
            Volume(_)|ToggleStatusBar|IdlePreset(_)=>{},
        }
    });
}
pub struct Status{pub phase:Phase,pub remaining:u32,pub speaker:bool,pub touch:bool,pub volume:u8,pub sound:SoundState}
pub fn status()->Status{critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();let t=s.jobs.first(Kind::Timer,now());Status{phase:t.map_or(Phase::Idle,|r|if r.ringing{Phase::Ringing}else{Phase::Running}),remaining:t.map_or(0,|r|r.remaining),speaker:s.speaker,touch:s.touch,volume:s.volume,sound:s.sound}})}
#[embassy_executor::task]
pub async fn clock(){
    let mut previous=Phase::Idle;
    loop{
        let epoch=epoch_ms();
        let phase=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
            if let Some(row)=s.jobs.tick_row(epoch,now()){if s.speaker&&s.pending.is_none()&&s.sound!=SoundState::Playing{let tone=s.sounds.get(row.kind);let sources=s.files.candidates(file_kind(row.kind),row.id);s.pending=Some(Sound::Reminder(row.id,row.kind,tone,sources));s.sound=SoundState::Queued;}}
            let rows=s.jobs.rows(now());s.files.retain(|id|rows.iter().flatten().any(|r|r.id==id&&r.kind==Kind::Alarm));
            s.jobs.first(Kind::Timer,now()).map_or(Phase::Idle,|r|if r.ringing{Phase::Ringing}else{Phase::Running})});
        if phase!=previous{log::info!("[timer] state={:?}",phase);previous=phase;}
        mic::watchdog();
        Timer::after(Duration::from_millis(50)).await;
    }
}

pub mod wall_clock;

pub mod camera;

pub mod jobs;

fn file_kind(kind:Kind)->crate::sound_selection::Kind{match kind{Kind::Alarm=>crate::sound_selection::Kind::Alarm,Kind::Timer=>crate::sound_selection::Kind::Timer}}
pub fn set_default_file(kind:Kind,path:Option<crate::sound_path::SoundPath>)->Result<(),Error>{
    if crate::storage::request::commit_requested(){return Err(Error::Busy);}
    critical_section::with(|cs|STATE.borrow(cs).borrow_mut().files.set_default(file_kind(kind),path));Ok(())
}
pub fn default_file(kind: Kind) -> Option<crate::sound_path::SoundPath> {
    critical_section::with(|cs| STATE.borrow(cs).borrow().files.default_path(file_kind(kind)))
}
pub fn alarm_file(id: u32) -> Option<crate::sound_path::SoundPath> {
    critical_section::with(|cs| STATE.borrow(cs).borrow().files.alarm_path(id))
}
