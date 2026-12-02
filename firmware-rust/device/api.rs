//! Transport-independent on-device feature API.
//! HTTP authenticates first; local UI and future AI tools call the same operations.
//! No HTTP, Wi-Fi or SD dependency for offline operations.
use core::fmt::Write as _;
use stackchan_super_core::{Error,face::Emotion,motion::Direction,apps::reminder::{Kind,Tone},storage::StorageError};
use crate::{runtime,face,storage};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Command {
    Expression(Emotion), TimerStart(u32), TimerStop, AlarmAdd(u8,u8,bool),
    AlarmCancelAll, ReminderCancel(u32), StopRinging, ReminderTone(Option<Kind>,Tone),
    Volume(u8), TestSound, Head(Direction), HeadJog(Direction),
    IrLearn, IrSend, IrClear, MicRecord, MicClear,
    AudioBegin(usize), AudioPlay, AudioStop, ClockSync(u64,i16), ToggleAp, ApStart, ApStop, Appearance(stackchan_super_core::power::idle::Appearance), Wake,
}
fn ready()->Result<(),Error>{
    if storage::request::commit_requested(){Err(Error::Busy)}else{Ok(())}
}
pub fn execute(cmd:Command)->Result<(),Error>{
    use stackchan_super_core::system::events::{Kind,Outcome};
    let kind=match cmd{Command::Appearance(_)|Command::Wake=>Kind::Appearance,Command::ApStart|Command::ApStop|Command::ToggleAp=>Kind::Ap,_=>Kind::Command};
    let result=execute_inner(cmd);
    event(kind,if result.is_ok(){Outcome::Accepted}else{Outcome::Failed},None);result
}
fn execute_inner(cmd:Command)->Result<(),Error>{
    ready()?;
    match cmd{
        Command::Expression(e)=>{face::request_expression(e);Ok(())},
        Command::TimerStart(n)=>runtime::start_timer(n),
        Command::TimerStop=>{runtime::stop_timer();Ok(())},
        Command::AlarmAdd(h,m,d)=>runtime::start_alarm(h,m,d),
        Command::AlarmCancelAll=>{runtime::cancel_alarms();Ok(())},
        Command::ReminderCancel(id)=>runtime::cancel_reminder(id),
        Command::StopRinging=>{runtime::stop_ringing();Ok(())},
        Command::ReminderTone(k,t)=>{runtime::set_reminder_sound(k,t);Ok(())},
        Command::Volume(v)=>runtime::set_volume(v),
        Command::TestSound=>runtime::request_sound(),
        Command::Head(d)=>runtime::head::request(d),
        Command::HeadJog(d)=>runtime::head::request_jog(d),
        Command::IrLearn=>runtime::ir::learn(),
        Command::IrSend=>runtime::ir::send(),
        Command::IrClear=>runtime::ir::clear(),
        Command::MicRecord=>runtime::mic::request(),
        Command::MicClear=>runtime::mic::clear(),
        Command::AudioBegin(n)=>runtime::sound::clip_begin(n),
        Command::AudioPlay=>runtime::sound::clip_play(),
        Command::AudioStop=>{runtime::sound::clip_stop();Ok(())},
        Command::ClockSync(epoch,offset)=>{
            if !stackchan_super_core::system::rtc::valid_epoch(epoch)||!(-720..=840).contains(&offset){return Err(Error::InvalidInput);}
            runtime::wall_clock::sync(epoch,offset);Ok(())
        },
        Command::Appearance(a)=>face::set_appearance(a),
        Command::Wake=>{face::note_activity();Ok(())},
        Command::ApStart=>ap_outcome(crate::network::control::set_ap(true)),
        Command::ApStop=>ap_outcome(crate::network::control::set_ap(false)),
        Command::ToggleAp=>match crate::network::control::toggle_ap(){
            crate::network::control::Outcome::Accepted=>Ok(()),
            crate::network::control::Outcome::Busy=>Err(Error::Busy),
            _=>Err(Error::Unsupported),
        },
    }
}
fn ap_outcome(o:crate::network::control::Outcome)->Result<(),Error>{match o{crate::network::control::Outcome::Accepted=>Ok(()),crate::network::control::Outcome::Busy=>Err(Error::Busy),_=>Err(Error::Unsupported)}}
pub fn appearance()->stackchan_super_core::power::idle::Appearance{face::appearance()}
pub fn idle_status()->(stackchan_super_core::power::IdleStage,u32){face::idle_status()}
pub fn wifi_status()->(crate::network::control::State,bool,bool){use crate::network::control; (control::state(),control::sta_connected(),control::ap_allowed())}
pub struct Health{
    pub uptime_ms:u64,pub speaker:bool,pub touch:bool,pub camera:bool,pub camera_busy:bool,
    pub head:runtime::head::State,pub mic:runtime::mic::State,pub ir:runtime::ir::State,
    pub sd:storage::sd::State,pub settings:bool,pub generation:u32,pub battery:Option<u8>,pub charging:bool,
}
pub fn health()->Health{
    let s=status();let (battery,charging)=runtime::wall_clock::battery();
    Health{uptime_ms:embassy_time::Instant::now().as_millis(),speaker:s.speaker,touch:s.touch,
        camera:runtime::camera::available(),camera_busy:runtime::camera::busy(),
        head:runtime::head::status().0,mic:runtime::mic::status().0,ir:runtime::ir::status().0,
        sd:storage::sd::status(),settings:storage::request::available(),generation:storage::request::generation(),battery,charging}
}
pub fn audio_chunk(offset:usize,bytes:&[u8])->Result<(),Error>{ready()?;runtime::sound::clip_chunk(offset,bytes)}
pub async fn capture()->Result<alloc::vec::Vec<u8>,Error>{ready()?;let ticket=runtime::camera::request()?;ticket.wait().await}
pub fn stage_wifi(body:&str,remove:bool)->Result<(),StorageError>{storage::request::stage_wifi(body,remove)}
pub fn save_settings(wifi_consent:bool)->Result<(),StorageError>{storage::request::request_commit(wifi_consent)}
pub fn cancel_settings()->Result<(),StorageError>{storage::request::cancel()}
pub fn reminders()->[Option<stackchan_super_core::apps::reminder::Row>;stackchan_super_core::apps::reminder::CAPACITY]{runtime::reminder_rows()}
pub fn reminder_sounds()->stackchan_super_core::apps::reminder::Sounds{runtime::reminder_sounds()}
pub fn status()->runtime::Status{runtime::status()}

pub struct Answer{pub handled:bool,pub reply:heapless::String<256>}
/// Actual local answer; future generative providers belong here, not in HTTP.
pub fn prompt(text:&str)->Result<Answer,Error>{
    use stackchan_super_core::ai::{local_intent,Intent};
    ready()?;
    let mut reply=heapless::String::<256>::new();
    let mut handled=true;
    match local_intent(text)?{
        Intent::Hello=>reply.push_str("こんにちは。スタックチャンです。").map_err(|_|Error::Overflow)?,
        Intent::Time=>if let Some((epoch,offset))=runtime::wall_clock::now(){
            let minutes=(epoch as i64/60+i64::from(offset)).rem_euclid(1440);
            write!(reply,"現在の時刻は{:02}:{:02}です。",minutes/60,minutes%60).map_err(|_|Error::Overflow)?;
        }else{reply.push_str("時計が未設定です。").map_err(|_|Error::Overflow)?;},
        Intent::Status=>{let s=status();write!(reply,"タイマー: {:?}、残り{}秒、音量{}。",s.phase,s.remaining,s.volume).map_err(|_|Error::Overflow)?;},
        Intent::Stop=>{execute(Command::TimerStop)?;execute(Command::StopRinging)?;reply.push_str("タイマーと鳴動中のアラームの停止処理を行いました。").map_err(|_|Error::Overflow)?;},
        Intent::Unknown=>{handled=false;reply.push_str("オフライン定型応答では回答できません。生成AIは未接続です。").map_err(|_|Error::Overflow)?;},
    }
    Ok(Answer{handled,reply})
}

/// Contract discovery, not a claim that physical devices or providers are ready.
pub const CAPABILITIES:&str=r#"{"api_version":1,"transport":"http-ap","auth_header":"X-Stackchan-Token","camera":{"capture":"/api/camera/frame","status":"/api/camera/status","format":"rgb565be","width":128,"height":96},"ai":{"prompt":"/api/ai/text","status":"/api/ai/status","generative":false},"reminders":{"list":"/api/reminders","alarm":"/api/reminders/alarm/{hour}/{minute}/{daily|once}","timer":"/api/timer/start/{seconds}","stop_ringing":"/api/reminders/stop-ringing"},"audio":{"status":"/api/audio/status","play":"/api/audio/play","max_wav_bytes":48044},"settings":{"status":"/api/wifi/stage","save":"/api/settings/save","save_wifi":"/api/settings/save/wifi"},"sd":{"filesystem":true,"read_only":true,"alarm_status":"/api/sd-alarm","alarm_config":"flash_settings","files":"/api/sd/files/{offset}","preview":"/api/sd/preview/{index}","alarm_save":"/api/sd-alarm/save","alarm_disable":"/api/sd-alarm/disable","max_wav_seconds":900},"lan_http":false,"display":{"status":"/api/v1/display/status","config":"/api/v1/display/config/{drowsy_seconds}/{sleep_seconds}/{show|hide}","wake":"/api/v1/system/wake","physical_sleep":false},"jobs":{"camera":"/api/v1/jobs/camera","prompt":"/api/v1/jobs/prompt","status":"/api/v1/jobs/{id}","capacity":1,"retention_seconds":60},"wifi":{"status":"/api/v1/wifi/status","ap_start":"/api/v1/wifi/ap/start","ap_stop":"/api/v1/wifi/ap/stop"},"health":"/api/v1/system/health"}"#;

pub fn queue_camera()->Result<u32,Error>{runtime::jobs::camera()}
pub fn queue_prompt(text:&str)->Result<u32,Error>{runtime::jobs::prompt(text)}
pub fn job_status(id:u32)->Option<runtime::jobs::Snapshot>{runtime::jobs::status(id)}
pub fn job_answer(id:u32)->Result<Answer,Error>{runtime::jobs::answer(id)}
pub fn job_frame(id:u32)->Result<alloc::vec::Vec<u8>,Error>{runtime::jobs::take_frame(id)}
pub fn cancel_job(id:u32)->Result<(),Error>{ready()?;runtime::jobs::cancel(id)}
pub fn release_job(id:u32)->Result<(),Error>{runtime::jobs::release(id)}

use stackchan_super_core::system::events::{self,Kind as EventKind,Outcome as EventOutcome};
static EVENTS:critical_section::Mutex<core::cell::RefCell<events::Ring>>=critical_section::Mutex::new(core::cell::RefCell::new(events::Ring::new()));
pub fn event(kind:EventKind,outcome:EventOutcome,job_id:Option<u32>){
    let now=embassy_time::Instant::now().as_millis();
    critical_section::with(|cs|EVENTS.borrow(cs).borrow_mut().push(now,kind,outcome,job_id));
}
pub fn events_after(seq:u32)->[Option<events::Event>;events::CAPACITY]{critical_section::with(|cs|EVENTS.borrow(cs).borrow().after(seq))}
