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
enum Sound{Test,Alarm}
struct State{timer:Controller,speaker:bool,touch:bool,volume:u8,pending:Option<Sound>,sound:SoundState}
static STATE:Mutex<RefCell<State>>=Mutex::new(RefCell::new(State{timer:Controller::new(),speaker:false,touch:false,volume:30,pending:None,sound:SoundState::Unavailable}));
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
pub struct Status{pub phase:Phase,pub remaining:u32,pub speaker:bool,pub touch:bool,pub volume:u8,pub sound:SoundState}
pub fn status()->Status{critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();Status{phase:s.timer.phase(),remaining:s.timer.remaining(now()),speaker:s.speaker,touch:s.touch,volume:s.volume,sound:s.sound}})}
#[embassy_executor::task]
pub async fn clock(){
    let mut previous=Phase::Idle;
    loop{
        let phase=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
            if s.timer.tick(now())&&s.speaker&&s.pending.is_none()&&s.sound!=SoundState::Playing{s.pending=Some(Sound::Alarm);s.sound=SoundState::Queued;}
            s.timer.phase()});
        if phase!=previous{log::info!("[timer] state={:?}",phase);previous=phase;}
        mic::watchdog();
        Timer::after(Duration::from_millis(50)).await;
    }
}

pub mod wall_clock;
