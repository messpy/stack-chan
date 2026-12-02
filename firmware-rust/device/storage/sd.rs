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
