//! Boot-only SD probe. No filesystem writes and no simultaneous LCD access.
use core::sync::atomic::{AtomicU8,Ordering};
use embedded_hal::{spi::SpiBus,digital::OutputPin,delay::DelayNs};
use stackchan_super_core::storage::sdcard::{self,Card,Spi};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(u8)]
pub enum State{NotProbed=0,Unavailable=1,BlockReadable=2,Fat32=3}
static STATE:AtomicU8=AtomicU8::new(0);
pub fn status()->State{match STATE.load(Ordering::Relaxed){1=>State::Unavailable,2=>State::BlockReadable,3=>State::Fat32,_=>State::NotProbed}}
struct Transport<B,C,D>{bus:B,cs:C,delay:D}
impl<B:SpiBus<u8>,C:OutputPin,D:DelayNs> Spi for Transport<B,C,D>{
    fn select(&mut self,active:bool)->Result<(),sdcard::Error>{
        self.bus.flush().map_err(|_|sdcard::Error::Io)?;
        if active{self.cs.set_low()}else{self.cs.set_high()}.map_err(|_|sdcard::Error::Io)
    }
    fn transfer(&mut self,b:u8)->Result<u8,sdcard::Error>{let mut v=[b];self.bus.transfer_in_place(&mut v).map_err(|_|sdcard::Error::Io)?;Ok(v[0])}
    fn delay_ms(&mut self,ms:u32){self.delay.delay_ms(ms);}
}
pub fn probe<B:SpiBus<u8>,C:OutputPin,D:DelayNs>(bus:B,cs:C,delay:D){
    let mut io=Transport{bus,cs,delay};
    let result=(||{
        let card=Card::init(&mut io)?;
        let mut block=[0u8;512];
        card.read_block(&mut io,0,&mut block)?;
        let mut state=State::BlockReadable;
        if sdcard::fat32_boot_sector(&block){state=State::Fat32;}
        else if let Some(lba)=sdcard::fat32_partition(&block){
            if card.read_block(&mut io,lba,&mut block).is_ok()&&sdcard::fat32_boot_sector(&block){state=State::Fat32;}
        }
        Ok::<_,sdcard::Error>(state)
    })();
    let _=io.select(false);
    let state=result.unwrap_or(State::Unavailable);
    STATE.store(state as u8,Ordering::Relaxed);
    log::info!("[sd] state={:?} read_only=true runtime_mount=false",state);
}

use stackchan_super_core::storage::fat32::{Blocks,Volume,Reader};

/// Sector adapter for an initialized card. The caller must own the bus
/// exclusively for each read and restore LCD pin routing before releasing it.
pub struct CardBlocks<'a, T: Spi> {
    card: &'a Card,
    io: &'a mut T,
}
impl<'a,T:Spi> CardBlocks<'a,T> {
    pub fn new(card:&'a Card,io:&'a mut T)->Self{Self{card,io}}
}
impl<T:Spi> Blocks for CardBlocks<'_,T>{
    fn read(&mut self,lba:u32,out:&mut [u8;512])->Result<(),sdcard::Error>{
        let result=self.card.read_block(self.io,lba,out);
        let release=self.io.select(false);
        result.and(release)
    }
}

/// Open a validated reminder path without allocating or loading the whole WAV.
/// The returned reader can be advanced with any exclusive sector adapter.
pub fn open_sound(io:&mut impl Blocks,path:crate::sound_path::SoundPath)->Result<Reader,sdcard::Error>{
    let volume=Volume::mount(io)?;
    let relative=path.as_str().strip_prefix("/sd/").ok_or(sdcard::Error::Address)?;
    let file=volume.open(io,relative)?;
    volume.reader(file)
}

/// Bounded PCM producer; the caller supplies a sector adapter for each chunk.
/// Output is stereo PCM16 at 24 kHz, ready for the speaker DMA consumer.
pub struct WavStream {
    reader: Reader,
    sector: [u8;512],
    pos: usize,
    end: usize,
    remaining: u32,
}
impl WavStream {
    pub fn open(io:&mut impl Blocks,path:crate::sound_path::SoundPath)->Result<Self,sdcard::Error>{
        let mut reader=open_sound(io,path)?;
        let size=reader.remaining();
        let mut sector=[0;512];
        let end=reader.read(io,&mut sector)?;
        if end<44{return Err(sdcard::Error::Unsupported);}
        let remaining=stackchan_super_core::audio::wav::stream_bytes(&sector[..44],size)
            .map_err(|_|sdcard::Error::Unsupported)?;
        Ok(Self{reader,sector,pos:44,end,remaining})
    }
    pub fn remaining(&self)->u32{self.remaining}
    /// Produce at most one sector of PCM; zero means clean EOF.
    pub fn next_stereo(&mut self,io:&mut impl Blocks,volume:u8,out:&mut [u8])->Result<usize,sdcard::Error>{
        if self.remaining==0{return Ok(0);}
        if out.len()<4||volume>100{return Err(sdcard::Error::Unsupported);}
        if self.pos==self.end{
            self.end=self.reader.read(io,&mut self.sector)?;
            self.pos=0;
            if self.end==0{return Err(sdcard::Error::Address);}
        }
        let n=(self.end-self.pos).min(self.remaining as usize).min(out.len()/2)&!1;
        if n==0{return Err(sdcard::Error::Address);}
        let written=stackchan_super_core::audio::wav::stereo(&self.sector[self.pos..self.pos+n],volume,out)
            .map_err(|_|sdcard::Error::Unsupported)?;
        self.pos+=n;self.remaining-=n as u32;
        Ok(written)
    }
}

/// Hardware owner contract: acquire waits for LCD DMA completion and
/// deselects both devices before routing GPIO35 as SD MISO.
/// release deselects SD and restores LCD routing and clock.
/// Implementations must not yield while the bus is switched.
/// release_sd must also be safe after a partially failed acquisition.
/// A restoration failure must latch the owner unavailable until recovery.
pub trait SharedBus: Spi {
    fn acquire_sd(&mut self)->Result<(),sdcard::Error>;
    fn release_sd(&mut self)->Result<(),sdcard::Error>;
}
pub struct SharedCardBlocks<'a,T:SharedBus>{
    card:&'a Card,
    bus:&'a mut T,
}
impl<'a,T:SharedBus> SharedCardBlocks<'a,T>{
    pub fn new(card:&'a Card,bus:&'a mut T)->Self{Self{card,bus}}
}
impl<T:SharedBus> Blocks for SharedCardBlocks<'_,T>{
    fn read(&mut self,lba:u32,out:&mut [u8;512])->Result<(),sdcard::Error>{
        if let Err(error)=self.bus.acquire_sd(){
            // Acquisition may have changed routing before failing.
            // The owner must support restoration after partial acquisition.
            let _=self.bus.release_sd();
            return Err(error);
        }
        let read=self.card.read_block(self.bus,lba,out);
        let deselect=self.bus.select(false);
        let restore=self.bus.release_sd();
        read.and(deselect).and(restore)
    }
}
