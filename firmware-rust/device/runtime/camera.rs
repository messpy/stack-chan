//! Local AP, one authenticated frame request at a time, no persistent storage.
use alloc::vec::Vec;
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::{Duration,Instant,Timer};
use esp_hal::{dma::DmaRxBuf,lcd_cam::cam::Camera};
use stackchan_super_core::Error;
pub const WIDTH:usize=128;
pub const HEIGHT:usize=96;
pub const BYTES:usize=WIDTH*HEIGHT*2;
struct State{
    available:bool,next:u32,active:Option<u32>,queued:bool,busy:bool,
    result:Option<Result<Vec<u8>,Error>>,last:Option<u64>,
}
static STATE:Mutex<RefCell<State>>=Mutex::new(RefCell::new(State{available:false,next:0,active:None,queued:false,busy:false,result:None,last:None}));
pub fn available()->bool{critical_section::with(|cs|STATE.borrow(cs).borrow().available)}
pub fn busy()->bool{critical_section::with(|cs|STATE.borrow(cs).borrow().busy)}
pub struct Request(u32);
impl Drop for Request{
    fn drop(&mut self){
        let old=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if s.active==Some(self.0){s.active=None;s.queued=false;s.result.take()}else{None}});
        drop(old);
    }
}
pub fn request()->Result<Request,Error>{
    if crate::network::control::state()!=crate::network::control::State::Ap{return Err(Error::Unsupported);}
    let now=Instant::now().as_millis();
    critical_section::with(|cs|{
        let mut s=STATE.borrow(cs).borrow_mut();
        if !s.available{return Err(Error::Unsupported);}
        if s.active.is_some()||s.busy||s.last.is_some_and(|last|now.saturating_sub(last)<400){return Err(Error::Busy);}
        s.next=s.next.wrapping_add(1);let id=s.next;
        s.active=Some(id);s.queued=true;s.last=Some(now);Ok(Request(id))
    })
}
impl Request{
    pub async fn wait(&self)->Result<Vec<u8>,Error>{
        let until=Instant::now().as_millis().saturating_add(2000);
        loop{
            if let Some(result)=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if s.active==Some(self.0){s.result.take()}else{None}}){return result;}
            if Instant::now().as_millis()>=until{return Err(Error::Busy);}
            Timer::after(Duration::from_millis(10)).await;
        }
    }
}
pub struct Parts{pub camera:Camera<'static>,pub buffer:DmaRxBuf,pub sensor:crate::board::CameraSensor}
#[embassy_executor::task]
pub async fn run(parts:Parts){
    let Parts{mut camera,mut buffer,mut sensor}=parts;
    critical_section::with(|cs|STATE.borrow(cs).borrow_mut().available=true);
    let mut initialized=false;
    loop{
        let job=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();if s.queued{s.queued=false;s.busy=true;s.active}else{None}});
        if let Some(id)=job{
            let mut result=Err(Error::Unsupported);
            if crate::network::control::state()==crate::network::control::State::Ap{
                if !initialized{initialized=sensor.initialize().await;}
                if initialized{
                    // DMA ownership stays in this task even if HTTP is cancelled.
                    match camera.receive(buffer){
                        Ok(transfer)=>{
                            let until=Instant::now().as_millis().saturating_add(700);
                            while !transfer.is_done()&&Instant::now().as_millis()<until&&crate::network::control::state()==crate::network::control::State::Ap{
                                Timer::after(Duration::from_millis(5)).await;
                            }
                            let done=transfer.is_done();
                            let (c,b)=transfer.stop();camera=c;buffer=b;
                            let count=buffer.number_of_received_bytes();
                            if done&&count==BYTES&&crate::network::control::state()==crate::network::control::State::Ap{
                                let mut frame=Vec::new();
                                if frame.try_reserve_exact(BYTES).is_ok(){
                                    frame.resize(BYTES,0);
                                    if buffer.read_received_data(&mut frame)==BYTES{result=Ok(frame);}
                                }
                            }else{log::warn!("[camera] state=frame_rejected bytes={} completed={}",count,done);}
                            buffer.as_mut_slice().fill(0);
                        }
                        Err((_e,c,b))=>{camera=c;buffer=b;log::warn!("[camera] state=dma_start_failed");}
                    }
                }else{
                    log::warn!("[camera] state=sensor_unavailable");
                    critical_section::with(|cs|STATE.borrow(cs).borrow_mut().available=false);
                }
            }
            let rejected=critical_section::with(|cs|{let mut s=STATE.borrow(cs).borrow_mut();s.busy=false;if s.active==Some(id){s.result=Some(result);None}else{Some(result)}});
            drop(rejected);
        }
        Timer::after(Duration::from_millis(10)).await;
    }
}
