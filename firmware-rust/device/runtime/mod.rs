//! Local application state and hardware adapters.
mod sound;
mod touch;
pub mod head;
pub mod ir;
pub mod mic;
pub use sound::audio;
pub use touch::input;
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::{Duration,Instant,Timer};
use stackchan_super_core::{Error,apps::timer::controller::{Controller,Phase}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum SoundState{Unavailable,Idle,Queued,Playing,Done,Failed}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Sound{Test,Alarm,WallAlarm}
struct State{timer:Controller,clock_parts:stackchan_super_core::system::rtc::Parts,clock_field:u8,clock_result:u8,alarm:stackchan_super_core::apps::alarm::Alarm,draft:stackchan_super_core::ui::local_apps::Draft,speaker:bool,touch:bool,volume:u8,pending:Option<Sound>,sound:SoundState}
static STATE:Mutex<RefCell<State>>=Mutex::new(RefCell::new(State{timer:Controller::new(),clock_parts:stackchan_super_core::system::rtc::Parts::initial(),clock_field:0,clock_result:0,alarm:stackchan_super_core::apps::alarm::Alarm::new(),draft:stackchan_super_core::ui::local_apps::Draft::new(),speaker:false,touch:false,volume:30,pending:None,sound:SoundState::Unavailable}));
fn now()->u64{Instant::now().as_millis()}
pub fn init(speaker:bool,touch:bool){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.speaker=speaker;s.touch=touch;s.sound=if speaker{SoundState::Idle}else{SoundState::Unavailable};});}
pub fn start_timer(seconds:u32)->Result<(),Error>{critical_section::with(|cs|STATE.borrow(cs).borrow_mut().timer.start(now(),seconds))}
pub fn stop_timer(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.timer.stop();if s.pending==Some(Sound::Alarm){s.pending=None;s.sound=SoundState::Idle;}});}
fn toggle_timer(){if matches!(status().phase,Phase::Running|Phase::Ringing){stop_timer()}else{let _=start_timer(180);}}
pub fn set_volume(v:u8)->Result<(),Error>{
    if v>100{return Err(Error::InvalidInput)}
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if !s.speaker{return Err(Error::Unsupported)}s.volume=v;Ok(())})
}
pub fn request_sound()->Result<(),Error>{critical_section::with(|cs|{
    let mut s=STATE.borrow(cs).borrow_mut();
    if !s.speaker{return Err(Error::Unsupported)}
    if s.pending.is_some()||s.sound==SoundState::Playing||s.timer.phase()==Phase::Ringing{return Err(Error::Busy)}
    s.pending=Some(Sound::Test);s.sound=SoundState::Queued;Ok(())
})}
fn take_sound()->Option<(Sound,u8)>{critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();let request=s.pending.take()?;s.sound=SoundState::Playing;Some((request,s.volume))})}
fn sound_done(ok:bool){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.sound=if ok{SoundState::Done}else{SoundState::Failed};});}
fn epoch_ms()->Option<i64>{
    let (epoch,_)=wall_clock::now()?;
    i64::try_from(epoch).ok()?.checked_mul(1000)
}
pub fn local_view()->stackchan_super_core::ui::local_apps::View{
    use stackchan_super_core::ui::local_apps::View;
    let clock_ready=epoch_ms().is_some_and(|x|(1_700_000_000_000..4_102_444_800_000).contains(&x));
    let rtc_state=wall_clock::rtc_state();
    let (ir_state,ir_count)=ir::status();
    let (head_state,_)=head::status();
    critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();View{
        clock_parts:s.clock_parts,clock_field:s.clock_field,clock_result:s.clock_result,rtc_state,ir_state:ir_state as u8,ir_count,head_state:head_state as u8,draft:s.draft,phase:s.timer.phase(),remaining:s.timer.remaining(now()),alarm:s.alarm.phase(),
        armed_hour:s.alarm.hour,armed_minute:s.alarm.minute,armed_daily:s.alarm.daily,
        clock_ready,volume:s.volume,speaker:s.speaker
    }})
}
pub fn ringing()->bool{critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();s.timer.phase()==Phase::Ringing||s.alarm.phase()==stackchan_super_core::apps::alarm::Phase::Ringing})}
pub fn open_clock(){
    let p=wall_clock::now().and_then(|(epoch,_)|stackchan_super_core::system::rtc::Parts::from_jst(epoch)).unwrap_or(stackchan_super_core::system::rtc::Parts::initial());
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.clock_parts=p;s.clock_field=0;s.clock_result=0;});
}
pub fn local_action(action:stackchan_super_core::ui::local_apps::Action){
    use stackchan_super_core::ui::local_apps::Action::*;
    let epoch=epoch_ms();
    if action==ClockSave{
        let parts=critical_section::with(|cs|STATE.borrow(cs).borrow().clock_parts);
        let epoch=parts.to_jst_epoch();
        if let Some(e)=epoch{wall_clock::sync(e,540);}
        critical_section::with(|cs|STATE.borrow(cs).borrow_mut().clock_result=if epoch.is_some(){1}else{2});
        return;
    }
    match action{IrSend=>{let _=ir::send();return;},Head(d)=>{let _=head::request(d);return;},_=>{}}
    critical_section::with(|cs|{
        let mut s=STATE.borrow(cs).borrow_mut();
        match action{
            TimerPreset(n)=>{if !matches!(s.timer.phase(),Phase::Running|Phase::Ringing){s.draft.seconds=n.clamp(10,7200);}},
            TimerAdjust(n)=>{if !matches!(s.timer.phase(),Phase::Running|Phase::Ringing){s.draft.seconds=(i32::from(s.draft.seconds)+i32::from(n)).clamp(10,7200) as u16;}},
            TimerStart=>{let seconds=s.draft.seconds;let _=s.timer.start(now(),u32::from(seconds));},
            TimerCancel=>{s.timer.stop();if s.pending==Some(Sound::Alarm){s.pending=None;s.sound=SoundState::Idle;}},
            AlarmHour(n)=>{if s.alarm.phase()==stackchan_super_core::apps::alarm::Phase::Idle{s.draft.hour=(i16::from(s.draft.hour)+i16::from(n)).rem_euclid(24) as u8;}},
            AlarmMinute(n)=>{if s.alarm.phase()==stackchan_super_core::apps::alarm::Phase::Idle{s.draft.minute=(i16::from(s.draft.minute)+i16::from(n)).rem_euclid(60) as u8;}},
            AlarmRepeat=>{if s.alarm.phase()==stackchan_super_core::apps::alarm::Phase::Idle{s.draft.daily=!s.draft.daily;}},
            AlarmArm=>{if let Some(epoch)=epoch{let d=s.draft;if s.alarm.phase()==stackchan_super_core::apps::alarm::Phase::Idle{let _=s.alarm.arm(epoch,d.hour,d.minute,d.daily);}}},
            AlarmCancel=>{s.alarm.cancel();if s.pending==Some(Sound::WallAlarm){s.pending=None;s.sound=SoundState::Idle;}},
            AlarmStop=>{s.alarm.stop_ring();if s.pending==Some(Sound::WallAlarm){s.pending=None;s.sound=SoundState::Idle;}},
            ClockAdjust(n)=>{let field=s.clock_field;s.clock_parts.adjust(field,n);s.clock_result=0;},
            ClockNext=>{s.clock_field=(s.clock_field+1)%5;s.clock_result=0;},
            StopRinging=>{if s.timer.phase()==Phase::Ringing{s.timer.stop();}s.alarm.stop_ring();if matches!(s.pending,Some(Sound::Alarm|Sound::WallAlarm)){s.pending=None;s.sound=SoundState::Idle;}},
            ClockSave|IrSend|Head(_)=>{},
            Volume(v)=>{if s.speaker{s.volume=v.min(100);if s.pending.is_none()&&s.sound!=SoundState::Playing{s.pending=Some(Sound::Test);s.sound=SoundState::Queued;}}},
        }
    });
}
pub struct Status{pub phase:Phase,pub remaining:u32,pub speaker:bool,pub touch:bool,pub volume:u8,pub sound:SoundState}
pub fn status()->Status{critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();Status{phase:s.timer.phase(),remaining:s.timer.remaining(now()),speaker:s.speaker,touch:s.touch,volume:s.volume,sound:s.sound}})}
#[embassy_executor::task]
pub async fn clock(){
    let mut previous=Phase::Idle;
    loop{
        let epoch=epoch_ms();
        let phase=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
            if s.timer.tick(now())&&s.speaker&&s.pending.is_none()&&s.sound!=SoundState::Playing{s.pending=Some(Sound::Alarm);s.sound=SoundState::Queued;}
            if s.alarm.tick(epoch,now())&&s.speaker&&s.pending.is_none()&&s.sound!=SoundState::Playing{s.pending=Some(Sound::WallAlarm);s.sound=SoundState::Queued;}
            s.timer.phase()});
        if phase!=previous{log::info!("[timer] state={:?}",phase);previous=phase;}
        mic::watchdog();
        Timer::after(Duration::from_millis(50)).await;
    }
}

pub mod wall_clock;

pub mod camera;
