//! Read-only SD and the display-owned SPI adapter. No filesystem writes.
use core::sync::atomic::{AtomicU8,Ordering};
use embedded_hal::{spi::SpiBus,digital::OutputPin,delay::DelayNs};
use esp_hal::{delay::Delay,gpio::Output};
use stackchan_super_core::{storage::{sdcard::{self,Card,Spi},fat32::{Blocks,File,Volume,Reader}},apps::reminder::sd_alarm::{Config,MAX_SECONDS},audio::wav};
use crate::{board::DisplayTy,runtime::sd_alarm};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(u8)]
pub enum State{NotProbed=0,Unavailable=1,BlockReadable=2,Fat32=3}
static STATE:AtomicU8=AtomicU8::new(0);
pub fn status()->State{match STATE.load(Ordering::Relaxed){1=>State::Unavailable,2=>State::BlockReadable,3=>State::Fat32,_=>State::NotProbed}}
struct Transport<B,C,D>{bus:B,cs:C,delay:D,deadline:Option<u64>}
impl<B:SpiBus<u8>,C:OutputPin,D:DelayNs> Transport<B,C,D>{
    fn timely(&self)->Result<(),sdcard::Error>{
        if self.deadline.is_some_and(|end|embassy_time::Instant::now().as_millis()>=end){Err(sdcard::Error::Timeout)}else{Ok(())}
    }
}
impl<B:SpiBus<u8>,C:OutputPin,D:DelayNs> Spi for Transport<B,C,D>{
    fn select(&mut self,active:bool)->Result<(),sdcard::Error>{
        self.bus.flush().map_err(|_|sdcard::Error::Io)?;
        if active{self.cs.set_low()}else{self.cs.set_high()}.map_err(|_|sdcard::Error::Io)
    }
    fn transfer(&mut self,b:u8)->Result<u8,sdcard::Error>{self.timely()?;let mut v=[b];self.bus.transfer_in_place(&mut v).map_err(|_|sdcard::Error::Io)?;Ok(v[0])}
    fn transfer_bytes(&mut self,bytes:&mut[u8])->Result<(),sdcard::Error>{self.timely()?;self.bus.transfer_in_place(bytes).map_err(|_|sdcard::Error::Io)}
    fn delay_ms(&mut self,ms:u32){self.delay.delay_ms(ms);}
}
pub fn probe<B:SpiBus<u8>,C:OutputPin,D:DelayNs>(bus:B,cs:C,delay:D)->Option<Card>{
    let mut io=Transport{bus,cs,delay,deadline:None};
    let result=(||{
        let card=Card::init(&mut io)?;
        let mut block=[0u8;512];
        card.read_block(&mut io,0,&mut block)?;
        let mut state=State::BlockReadable;
        if sdcard::fat32_boot_sector(&block){state=State::Fat32;}
        else if let Some(lba)=sdcard::fat32_partition(&block){
            if card.read_block(&mut io,lba,&mut block).is_ok()&&sdcard::fat32_boot_sector(&block){state=State::Fat32;}
        }
        Ok::<_,sdcard::Error>((state,card))
    })();
    let _=io.select(false);
    let _=io.transfer(0xff);
    let state=result.as_ref().map_or(State::Unavailable,|r|r.0);
    STATE.store(state as u8,Ordering::Relaxed);
    log::info!("[sd] state={:?} read_only=true",state);
    result.ok().and_then(|(s,c)|if s==State::Fat32{Some(c)}else{None})
}
pub(crate) fn read_sector<B:SpiBus<u8>,C:OutputPin>(bus:B,cs:C,card:&Card,lba:u32,out:&mut[u8;512])->Result<(),sdcard::Error>{
    let mut io=Transport{bus,cs,delay:Delay::new(),deadline:Some(embassy_time::Instant::now().as_millis().saturating_add(30))};
    card.read_block(&mut io,lba,out)
}
struct DeviceBlocks<'a>{display:&'a mut DisplayTy,cs:&'a mut Output<'static>,card:&'a Card}
impl Blocks for DeviceBlocks<'_>{
    fn read(&mut self,lba:u32,out:&mut[u8;512])->Result<(),sdcard::Error>{self.display.sd_sector(self.cs,self.card,lba,out)}
}
pub struct Service{cs:&'static mut Output<'static>,card:Option<Card>,volume:Option<Volume>,file:Option<File>,reader:Option<Reader>,generation:u32,first:bool,eof:bool}
impl Service{
    /// Discover and validate before runtime tasks start. The configured alarm
    /// is usable without Wi-Fi and without a new flash partition.
    pub fn discover(display:&mut DisplayTy,cs:&'static mut Output<'static>,card:Option<Card>)->Self{
        let mut service=Self{cs,card,volume:None,file:None,reader:None,generation:0,first:true,eof:false};
        if let Some(card)=service.card.as_ref(){
            let mut io=DeviceBlocks{display,cs:&mut *service.cs,card};
            let loaded=(||{
                let volume=Volume::mount(&mut io)?;
                let manifest=volume.open(&mut io,"/SCALARM.TXT")?;
                if !(1..=512).contains(&manifest.size){return Err(sdcard::Error::Unsupported)}
                let mut buf=[0;512];let n=volume.reader(manifest)?.read(&mut io,&mut buf)?;
                if n!=manifest.size as usize{return Err(sdcard::Error::Address)}
                let config=Config::parse(&buf[..n]).map_err(|_|sdcard::Error::Unsupported)?;
                let media=(||{
                    let file=volume.open(&mut io,config.path())?;
                    let n=volume.reader(file)?.read(&mut io,&mut buf)?;
                    if n<44{return Err(sdcard::Error::Unsupported)}
                    let bytes=wav::stream_bytes(&buf[..44],file.size).map_err(|_|sdcard::Error::Unsupported)?;
                    if bytes>MAX_SECONDS*48_000{return Err(sdcard::Error::Unsupported)}
                    Ok::<_,sdcard::Error>((file,bytes.div_ceil(48_000)))
                })();
                Ok::<_,sdcard::Error>((volume,config,media.ok()))
            })();
            if let Ok((volume,config,media))=loaded{
                let seconds=media.map(|(_,n)|n);
                service.volume=Some(volume);service.file=media.map(|(f,_)|f);
                sd_alarm::configure(config,seconds);
                log::info!("[sd-alarm] state=configured media_valid={} seconds={}",seconds.is_some(),seconds.unwrap_or(0));
            }else{log::info!("[sd-alarm] state=not_configured reason=manifest_missing_or_invalid");}
        }
        service
    }
    /// Single owner, no await or lock across SPI. Refill one sector per call
    /// so the cooperative executor can service DMA and touch between calls.
    pub fn pump(&mut self,display:&mut DisplayTy){
        let Some(generation)=sd_alarm::need_data()else{return};
        if generation!=self.generation{
            self.generation=generation;self.first=true;self.eof=false;
            self.reader=self.volume.zip(self.file).and_then(|(v,f)|v.reader(f).ok());
        }
        if self.eof{return}
        let (Some(card),Some(reader),Some(file))=(self.card.as_ref(),self.reader.as_mut(),self.file)else{sd_alarm::media_failed(generation);return};
        let mut io=DeviceBlocks{display,cs:&mut *self.cs,card};let mut buf=[0;512];
        let result=reader.read(&mut io,&mut buf);
        let Ok(n)=result else{sd_alarm::media_failed(generation);self.eof=true;return};
        let offset=if self.first{
            self.first=false;
            if n<44||wav::stream_bytes(&buf[..44],file.size).is_err(){sd_alarm::media_failed(generation);self.eof=true;return}
            44
        }else{0};
        self.eof=reader.remaining()==0;
        if !sd_alarm::feed(generation,&buf[offset..n],self.eof){self.eof=true;}
    }
}
