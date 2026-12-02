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
        }
        Timer::after(Duration::from_millis(20)).await;
    }
}
