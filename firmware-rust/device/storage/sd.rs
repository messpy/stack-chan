//! Read-only SD and the display-owned SPI adapter. No filesystem writes.
use core::sync::atomic::{AtomicU8,Ordering};
use embedded_hal::{spi::SpiBus,digital::OutputPin,delay::DelayNs};
use esp_hal::{delay::Delay,gpio::Output};
use stackchan_super_core::{storage::{sdcard::{self,Card,Spi},fat32::{Blocks,File,Volume,Reader}},apps::reminder::sd_alarm::{Config,MAX_SECONDS},audio::wav};
use crate::{board::DisplayTy,runtime::sd_alarm};
use alloc::vec::Vec;
use core::cell::RefCell;
use critical_section::Mutex;
use stackchan_super_core::apps::reminder::sd_alarm::{Name,Setting};
const MAX_MEDIA:usize=48;
const DIRS:[&str;3]=["/","/stackchan","/music"];
#[derive(Clone,Copy,Debug)]
pub struct Media{pub dir:u8,pub name:Name,pub file:File,pub seconds:u32}
impl Media{
    pub fn path(&self)->heapless::String<240>{
        let mut path=heapless::String::new();let _=path.push_str(DIRS[self.dir as usize]);
        if self.dir!=0{let _=path.push('/');}let _=path.push_str(self.name.as_str());path
    }
}
struct Catalog{items:Vec<Media>,partial:bool}
static CATALOG:Mutex<RefCell<Catalog>>=Mutex::new(RefCell::new(Catalog{items:Vec::new(),partial:true}));
pub fn catalog_status()->(usize,bool){critical_section::with(|cs|{let c=CATALOG.borrow(cs).borrow();(c.items.len(),c.partial)})}
pub fn media(index:usize)->Option<Media>{critical_section::with(|cs|CATALOG.borrow(cs).borrow().items.get(index).copied())}
pub fn find_media(path:&str)->Option<Media>{critical_section::with(|cs|CATALOG.borrow(cs).borrow().items.iter().copied().find(|m|m.path().as_str()==path))}
fn validate_media(volume:Volume,io:&mut impl Blocks,file:File)->Result<u32,sdcard::Error>{
    let mut buf=[0;512];let n=volume.reader(file)?.read(io,&mut buf)?;
    if n<44{return Err(sdcard::Error::Unsupported)}
    let bytes=wav::stream_bytes(&buf[..44],file.size).map_err(|_|sdcard::Error::Unsupported)?;
    if bytes>MAX_SECONDS*48_000{return Err(sdcard::Error::Unsupported)}
    Ok(bytes.div_ceil(48_000))
}
/// Boot only, before I2S begins: cap directory and header accesses, no FAT writes.
struct Budget<'a,B>{io:&'a mut B,left:u16,end:u64}
impl<B:Blocks> Blocks for Budget<'_,B>{
    fn read(&mut self,lba:u32,out:&mut[u8;512])->Result<(),sdcard::Error>{
        if self.left==0||embassy_time::Instant::now().as_millis()>=self.end{return Err(sdcard::Error::Timeout)}
        self.left-=1;self.io.read(lba,out)
    }
}
fn scan_catalog(volume:Volume,io:&mut impl Blocks){
    let mut items=Vec::new();let mut partial=false;
    if items.try_reserve_exact(MAX_MEDIA).is_err(){return}
    let mut budget=Budget{io,left:512,end:embassy_time::Instant::now().as_millis().saturating_add(2500)};
    for (dir,path) in DIRS.iter().enumerate(){
        let result=volume.visit_wavs(&mut budget,path,|name,file|{
            if items.len()>=MAX_MEDIA{return false}
            if let Ok(name)=Name::new(name){items.push(Media{dir:dir as u8,name,file,seconds:0});}
            true
        });
        // Missing optional root folders are normal. I/O and budget failures
        // are marked partial, never presented as an exhaustive inventory.
        if !matches!(result,Ok(true))&&!(dir!=0&&matches!(result,Err(sdcard::Error::Address))){partial=true;}
        if items.len()>=MAX_MEDIA{partial=true;break}
    }
    items.retain_mut(|m|match validate_media(volume,&mut budget,m.file){
        Ok(seconds)=>{m.seconds=seconds;true},
        Err(sdcard::Error::Unsupported)=>false,
        Err(_)=>{partial=true;false}
    });
    let count=items.len();
    let old=critical_section::with(|cs|core::mem::replace(&mut *CATALOG.borrow(cs).borrow_mut(),Catalog{items,partial}));
    drop(old);log::info!("[sd] wav_catalog={} partial={}",count,partial);
}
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
pub struct Service{cs:&'static mut Output<'static>,card:Option<Card>,volume:Option<Volume>,file:Option<File>,active_file:Option<File>,reader:Option<Reader>,generation:u32,first:bool,eof:bool}
impl Service{
    /// Discover and validate before runtime tasks start. The configured alarm
    /// is usable without Wi-Fi and without a new flash partition.
    pub fn discover(display:&mut DisplayTy,cs:&'static mut Output<'static>,card:Option<Card>)->Self{
        let mut service=Self{cs,card,volume:None,file:None,active_file:None,reader:None,generation:0,first:true,eof:false};
        if let Some(card)=service.card.as_ref(){
            let mut io=DeviceBlocks{display,cs:&mut *service.cs,card};
            match Volume::mount(&mut io){
                Ok(volume)=>{service.volume=Some(volume);scan_catalog(volume,&mut io);}
                Err(_)=>log::warn!("[sd] state=mount_failed"),
            }
        }
        service
    }
    /// Restore only the explicitly saved setting, or the optional old manifest.
    /// Called before tasks start. Invalid/missing media keeps a configured
    /// reservation and enables the built-in fallback at its due time.
    pub fn restore(&mut self,display:&mut DisplayTy,setting:Setting){
        let mut config=match setting{Setting::Configured(c)=>Some(c),_=>None};
        let mut source="flash";
        if setting==Setting::Disabled{sd_alarm::set_disabled();return}
        if setting==Setting::Manifest{
            source="sd_manifest";
            if let (Some(card),Some(volume))=(self.card.as_ref(),self.volume){
                let mut io=DeviceBlocks{display,cs:&mut *self.cs,card};
                let mut budget=Budget{io:&mut io,left:128,end:embassy_time::Instant::now().as_millis().saturating_add(1000)};
                config=(||{
                    let file=volume.open(&mut budget,"/SCALARM.TXT").ok()?;
                    if !(1..=512).contains(&file.size){return None}
                    let mut buf=[0;512];let n=volume.reader(file).ok()?.read(&mut budget,&mut buf).ok()?;
                    if n!=file.size as usize{return None}
                    Config::parse(&buf[..n]).ok()
                })();
            }
        }
        if let Some(config)=config{
            // Re-open by exact path, never trust a file identifier from a
            // previous boot/card. The catalogue is only a selection aid.
            let found=if let (Some(card),Some(volume))=(self.card.as_ref(),self.volume){
                let mut io=DeviceBlocks{display,cs:&mut *self.cs,card};
                let mut budget=Budget{io:&mut io,left:128,end:embassy_time::Instant::now().as_millis().saturating_add(1000)};
                volume.open(&mut budget,config.path()).ok().and_then(|file|validate_media(volume,&mut budget,file).ok().map(|seconds|(file,seconds)))
            }else{None};
            self.file=found.map(|(file,_)|file);
            sd_alarm::configure(config,found.map(|(_,seconds)|seconds),source);
            log::info!("[sd-alarm] state=configured source={} media_valid={}",source,found.is_some());
        }else{log::info!("[sd-alarm] state=not_configured");}
    }
    /// Single owner, no await or lock across SPI. Refill one sector per call
    /// so the cooperative executor can service DMA and touch between calls.
    pub fn pump(&mut self,display:&mut DisplayTy){
        let Some((generation,preview))=sd_alarm::need_data()else{return};
        if generation!=self.generation{
            self.generation=generation;self.first=true;self.eof=false;
            self.active_file=if let Some(index)=preview{media(index).map(|m|m.file)}else{self.file};
            self.reader=self.volume.zip(self.active_file).and_then(|(v,f)|v.reader(f).ok());
        }
        if self.eof{return}
        let (Some(card),Some(reader),Some(file))=(self.card.as_ref(),self.reader.as_mut(),self.active_file)else{sd_alarm::media_failed(generation);return};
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
