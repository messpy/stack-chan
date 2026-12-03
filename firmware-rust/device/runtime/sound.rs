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
use core::sync::atomic::{AtomicBool, Ordering};
use stackchan_super_core::audio::tone::{self,MELODY_BYTES};
use crate::board::{DisplayTy, SpeakerTy};
use crate::sound_selection::Source;
use crate::storage::sd::WavStream;
use stackchan_super_core::storage::sdcard::Error as SdError;
use super::{Sound,take_sound,sound_done};
#[repr(align(4))]
struct Buffer([u8;MELODY_BYTES]);
static PCM:StaticCell<Buffer>=StaticCell::new();
static FILE_PLAYING: AtomicBool = AtomicBool::new(false);

pub fn file_playing() -> bool {
    FILE_PLAYING.load(Ordering::Relaxed)
}

// Six DMA descriptors, about 256 ms of 24 kHz stereo PCM.
const DMA_SEGMENT_BYTES: usize = esp_hal::dma::CHUNK_SIZE;
const RING_BYTES: usize = DMA_SEGMENT_BYTES * 6;

async fn stream_file(
    speaker: &mut SpeakerTy,
    display: &DisplayTy,
    pcm: &mut [u8; MELODY_BYTES],
    path: crate::sound_path::SoundPath,
    volume: u8,
) -> Result<(), SdError> {
    let (ring, rest) = pcm.split_at_mut(RING_BYTES);
    let ring: &mut [u8; RING_BYTES] = ring.try_into().unwrap();
    let chunk = &mut rest[..DMA_SEGMENT_BYTES];
    let mut stream = display.with_sd(|io| WavStream::open(io, path)).await?;
    ring.fill(0);
    let mut filled = 0;
    while filled < ring.len() && stream.remaining() != 0 && !super::reminder_stopped() {
        filled += display.with_sd(|io| stream.next_stereo(io, volume, &mut ring[filled..])).await?;
        embassy_futures::yield_now().await;
    }
    if super::reminder_stopped() {
        return Ok(());
    }
    let result = pump_dma(speaker, display, ring, chunk, &mut stream, filled, volume).await;
    // HAL 1.1.2's circular transfer stops I2S TX but leaves the GDMA
    // outlink armed. Reset channel 0 TX before reusing its buffer/descriptors.
    // The speaker exclusively owns this channel in the CoreS3 speaker profile.
    let channel = esp_hal::peripherals::DMA::regs().ch(0);
    channel.out_link().modify(|_, w| w.outlink_stop().set_bit());
    channel.out_conf0().modify(|_, w| w.out_rst().set_bit());
    channel.out_conf0().modify(|_, w| w.out_rst().clear_bit());
    FILE_PLAYING.store(false, Ordering::Relaxed);
    result
}

async fn pump_dma(
    speaker: &mut SpeakerTy,
    display: &DisplayTy,
    ring: &[u8; RING_BYTES],
    chunk: &mut [u8],
    stream: &mut WavStream,
    filled: usize,
    volume: u8,
) -> Result<(), SdError> {
    let mut dma = speaker.write_dma_circular(&ring).map_err(|_| SdError::Io)?;
    FILE_PLAYING.store(true, Ordering::Relaxed);
    // HAL 1.1.2 advances its descriptor cursor on every push, even a
    // partial one. Write a complete descriptor at a time.
    let mut silence = RING_BYTES - filled;
    let mut progress = embassy_time::Instant::now();
    while silence < RING_BYTES && !super::reminder_stopped() {
        let available = dma.available().map_err(|_| SdError::Io)?;
        if available < DMA_SEGMENT_BYTES {
            if progress.elapsed().as_millis() >= 180 { return Err(SdError::Timeout); }
            Timer::after_millis(2).await;
            continue;
        }
        let mut count = 0;
        while count < DMA_SEGMENT_BYTES && stream.remaining() != 0 {
            if super::reminder_stopped() { return Ok(()); }
            count += display.with_sd(|io| stream.next_stereo(io, volume, &mut chunk[count..])).await?;
            embassy_futures::yield_now().await;
        }
        chunk[count..].fill(0);
        silence += DMA_SEGMENT_BYTES - count;
        dma.push(chunk).map_err(|_| SdError::Io)?;
        progress = embassy_time::Instant::now();
        embassy_futures::yield_now().await;
    }
    dma.stop().map_err(|_| SdError::Io)
}
#[embassy_executor::task]
pub async fn audio(mut speaker:SpeakerTy, display: &'static DisplayTy){
    let pcm=&mut PCM.init_with(||Buffer([0;MELODY_BYTES])).0;
    loop{
        if let Some((kind,volume))=take_sound(){
            let ok=match kind {
                Sound::Test => match tone::synthesize(880,volume,pcm) {
                    Ok(n) => speaker.write_dma_async(&mut pcm[..n]).await.is_ok(),
                    Err(_) => false,
                },
                Sound::Reminder(_,_,tone,sources) => {
                    let mut played = false;
                    for source in sources.into_iter().flatten() {
                        if super::reminder_stopped() { break; }
                        match source {
                            Source::File(path) => match stream_file(
                                &mut speaker, display, pcm, path, volume,
                            ).await {
                                Ok(()) => { played = true; break; }
                                Err(error) => log::warn!("[audio] source=sd result={:?}", error),
                            },
                            Source::Builtin => {
                                if let Ok(n) = tone::melody(tone.frequency(),volume,pcm) {
                                    played = speaker.write_dma_async(&mut pcm[..n]).await.is_ok();
                                }
                            }
                        }
                    }
                    played || super::reminder_stopped()
                }
            };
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
