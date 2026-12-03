//! Read-only FAT32 WAV streaming through the CoreS3 SPI owner.
use core::sync::atomic::{AtomicU8,Ordering};
use stackchan_super_core::storage::sdcard::{self,Card,Spi};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
#[repr(u8)]
pub enum State{NotProbed=0,Unavailable=1,BlockReadable=2,Fat32=3}
static STATE:AtomicU8=AtomicU8::new(0);
pub fn status()->State{match STATE.load(Ordering::Relaxed){1=>State::Unavailable,2=>State::BlockReadable,3=>State::Fat32,_=>State::NotProbed}}
pub fn publish(state: State) {
    STATE.store(state as u8, Ordering::Relaxed);
    log::info!("[sd] state={:?} boot_probe_read_only=true", state);
}

use stackchan_super_core::storage::fat32::{Blocks, Volume, Reader};

pub fn probe_volume(io: &mut impl Blocks) -> State {
    match Volume::mount(io) {
        Ok(_) => State::Fat32,
        Err(sdcard::Error::Unsupported | sdcard::Error::Address) => State::BlockReadable,
        Err(_) => State::Unavailable,
    }
}

/// Open a validated reminder path without allocating or loading the whole WAV.
/// The returned reader can be advanced with any exclusive sector adapter.
pub fn open_sound(io:&mut (impl Blocks + ?Sized),path:crate::sound_path::SoundPath)->Result<Reader,sdcard::Error>{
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
    pub fn open(io:&mut (impl Blocks + ?Sized),path:crate::sound_path::SoundPath)->Result<Self,sdcard::Error>{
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
    pub fn next_stereo(&mut self,io:&mut (impl Blocks + ?Sized),volume:u8,out:&mut [u8])->Result<usize,sdcard::Error>{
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
    started: embassy_time::Instant,
}
impl<'a,T:SharedBus> SharedCardBlocks<'a,T>{
    pub fn new(card:&'a Card,bus:&'a mut T)->Self{Self{card,bus,started:embassy_time::Instant::now()}}
}
impl<T: SharedBus> SharedCardBlocks<'_, T> {
    fn access<R>(&mut self, operation: impl FnOnce(&Card, &mut T) -> Result<R, sdcard::Error>)
        -> Result<R, sdcard::Error>
    {
        if self.started.elapsed().as_millis() >= 150 {
            return Err(sdcard::Error::Timeout);
        }
        if let Err(error) = self.bus.acquire_sd() {
            let _ = self.bus.release_sd();
            return Err(error);
        }
        let result = operation(self.card, self.bus);
        let deselect = self.bus.select(false);
        let restore = self.bus.release_sd();
        let value = result?;
        deselect.and(restore)?;
        Ok(value)
    }

    pub fn cid(&mut self) -> Result<[u8; 16], sdcard::Error> {
        self.access(|card, bus| card.read_cid(bus))
    }

    pub fn write_verified(&mut self, lba: u32, after: &[u8; 512]) -> Result<(), sdcard::Error> {
        self.access(|card, bus| card.write_block(bus, lba, after))?;
        let mut check = [0; 512];
        SharedCardBlocks::new(self.card, self.bus).read(lba, &mut check)?;
        if &check != after { return Err(sdcard::Error::Io); }
        Ok(())
    }

    pub fn replace_directory_sector(&mut self, plan: &stackchan_super_core::storage::fat32::RenameSector)
        -> Result<(), sdcard::Error>
    {
        let mut check = [0; 512];
        self.read(plan.lba, &mut check)?;
        if check != plan.before { return Err(sdcard::Error::Io); }
        self.write_verified(plan.lba, &plan.after)
    }
}

impl<T: SharedBus> Blocks for SharedCardBlocks<'_, T> {
    fn read(&mut self, lba: u32, out: &mut [u8; 512]) -> Result<(), sdcard::Error> {
        self.access(|card, bus| card.read_block(bus, lba, out))
    }
}
