use alloc::vec::Vec;
use core::cell::RefCell;
use critical_section::Mutex;
use stackchan_super_core::{Error,audio::wav};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ClipState{Empty,Uploading,Ready,Queued,Playing,Done,Failed}
struct Clip{data:Option<Vec<u8>>,expected:usize,state:ClipState,cancel:bool}
static CLIP:Mutex<RefCell<Clip>>=Mutex::new(RefCell::new(Clip{data:None,expected:0,state:ClipState::Empty,cancel:false}));
pub fn clip_status()->(ClipState,usize,usize){critical_section::with(|cs|{let c=CLIP.borrow(cs).borrow();(c.state,c.data.as_ref().map_or(0,Vec::len),c.expected)})}
pub fn clip_begin(size:usize)->Result<(),Error>{
    if !super::status().speaker{return Err(Error::Unsupported);}
    if !(46..=wav::MAX_BYTES).contains(&size){return Err(Error::InvalidInput);}
    let mut data=Vec::new();data.try_reserve_exact(size).map_err(|_|Error::Busy)?;
    let old=critical_section::with(|cs|{let mut c=CLIP.borrow(cs).borrow_mut();if matches!(c.state,ClipState::Queued|ClipState::Playing){return Err(Error::Busy);}c.expected=size;c.state=ClipState::Uploading;c.cancel=false;Ok(c.data.replace(data))})?;
    drop(old);Ok(())
}
pub fn clip_chunk(offset:usize,bytes:&[u8])->Result<(),Error>{critical_section::with(|cs|{
    let mut c=CLIP.borrow(cs).borrow_mut();if c.state!=ClipState::Uploading{return Err(Error::Busy);}
    let expected=c.expected;let data=c.data.as_mut().ok_or(Error::InvalidInput)?;
    if data.len()!=offset||bytes.is_empty()||bytes.len()>1024||bytes.len()>expected.saturating_sub(offset){return Err(Error::InvalidInput);}
    data.extend_from_slice(bytes);
    if data.len()==expected{c.state=if wav::pcm(data).is_ok(){ClipState::Ready}else{ClipState::Failed};}
    if c.state==ClipState::Failed{Err(Error::InvalidInput)}else{Ok(())}
})}
pub fn clip_play()->Result<(),Error>{
    if super::ringing()||crate::storage::request::commit_requested(){return Err(Error::Busy);}
    critical_section::with(|cs|{let mut c=CLIP.borrow(cs).borrow_mut();if !matches!(c.state,ClipState::Ready|ClipState::Done)||c.data.is_none(){return Err(Error::Busy);}c.cancel=false;c.state=ClipState::Queued;Ok(())})
}
pub fn clip_stop(){critical_section::with(|cs|{let mut c=CLIP.borrow(cs).borrow_mut();c.cancel=true;if c.state==ClipState::Queued{c.state=ClipState::Ready;}});}
pub fn clip_clear(){let old=critical_section::with(|cs|{let mut c=CLIP.borrow(cs).borrow_mut();c.cancel=true;if c.state!=ClipState::Playing{c.state=ClipState::Empty;c.expected=0;c.data.take()}else{None}});drop(old);}
fn clip_take()->Option<Vec<u8>>{critical_section::with(|cs|{let mut c=CLIP.borrow(cs).borrow_mut();if c.state!=ClipState::Queued{return None;}c.state=ClipState::Playing;c.data.take()})}
fn clip_cancelled()->bool{critical_section::with(|cs|CLIP.borrow(cs).borrow().cancel)}
fn clip_done(data:Vec<u8>,ok:bool){
    let ap=crate::network::control::state()==crate::network::control::State::Ap;
    let old=critical_section::with(|cs|{let mut c=CLIP.borrow(cs).borrow_mut();if !ap{c.state=ClipState::Empty;c.expected=0;Some(data)}else{c.state=if ok{ClipState::Done}else if c.cancel{ClipState::Ready}else{ClipState::Failed};c.data.replace(data)}});
    drop(old);
}
use embassy_time::{Duration,Instant,with_timeout};
use static_cell::StaticCell;
use stackchan_super_core::audio::tone::{self,MELODY_SAMPLES,SAMPLES};
use crate::board::SpeakerTy;
use super::{Sound,take_sound,sound_done,sound_unavailable,regular_ringing,sd_alarm};
const DMA_BYTES:usize=16_368; // four full 4092-byte descriptors, ~171 ms of stereo
const DRAIN_MS:u64=220;
#[repr(align(4))]
struct Buffer([u8;DMA_BYTES]);
static PCM:StaticCell<Buffer>=StaticCell::new();
struct TonePlayback{kind:Sound,volume:u8,offset:usize,drain:Option<u64>}
struct ClipPlayback{data:Vec<u8>,offset:usize,drain:Option<u64>}
fn now()->u64{Instant::now().as_millis()}
#[embassy_executor::task]
pub async fn audio(speaker:SpeakerTy){
    // A single circular DMA transfer for the lifetime of the speaker task.
    // Silence is fed when idle; no FIFO reset at SD sectors or note boundaries.
    let pcm=&mut PCM.init_with(||Buffer([0;DMA_BYTES])).0;
    let Ok(mut dma)=speaker.write_dma_circular_async(&mut pcm[..])else{
        sound_unavailable();log::error!("[audio] state=failed reason=circular_dma_start");return
    };
    let mut tone_play:Option<TonePlayback>=None;
    let mut clip:Option<ClipPlayback>=None;
    loop{
        let t=now();
        let sd_active=sd_alarm::ringing();
        if let Some(p)=tone_play.as_ref(){
            let cancelled=sd_active||matches!(p.kind,Sound::Reminder(k,_) if !regular_ringing(k));
            if cancelled||p.drain.is_some_and(|d|t>=d){
                tone_play=None;sound_done(!cancelled);
            }
        }
        if let Some(p)=clip.as_ref(){
            let cancelled=clip_cancelled()||super::ringing()||crate::network::control::state()!=crate::network::control::State::Ap||crate::storage::request::commit_requested();
            if cancelled||p.drain.is_some_and(|d|t>=d){
                if cancelled{clip_stop();}
                let p=clip.take().unwrap();clip_done(p.data,!cancelled);
            }
        }
        if !sd_active&&tone_play.is_none()&&clip.is_none(){
            if let Some((kind,volume))=take_sound(){tone_play=Some(TonePlayback{kind,volume,offset:0,drain:None});}
            else if !super::ringing(){
                if let Some(data)=clip_take(){clip=Some(ClipPlayback{data,offset:0,drain:None});}
            }
        }
        // Fill the ENTIRE completed DMA window. Partial descriptor writes can
        // return ownership too early; never return a partial descriptor here.
        let result=with_timeout(Duration::from_millis(250),dma.push_with(|out|{
            out.fill(0);
            if out.len()%4!=0{return out.len()}
            if sd_alarm::audio_fill(out,super::status().volume){return out.len()}
            if let Some(p)=tone_play.as_mut(){
                if p.drain.is_none(){
                    if matches!(p.kind,Sound::Reminder(k,_) if !regular_ringing(k)){p.drain=Some(now());return out.len()}
                    let (freq,melodic,total)=match p.kind{Sound::Test=>(880,false,SAMPLES),Sound::Reminder(_,t)=>(t.frequency(),true,MELODY_SAMPLES)};
                    let n=tone::window(freq,p.volume,melodic,p.offset,out).unwrap_or(0);
                    p.offset+=n;
                    if p.offset>=total||n==0{p.drain=Some(now().saturating_add(DRAIN_MS));}
                }
            }else if let Some(p)=clip.as_mut(){
                if p.drain.is_none()&&!super::ringing()&&!clip_cancelled(){
                    if let Ok(samples)=wav::pcm(&p.data){
                        let n=(samples.len()-p.offset).min(out.len()/2)&!1;
                        if wav::stereo(&samples[p.offset..p.offset+n],super::status().volume,&mut out[..n*2]).is_ok(){p.offset+=n;}
                        if p.offset>=samples.len()||n==0{p.drain=Some(now().saturating_add(DRAIN_MS));}
                    }else{p.drain=Some(now());}
                }
            }
            out.len()
        })).await;
        if !matches!(result,Ok(Ok(n)) if n>0){
            // The pinned HAL overlay stops I2S and its DMA channel before
            // releasing the buffer. Never continue with stale audio on error.
            dma.super_stop();
            if let Some(p)=clip.take(){clip_done(p.data,false);}
            sound_unavailable();log::error!("[audio] state=failed reason=circular_dma_timeout_or_error");
            return
        }
    }
}
