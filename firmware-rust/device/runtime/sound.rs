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
use embassy_time::{Duration,Timer};
use static_cell::StaticCell;
use stackchan_super_core::audio::tone::{self,MELODY_BYTES};
use crate::board::SpeakerTy;
use super::{Sound,take_sound,sound_done};
#[repr(align(4))]
struct Buffer([u8;MELODY_BYTES]);
static PCM:StaticCell<Buffer>=StaticCell::new();
#[embassy_executor::task]
pub async fn audio(mut speaker:SpeakerTy){
    let pcm=&mut PCM.init_with(||Buffer([0;MELODY_BYTES])).0;
    loop{
        if let Some((kind,volume))=take_sound(){
            let plan=match kind{Sound::Test=>tone::synthesize(880,volume,pcm),Sound::Reminder(_,t,sources)=>{if sources.iter().flatten().any(|s|matches!(s,crate::sound_selection::Source::File(_))){log::warn!("[audio] source=builtin reason=sd_playback_unavailable");}tone::melody(t.frequency(),volume,pcm)}};
            let ok=match plan{Ok(n)=>speaker.write_dma_async(&mut pcm[..n]).await.is_ok(),Err(_)=>false};
            sound_done(ok);if !ok{log::warn!("[audio] state=failed reason=dma");}
        }else if !super::ringing(){
            if let Some(data)=clip_take(){
                // One contiguous DMA submission. Never reset the TX FIFO between
                // 60 ms chunks. Allocate before playing; fail rather than stutter
                // if internal heap cannot fit the complete expanded waveform.
                let mut ok=false;
                if let Ok(samples)=wav::pcm(&data){
                    let mut stereo=Vec::<u8>::new();
                    let len=samples.len()*2;
                    if stereo.try_reserve_exact(len).is_ok(){
                        stereo.resize(len,0);
                        if stereo.as_ptr() as usize%4==0&&wav::stereo(samples,super::status().volume,&mut stereo).is_ok()
                            &&!clip_cancelled()&&!super::ringing()&&!crate::storage::request::commit_requested()
                            &&crate::network::control::state()==crate::network::control::State::Ap{
                            ok=speaker.write_dma_async(&mut stereo).await.is_ok();
                        }
                    }else{log::warn!("[audio] state=failed reason=contiguous_pcm_memory");}
                }
                if !ok{log::warn!("[audio] state=clip_not_completed");}
                clip_done(data,ok);
            }
        }
        Timer::after(Duration::from_millis(20)).await;
    }
}
