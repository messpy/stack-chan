//! Single-owner RMT learning/replay prototype, opt-in confirmed Port A wiring.
use core::cell::RefCell;
use critical_section::Mutex;
use embassy_time::{Duration,Instant,Timer,with_timeout};
use esp_hal::{Async,gpio::Level,peripherals::{RMT,GPIO1,GPIO2},rmt::{Rmt,Channel,Tx,Rx,TxChannelCreator,RxChannelCreator,TxChannelConfig,RxChannelConfig,PulseCode},time::Rate};
use stackchan_super_core::{Error,infrared::{self,SendLimiter,frame::{Frame,Pulse,MAX_PULSES,CARRIER_HZ}}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum State{Disabled,Ready,Learning,Learned,Sending,Sent,Timeout,Failed}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Command{Learn,Send,Clear}
struct Shared{state:State,pending:Option<Command>,count:usize}
static SHARED:Mutex<RefCell<Shared>>=Mutex::new(RefCell::new(Shared{state:State::Disabled,pending:None,count:0}));
pub fn status()->(State,usize){critical_section::with(|cs|{let s=SHARED.borrow(cs).borrow();(s.state,s.count)})}
fn set(state:State,count:usize){critical_section::with(|cs|{let mut s=SHARED.borrow(cs).borrow_mut();s.state=state;s.count=count;});}
fn request(c:Command)->Result<(),Error>{critical_section::with(|cs|{
    let mut s=SHARED.borrow(cs).borrow_mut();
    if s.state==State::Disabled{return Err(Error::Unsupported)}
    if s.pending.is_some()||matches!(s.state,State::Learning|State::Sending){return Err(Error::Busy)}
    if c==Command::Send&&s.count==0{return Err(Error::NotConfigured)}
    s.pending=Some(c);
    // Reserve state before the hardware owner accepts the mailbox.
    s.state=match c{Command::Learn=>State::Learning,Command::Send=>State::Sending,Command::Clear=>State::Ready};
    Ok(())
})}
pub fn learn()->Result<(),Error>{request(Command::Learn)}
pub fn send()->Result<(),Error>{request(Command::Send)}
pub fn clear()->Result<(),Error>{request(Command::Clear)}
fn take()->Option<Command>{critical_section::with(|cs|SHARED.borrow(cs).borrow_mut().pending.take())}
type TxCh=Channel<'static,Async,Tx>;
type RxCh=Channel<'static,Async,Rx>;
pub struct Parts(pub RMT<'static>,pub GPIO1<'static>,pub GPIO2<'static>);
fn channels(parts:Parts,tx_pin:u8)->Result<(TxCh,RxCh),Error>{
    infrared::validate_pins(true,tx_pin,if tx_pin==1{2}else{1})?;
    let rmt=Rmt::new(parts.0,Rate::from_mhz(80)).map_err(|_|Error::Unsupported)?.into_async();
    // APB 80 MHz, 1 us pulse ticks; carrier phase counts use source clock.
    // 702+1403 source ticks ~=38 kHz, duty ~1/3. Filter <=255 source ticks.
    let tx=rmt.channel0.configure_tx(&TxChannelConfig::default()
        .with_clk_divider(80).with_idle_output(true).with_idle_output_level(Level::Low)
        .with_carrier_modulation(true).with_carrier_high(702).with_carrier_low(1403)
        .with_carrier_level(Level::High)).map_err(|_|Error::Unsupported)?;
    let rx=rmt.channel4.configure_rx(&RxChannelConfig::default()
        .with_clk_divider(80).with_filter_threshold(80).with_idle_threshold(15000)
        .with_memsize(4)).map_err(|_|Error::Unsupported)?;
    Ok(if tx_pin==1{(tx.with_pin(parts.1),rx.with_pin(parts.2))}else{(tx.with_pin(parts.2),rx.with_pin(parts.1))})
}
#[embassy_executor::task]
pub async fn run(parts:Parts,tx_pin:u8){
    let Ok((mut tx,mut rx))=channels(parts,tx_pin) else{log::warn!("[ir] state=disabled reason=rmt_init");return};
    // Deliberately bounded capture: no claim of long/multi-frame support.
    let mut symbols=[PulseCode::default();192];
    let mut stored=[0u16;MAX_PULSES];
    let mut count=0usize;
    let mut limiter=SendLimiter::default();
    set(State::Ready,0);
    loop{
        match take(){
            Some(Command::Learn)=>{
                symbols.fill(PulseCode::default());
                log::info!("[ir] state=learning timeout_ms=10000");
                match with_timeout(Duration::from_millis(infrared::LEARN_TIMEOUT_MS),rx.receive(&mut symbols)).await{
                    Ok(Ok(n)) if n>0&&n<symbols.len()=>{
                        let mut frame=Frame::new();
                        let mut valid=true;
                        'decode:for s in &symbols[..n]{
                            for (high,us) in [(s.level1()==Level::High,s.length1()),(s.level2()==Level::High,s.length2())]{
                                if frame.push(Pulse{high,us}).is_err(){valid=false;break 'decode;}
                                if frame.ended(){break 'decode;}
                            }
                        }
                        match frame.finish(){
                            Ok(p) if valid=>{count=p.len();stored[..count].copy_from_slice(p);set(State::Learned,count);log::info!("[ir] state=learned pulses={} carrier_assumed_hz={}",count,CARRIER_HZ);}
                            _=>{set(State::Failed,count);log::warn!("[ir] state=failed reason=invalid_capture");}
                        }
                    }
                    Err(_)=>{set(State::Timeout,count);log::warn!("[ir] state=timeout");}
                    _=>{set(State::Failed,count);log::warn!("[ir] state=failed reason=rmt_rx");}
                }
            }
            Some(Command::Send)=>{
                if limiter.reserve(Instant::now().as_millis(),true,false,true).is_err(){
                    set(State::Failed,count);log::warn!("[ir] state=failed reason=rate_limit");
                }else if infrared::validate_record("learned","IR",&stored[..count],CARRIER_HZ,"").is_ok(){
                    let mut out=[PulseCode::end_marker();MAX_PULSES/2+1];
                    let mut used=0;
                    for pair in stored[..count].chunks(2){
                        out[used]=PulseCode::new(Level::High,pair[0],Level::Low,pair.get(1).copied().unwrap_or(0));used+=1;
                    }
                    match with_timeout(Duration::from_millis(500),tx.transmit(&out[..used+1])).await{
                        Ok(Ok(()))=>{set(State::Sent,count);log::info!("[ir] state=sent appliance_confirmed=false");}
                        _=>{set(State::Failed,count);log::warn!("[ir] state=failed reason=rmt_tx");}
                    }
                }else{set(State::Failed,count);}
            }
            Some(Command::Clear)=>{stored.fill(0);count=0;set(State::Ready,0);}
            None=>{}
        }
        Timer::after(Duration::from_millis(50)).await;
    }
}
