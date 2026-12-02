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
    if super::ringing(){return Err(Error::Busy);}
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
use stackchan_super_core::audio::tone::{self,BYTES};
use crate::board::SpeakerTy;
use super::{Sound,take_sound,sound_done};
#[repr(align(4))]
struct Buffer([u8;BYTES]);
static PCM:StaticCell<Buffer>=StaticCell::new();
#[embassy_executor::task]
pub async fn audio(mut speaker:SpeakerTy){
    let pcm=&mut PCM.init_with(||Buffer([0;BYTES])).0;
    loop{
        if let Some((kind,volume))=take_sound(){
            let freq=match kind{Sound::Test=>880,Sound::Reminder(_,tone)=>tone.frequency()};
            let ok=match tone::synthesize(freq,volume,pcm){Ok(n)=>speaker.write_dma_async(&mut pcm[..n]).await.is_ok(),Err(_)=>false};
            sound_done(ok);if !ok{log::warn!("[audio] state=failed reason=dma");}
        }else if !super::ringing(){
            if let Some(data)=clip_take(){
                let mut ok=true;
                if let Ok(samples)=wav::pcm(&data){
                    for chunk in samples.chunks(BYTES/2){
                        if clip_cancelled()||super::ringing()||crate::network::control::state()!=crate::network::control::State::Ap{ok=false;break;}
                        match wav::stereo(chunk,super::status().volume,pcm){
                            Ok(n)=>{if speaker.write_dma_async(&mut pcm[..n]).await.is_err(){ok=false;break;}},
                            Err(_)=>{ok=false;break;}
                        }
                    }
                }else{ok=false;}
                clip_done(data,ok);
            }
        }
        Timer::after(Duration::from_millis(20)).await;
    }
}
