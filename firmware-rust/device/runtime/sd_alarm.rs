//! SD-backed offline alarm. Hardware/SD ownership stays in face task;
//! I2S DMA ownership stays in audio task. Only bounded PCM crosses this lock.
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::Instant;
use stackchan_super_core::{apps::reminder::sd_alarm::{Config,Name,Planner},audio::{stream::Ring,tone}};
const CAP:usize=8192;
const PREBUFFER:usize=6144;
const DRAIN_MS:u64=220;
const BUFFER_TIMEOUT:u64=3000;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Phase{Unconfigured,WaitingClock,Armed,Buffering,Playing,Draining,Fallback,Completed,Stopped,Expired}
impl Phase{pub fn ringing(self)->bool{matches!(self,Self::Buffering|Self::Playing|Self::Draining|Self::Fallback)}}
struct State{config:Option<Config>,planner:Option<Planner>,media_seconds:Option<u32>,phase:Phase,generation:u32,deadline:u64,fallback_sample:usize,ring:Ring<CAP>,eof:bool,cancelled:bool,last_underruns:u32,source:&'static str,preview:Option<(usize,Name,u32,Phase)>}
static STATE:Mutex<RefCell<State>>=Mutex::new(RefCell::new(State{config:None,planner:None,media_seconds:None,phase:Phase::Unconfigured,generation:0,deadline:0,fallback_sample:0,ring:match Ring::new(){Ok(r)=>r,Err(_)=>panic!("invalid ring capacity")},eof:false,cancelled:false,last_underruns:0,source:"none",preview:None}));
fn now()->u64{Instant::now().as_millis()}
fn end_preview(s:&mut State){if let Some((_,_,_,phase))=s.preview.take(){s.phase=phase;s.ring.reset();s.eof=false;}}
fn fallback(s:&mut State,t:u64){if s.preview.is_some(){end_preview(s);return}s.ring.reset();s.phase=Phase::Fallback;s.deadline=t.saturating_add(30_000);s.fallback_sample=0;s.eof=true;}
pub fn set_disabled(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.source="flash_disabled";s.cancelled=true;});}
pub fn configure(config:Config,media_seconds:Option<u32>,source:&'static str){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.config=Some(config);s.planner=Some(Planner::new(config.schedule));s.media_seconds=media_seconds;s.phase=Phase::WaitingClock;s.source=source;});}
#[derive(Clone,Copy,Debug)]
pub struct Status{pub phase:Phase,pub name:Option<Name>,pub time:Option<(u8,u8)>,pub due:Option<i64>,pub media_valid:bool,pub daily:bool,pub underruns:u32,pub source:&'static str,pub preview:bool,pub playback_name:Option<Name>}
pub fn status()->Status{critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();Status{phase:s.phase,name:s.config.map(|c|c.name),time:s.config.map(|c|c.clock()),due:s.planner.and_then(|p|p.due()),media_valid:s.media_seconds.is_some(),daily:s.config.is_some_and(|c|matches!(c.schedule,stackchan_super_core::apps::reminder::sd_alarm::Schedule::Daily(..))),underruns:s.last_underruns,source:s.source,preview:s.preview.is_some(),playback_name:s.preview.map(|(_,name,_,_)|name).or_else(||s.config.map(|c|c.name))}})}
pub fn config()->Option<Config>{critical_section::with(|cs|STATE.borrow(cs).borrow().config)}
pub fn ringing()->bool{critical_section::with(|cs|STATE.borrow(cs).borrow().phase.ringing())}
pub fn stop(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if s.preview.is_some(){end_preview(&mut s);}else if s.phase.ringing(){s.phase=Phase::Stopped;s.ring.reset();}})}
/// Disarm the SD alarm until restart. The manifest is read-only by design.
pub fn cancel(){critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if s.config.is_none(){return;}end_preview(&mut s);s.cancelled=true;s.planner=None;s.phase=Phase::Stopped;s.ring.reset();})}
pub fn tick(epoch:Option<i64>){
    let t=now();let transition=critical_section::with(|cs|{
        let mut s=STATE.borrow(cs).borrow_mut();let before=s.phase;
        if let Some(p)=s.planner.as_mut(){
            let due=p.tick(epoch);
            if due{
                end_preview(&mut s);
                s.generation=s.generation.wrapping_add(1).max(1);s.ring.reset();s.last_underruns=0;s.eof=false;
                if s.media_seconds.is_some(){s.phase=Phase::Buffering;s.deadline=t.saturating_add(BUFFER_TIMEOUT);}
                else{fallback(&mut s,t);}
            }else if matches!(s.phase,Phase::WaitingClock)&&epoch.is_some(){
                s.phase=if s.planner.and_then(|p|p.due()).is_some(){Phase::Armed}else{Phase::Expired};
            }else if s.phase==Phase::Armed&&s.planner.and_then(|p|p.due()).is_none(){s.phase=Phase::Expired;}
        }
        if s.phase.ringing()&&t>=s.deadline{
            if s.preview.is_some(){end_preview(&mut s);}
            else if matches!(s.phase,Phase::Buffering|Phase::Playing){fallback(&mut s,t);}
            else{s.phase=Phase::Completed;s.ring.reset();}
        }
        if before!=s.phase{Some(s.phase)}else{None}
    });
    if let Some(p)=transition{log::info!("[sd-alarm] state={:?} producer_starvations={}",p,status().underruns);}
}
pub fn need_data()->Option<(u32,Option<usize>)>{critical_section::with(|cs|{let s=STATE.borrow(cs).borrow();if matches!(s.phase,Phase::Buffering|Phase::Playing)&&!s.eof&&s.ring.free()>=512{Some((s.generation,s.preview.map(|(index,_,_,_)|index)))}else{None}})}
pub fn feed(generation:u32,data:&[u8],eof:bool)->bool{
    let t=now();
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
        if s.generation!=generation||!matches!(s.phase,Phase::Buffering|Phase::Playing)||s.eof{return false}
        if s.ring.push(data).is_err(){fallback(&mut s,t);return false}
        if eof{s.ring.finish();s.eof=true;}
        if s.phase==Phase::Buffering&&(s.ring.available()>=PREBUFFER||s.eof){
            s.phase=Phase::Playing;s.deadline=t.saturating_add(if let Some((_,_,seconds,_))=s.preview{u64::from(seconds.min(10))*1000}else{u64::from(s.media_seconds.unwrap_or(1))*1000+5000});
        }
        true
    })
}
pub fn media_failed(generation:u32){let t=now();critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if s.generation==generation&&matches!(s.phase,Phase::Buffering|Phase::Playing){fallback(&mut s,t);}});log::warn!("[sd-alarm] state=fallback reason=sd_read");}
/// Returns true when the SD alarm owns the output window, including silence
/// during prebuffer and EOF drain. The caller has already zeroed the window.
pub fn audio_fill(out:&mut[u8],volume:u8)->bool{
    let t=now();
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
        match s.phase{
            Phase::Buffering|Phase::Draining=>true,
            Phase::Playing=>{
                if s.ring.fill_stereo(out,volume).is_err(){fallback(&mut s,t);}
                else {s.last_underruns=s.ring.underruns();if s.ring.finished(){s.phase=Phase::Draining;s.deadline=t.saturating_add(DRAIN_MS);}}
                true
            },
            Phase::Fallback=>{
                let mut offset=0;
                while offset<out.len()/4{
                    let sample=s.fallback_sample;
                    let n=(out.len()/4-offset).min(48_000-sample);
                    if sample<tone::MELODY_SAMPLES{
                        let tone_n=n.min(tone::MELODY_SAMPLES-sample);
                        let _=tone::window(1047,volume,true,sample,&mut out[offset*4..(offset+tone_n)*4]);
                    }
                    s.fallback_sample=(sample+n)%48_000;offset+=n;
                }
                true
            },
            _=>false
        }
    })
}

/// Explicit on-device audition (up to ten seconds); never alters saved schedule.
/// An actual due occurrence takes priority over audition.
pub fn preview(index:usize)->Result<(),stackchan_super_core::Error>{
    use stackchan_super_core::Error;
    if !super::status().speaker{return Err(Error::Unsupported)}
    if super::ringing()||crate::storage::request::commit_requested(){return Err(Error::Busy)}
    let media=crate::storage::sd::media(index).ok_or(Error::InvalidInput)?;
    let t=now();let epoch=super::epoch_ms();
    critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();
        if s.phase.ringing()||s.preview.is_some()||s.planner.and_then(|p|p.due()).zip(epoch).is_some_and(|(due,now)|due-now<30_000){return Err(Error::Busy)}
        let previous=s.phase;s.preview=Some((index,media.name,media.seconds,previous));
        s.generation=s.generation.wrapping_add(1).max(1);s.ring.reset();s.last_underruns=0;s.eof=false;
        s.phase=Phase::Buffering;s.deadline=t.saturating_add(BUFFER_TIMEOUT);Ok(())
    })
}
