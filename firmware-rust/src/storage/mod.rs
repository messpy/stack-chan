//! Bounded persistent settings format and two-slot recovery policy.
//! Hardware flash/SD adapters and runtime wiring are still required.

pub const RECORD_LEN: usize = 112;
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WifiProfile {
    pub ssid: [u8; 32],
    pub ssid_len: u8,
    pub password: [u8; 63],
    pub password_len: u8,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub wifi: WifiProfile,
    pub volume: u8,
    pub brightness: u8,
    pub generation: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageError { Invalid, Io, Unavailable, Exhausted }

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
impl Settings {
    pub fn encode(&self) -> Result<[u8; RECORD_LEN], StorageError> {
        let s = usize::from(self.wifi.ssid_len);
        let p = usize::from(self.wifi.password_len);
        if s == 0 || s > 32 || p > 63 || (p != 0 && p < 8)
            || self.volume > 100 || self.brightness > 100 {
            return Err(StorageError::Invalid);
        }
        let mut b = [0; RECORD_LEN];
        b[..4].copy_from_slice(b"SCS1");
        b[4..8].copy_from_slice(&self.generation.to_le_bytes());
        b[8] = self.wifi.ssid_len;
        b[9] = self.wifi.password_len;
        b[10] = self.volume;
        b[11] = self.brightness;
        b[12..12+s].copy_from_slice(&self.wifi.ssid[..s]);
        b[44..44+p].copy_from_slice(&self.wifi.password[..p]);
        let crc = crc32(&b[..108]);
        b[108..].copy_from_slice(&crc.to_le_bytes());
        Ok(b)
    }
    pub fn decode(b: &[u8; RECORD_LEN]) -> Result<Self, StorageError> {
        if &b[..4] != b"SCS1" || crc32(&b[..108]) != u32::from_le_bytes([b[108],b[109],b[110],b[111]]) {
            return Err(StorageError::Invalid);
        }
        let mut ssid = [0;32];
        let mut password = [0;63];
        ssid.copy_from_slice(&b[12..44]);
        password.copy_from_slice(&b[44..107]);
        let value = Self { wifi: WifiProfile {ssid, ssid_len:b[8],password,password_len:b[9]},
            volume:b[10],brightness:b[11],generation:u32::from_le_bytes([b[4],b[5],b[6],b[7]]) };
        value.encode()?;
        Ok(value)
    }
}
/// Each slot must be independently erasable. Adapter must protect credentials,
/// report I/O failures and never erase the other slot.
pub trait SettingsSlots {
    fn read(&mut self, slot: usize) -> Result<[u8; RECORD_LEN], StorageError>;
    fn write(&mut self, slot: usize, record: &[u8; RECORD_LEN]) -> Result<(), StorageError>;
}
fn read_slot(store: &mut impl SettingsSlots, slot: usize) -> Result<Option<Settings>, StorageError> {
    match store.read(slot) {
        Ok(b) => Ok(Settings::decode(&b).ok()),
        Err(e) => Err(e),
    }
}
pub fn load(store: &mut impl SettingsSlots) -> Result<Option<(usize, Settings)>, StorageError> {
    let a = read_slot(store,0)?;
    let b = read_slot(store,1)?;
    Ok(match (a,b) {
        (Some(a),Some(b)) if b.generation > a.generation => Some((1,b)),
        (Some(a),_) => Some((0,a)),
        (_,Some(b)) => Some((1,b)),
        _ => None,
    })
}
pub fn save(store: &mut impl SettingsSlots, mut value: Settings) -> Result<(), StorageError> {
    let slot = match load(store)? {
        Some((slot, old)) => {
            value.generation = old.generation;
            if value.encode()? == old.encode()? { return Ok(()); }
            value.generation = old.generation.checked_add(1).ok_or(StorageError::Exhausted)?;
            1-slot
        }
        None => { value.generation = 1; 0 }
    };
    let record = value.encode()?;
    store.write(slot,&record)?;
    if store.read(slot)? != record { return Err(StorageError::Io); }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Mem([[u8;RECORD_LEN];2],usize);
    impl SettingsSlots for Mem {
        fn read(&mut self,s:usize)->Result<[u8;RECORD_LEN],StorageError>{Ok(self.0[s])}
        fn write(&mut self,s:usize,b:&[u8;RECORD_LEN])->Result<(),StorageError>{self.0[s]=*b;self.1+=1;Ok(())}
    }
    fn settings()->Settings {
        let mut ssid=[0;32];ssid[..3].copy_from_slice(b"lab");
        Settings{wifi:WifiProfile{ssid,ssid_len:3,password:[0;63],password_len:0},volume:50,brightness:60,generation:0}
    }
    #[test] fn recovery_and_noop(){
        let mut m=Mem([[255;RECORD_LEN];2],0);
        let mut s=settings();
        save(&mut m,s).unwrap();save(&mut m,s).unwrap();assert_eq!(m.1,1);
        s.volume=80;save(&mut m,s).unwrap();
        assert_eq!(load(&mut m).unwrap().unwrap().1.volume,80);
        m.0[1][10]^=1;
        assert_eq!(load(&mut m).unwrap().unwrap().1.volume,50);
    }
    #[test] fn invalid_bounds(){
        let mut s=settings();s.wifi.ssid_len=33;assert!(s.encode().is_err());
    }
}

// A dedicated partition must be verified against the actual device layout
// before constructing this adapter. No default physical address is assumed.
pub trait FlashIo {
    fn capacity(&self) -> u32;
    fn erase_size(&self) -> u32;
    fn write_size(&self) -> u32;
    fn read(&mut self, offset:u32, out:&mut [u8]) -> Result<(),StorageError>;
    fn erase(&mut self, from:u32, to:u32) -> Result<(),StorageError>;
    fn program(&mut self, offset:u32, data:&[u8]) -> Result<(),StorageError>;
}
pub struct FlashSlots<F> { flash:F, base:u32, sector:u32 }
impl<F:FlashIo> FlashSlots<F> {
    pub fn new(flash:F, base:u32, partition_len:u32) -> Result<Self,StorageError> {
        let sector=flash.erase_size();
        let write=flash.write_size();
        if sector < RECORD_LEN as u32 || write==0 || sector%write!=0
            || RECORD_LEN as u32%write!=0 || base%sector!=0
            || sector.checked_mul(2).ok_or(StorageError::Invalid)? > partition_len
            || base.checked_add(partition_len).ok_or(StorageError::Invalid)? > flash.capacity() {
            return Err(StorageError::Invalid);
        }
        Ok(Self{flash,base,sector})
    }
    fn offset(&self,slot:usize)->Result<u32,StorageError>{
        if slot>1{return Err(StorageError::Invalid);}
        Ok(self.base+self.sector*slot as u32)
    }
}
impl<F:FlashIo> SettingsSlots for FlashSlots<F> {
    fn read(&mut self,slot:usize)->Result<[u8;RECORD_LEN],StorageError>{
        let offset=self.offset(slot)?;
        let mut b=[0;RECORD_LEN];
        self.flash.read(offset,&mut b)?;
        Ok(b)
    }
    fn write(&mut self,slot:usize,record:&[u8;RECORD_LEN])->Result<(),StorageError>{
        let offset=self.offset(slot)?;
        self.flash.erase(offset,offset+self.sector)?;
        self.flash.program(offset,record)
    }
}
#[cfg(test)]
mod flash_tests {
    use super::*;
    struct Fake([u8;512]);
    impl FlashIo for Fake {
        fn capacity(&self)->u32{512}
        fn erase_size(&self)->u32{256}
        fn write_size(&self)->u32{4}
        fn read(&mut self,o:u32,b:&mut[u8])->Result<(),StorageError>{
            b.copy_from_slice(&self.0[o as usize..o as usize+b.len()]);Ok(())
        }
        fn erase(&mut self,a:u32,b:u32)->Result<(),StorageError>{
            self.0[a as usize..b as usize].fill(255);Ok(())
        }
        fn program(&mut self,o:u32,b:&[u8])->Result<(),StorageError>{
            for (dst,src) in self.0[o as usize..o as usize+b.len()].iter_mut().zip(b){
                if *dst & *src != *src{return Err(StorageError::Io);}
                *dst &= *src;
            }Ok(())
        }
    }
    #[test] fn independent_erase_and_bounds(){
        assert!(FlashSlots::new(Fake([255;512]),1,511).is_err());
        assert!(FlashSlots::new(Fake([255;512]),0,256).is_err());
        let mut s=FlashSlots::new(Fake([255;512]),0,512).unwrap();
        s.write(0,&[0;RECORD_LEN]).unwrap();
        s.write(1,&[42;RECORD_LEN]).unwrap();
        assert_eq!(s.read(0).unwrap(),[0;RECORD_LEN]);
        assert_eq!(s.read(1).unwrap(),[42;RECORD_LEN]);
        assert!(s.read(2).is_err());
    }
}

// CoreS3 official pin map: https://docs.m5stack.com/en/core/CoreS3
pub mod sd_bus {
    pub const MOSI: u8 = 37;
    pub const SCK: u8 = 36;
    pub const MISO: u8 = 35;
    pub const SD_CS: u8 = 4;
    pub const LCD_CS: u8 = 3;
    pub const LCD_DC: u8 = 35;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Owner { Idle, Display, Sd, Fault }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum BusError { Busy, Hardware }
    /// Adapter must complete DMA, deassert both CS lines before changing
    /// GPIO35 direction, and configure SPI speed for the selected device.
    pub trait Hardware {
        fn idle(&mut self) -> Result<(), BusError>;
        fn display_mode(&mut self) -> Result<(), BusError>;
        fn sd_mode(&mut self) -> Result<(), BusError>;
    }
    pub struct SharedBus<H> { hardware: H, owner: Owner }
    impl<H: Hardware> SharedBus<H> {
        pub fn new(mut hardware: H) -> Result<Self, BusError> {
            hardware.idle()?;
            Ok(Self {hardware, owner: Owner::Idle})
        }
        pub fn owner(&self) -> Owner { self.owner }
        pub fn with_device<T>(&mut self, owner: Owner, f: impl FnOnce(&mut H)->Result<T,BusError>) -> Result<T,BusError> {
            if self.owner != Owner::Idle || !matches!(owner,Owner::Display|Owner::Sd) {
                return Err(BusError::Busy);
            }
            let setup = match owner {
                Owner::Display => self.hardware.display_mode(),
                Owner::Sd => self.hardware.sd_mode(),
                _ => unreachable!(),
            };
            if setup.is_err() {
                let _ = self.hardware.idle();
                self.owner = Owner::Fault;
                return Err(BusError::Hardware);
            }
            self.owner = owner;
            let result = f(&mut self.hardware);
            if self.hardware.idle().is_err() {
                self.owner = Owner::Fault;
                return Err(BusError::Hardware);
            }
            self.owner = Owner::Idle;
            result
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        struct Mock { mode: Owner, fail_idle: bool }
        impl Hardware for Mock {
            fn idle(&mut self)->Result<(),BusError>{
                if self.fail_idle{return Err(BusError::Hardware)}
                self.mode=Owner::Idle;Ok(())
            }
            fn display_mode(&mut self)->Result<(),BusError>{assert_eq!(self.mode,Owner::Idle);self.mode=Owner::Display;Ok(())}
            fn sd_mode(&mut self)->Result<(),BusError>{assert_eq!(self.mode,Owner::Idle);self.mode=Owner::Sd;Ok(())}
        }
        #[test] fn switches_and_releases_on_error(){
            let mut b=SharedBus::new(Mock{mode:Owner::Idle,fail_idle:false}).unwrap();
            assert_eq!(b.with_device(Owner::Sd,|h|{assert_eq!(h.mode,Owner::Sd);Err::<(),_>(BusError::Hardware)}),Err(BusError::Hardware));
            assert_eq!(b.owner(),Owner::Idle);
            b.with_device(Owner::Display,|h|{assert_eq!(h.mode,Owner::Display);Ok(())}).unwrap();
        }
        #[test] fn failed_cleanup_latches(){
            let mut b=SharedBus::new(Mock{mode:Owner::Idle,fail_idle:false}).unwrap();
            assert!(b.with_device(Owner::Sd,|h|{h.fail_idle=true;Ok(())}).is_err());
            assert_eq!(b.owner(),Owner::Fault);
            assert_eq!(b.with_device(Owner::Display,|_|Ok(())),Err(BusError::Busy));
        }
    }
}

pub mod sdcard;
