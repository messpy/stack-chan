//! Explicit, finite capture; no background listening or network upload.
use alloc::vec::Vec;
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::{Duration,Instant,Timer};
use esp_hal::{Async,i2s::master::I2sRx};
use stackchan_super_core::{Error,audio::capture::{self,Levels,PCM_BYTES}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum State{Disabled,Unavailable,Ready,Queued,Recording,Captured,Failed,Timeout}
struct Shared{state:State,started:u64,data:Option<Vec<u8>>,levels:Levels}
static SHARED:Mutex<RefCell<Shared>>=Mutex::new(RefCell::new(Shared{state:State::Disabled,started:0,data:None,levels:Levels{left_peak:0,right_peak:0}}));
fn now()->u64{Instant::now().as_millis()}
pub fn unavailable(){critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().state=State::Unavailable);}
pub fn status()->(State,Levels){critical_section::with(|cs|{let s=SHARED.borrow(cs).borrow();(s.state,s.levels)})}
pub fn request()->Result<(),Error>{
    let old=critical_section::with(|cs|{
        let mut s=SHARED.borrow(cs).borrow_mut();
        match s.state{
            State::Ready|State::Captured=>{},
            State::Queued|State::Recording=>return Err(Error::Busy),
            _=>return Err(Error::Unsupported),
        }
        s.levels=Levels::default();s.started=now();s.state=State::Queued;Ok(s.data.take())
    })?;
    drop(old);
    Ok(())
}
pub fn clear()->Result<(),Error>{
    let old=critical_section::with(|cs|{
        let mut s=SHARED.borrow(cs).borrow_mut();
        match s.state{
            State::Ready|State::Captured=>{},
            State::Queued|State::Recording=>return Err(Error::Busy),
            _=>return Err(Error::Unsupported),
        }
        s.levels=Levels::default();s.state=State::Ready;Ok(s.data.take())
    })?;
    drop(old);Ok(())
}
/// The single AP server owns all record/clear/download requests.
/// Copy bounded chunks without holding the lock during network I/O.
pub fn copy_chunk(offset:usize,out:&mut [u8])->Option<usize>{critical_section::with(|cs|{
    let s=SHARED.borrow(cs).borrow();
    if s.state!=State::Captured{return None;}
    let data=s.data.as_ref()?;
    let rest=data.get(offset..)?;let n=rest.len().min(out.len());out[..n].copy_from_slice(&rest[..n]);Some(n)
})}
pub fn watchdog(){
    let expired=critical_section::with(|cs|{
        let mut s=SHARED.borrow(cs).borrow_mut();
        if matches!(s.state,State::Queued|State::Recording)&&now().saturating_sub(s.started)>=1500{
            s.state=State::Timeout;true
        }else{false}
    });
    if expired{log::warn!("[mic] state=timeout restart_required=true");}
}
fn begin()->bool{critical_section::with(|cs|{let mut s=SHARED.borrow(cs).borrow_mut();if s.state==State::Queued{s.state=State::Recording;true}else{false}})}
#[embassy_executor::task]
pub async fn run(mut rx:I2sRx<'static,Async>){
    critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().state=State::Ready);
    log::info!("[mic] state=ready sample_rate=16000 channels=2");
    loop{
        if begin(){
            let mut pcm=Vec::<u8>::new();
            if pcm.try_reserve_exact(PCM_BYTES).is_err(){
                critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().state=State::Failed);
                log::warn!("[mic] state=failed reason=allocation");return;
            }
            pcm.resize(PCM_BYTES,0);
            if pcm.as_ptr().align_offset(4)!=0{
                critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().state=State::Failed);
                log::warn!("[mic] state=failed reason=alignment");return;
            }
            log::info!("[mic] state=recording duration_ms=250");
            // Do not cancel an in-flight DMA future on watchdog timeout: its
            // buffer and driver must remain owned until completion. On driver
            // error, retain both permanently and require a reset.
            if rx.read_dma_async(&mut pcm).await.is_err(){
                critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().state=State::Failed);
                log::warn!("[mic] state=failed reason=dma restart_required=true");
                loop{core::hint::black_box((&rx,&pcm));Timer::after(Duration::from_secs(60)).await;}
            }
            let levels=capture::levels(&pcm).expect("fixed capture size");
            let accepted=critical_section::with(|cs|{
                let mut s=SHARED.borrow(cs).borrow_mut();
                if s.state!=State::Recording||now().saturating_sub(s.started)>=1500{s.state=State::Timeout;return false;}
                s.levels=levels;s.data=Some(pcm);s.state=State::Captured;true
            });
            if accepted{log::info!("[mic] state=captured bytes={} left_peak={} right_peak={}",PCM_BYTES,levels.left_peak,levels.right_peak);}
            else{log::warn!("[mic] state=timeout late_capture_discarded=true");}
        }
        Timer::after(Duration::from_millis(20)).await;
    }
}
