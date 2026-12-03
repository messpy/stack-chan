//! Versioned multi-profile settings, independent of physical flash driver.
use super::{crc32, FlashIo, StorageError, WifiProfile};
use crate::network::profiles::{Profiles, MAX_PROFILES};

pub const LEGACY_LEN:usize=500;
const PATH_START: usize = 640;
const PATH_SLOT: usize = 97;
const CRC_AT: usize = PATH_START + (2 + CAPACITY) * PATH_SLOT + 2;
pub const LEN: usize = CRC_AT + 4;
use crate::audio::sound_path::SoundPath;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundFiles {
    pub alarm: Option<SoundPath>,
    pub timer: Option<SoundPath>,
    pub reservations: [Option<SoundPath>; CAPACITY],
}
use crate::apps::reminder::{Sounds,Tone,SavedAlarm,CAPACITY};
// Bounded value snapshot; all fields are Copy. No heap or hardware ownership.
#[derive(Clone, Copy)]
pub struct Settings {
    pub profiles: Profiles,
    pub volume: u8,
    pub brightness: u8,
    pub generation: u32,
    pub sounds:Sounds,
    pub files: SoundFiles,
    pub alarms:[Option<SavedAlarm>;CAPACITY],
    pub wifi_configured:bool,
    pub appearance:crate::power::idle::Appearance,
}
impl Default for Settings {
    fn default() -> Self {
        Self { profiles: Profiles::new(), volume: 50, brightness: 60, generation: 0, sounds:Sounds::new(), files:SoundFiles::default(), alarms:[None;CAPACITY],wifi_configured:false,appearance:crate::power::idle::Appearance::defaults() }
    }
}
impl Settings {
    pub fn encode(&self) -> Result<[u8; LEN], StorageError> {
        if self.volume > 100 || self.brightness > 100 || !self.appearance.valid() { return Err(StorageError::Invalid); }
        let mut b = [0; LEN];
        b[..4].copy_from_slice(b"SCS6");
        b[4..8].copy_from_slice(&self.generation.to_le_bytes());
        b[8] = self.volume;
        b[9] = self.brightness;
        for (i,p) in self.profiles.iter().enumerate() {
            let o = 11 + i * 97;
            b[10] += 1;
            b[o] = p.ssid_len;
            b[o+1] = p.password_len;
            b[o+2..o+34].copy_from_slice(&p.ssid);
            b[o+34..o+97].copy_from_slice(&p.password);
        }
        b[496]=self.sounds.timer as u8;
        b[497]=self.sounds.alarm as u8;
        b[498]=u8::from(self.wifi_configured);
        for (i,r) in self.alarms.iter().enumerate(){if let Some(a)=r{
            if !a.valid(){return Err(StorageError::Invalid);}
            let o=512+i*12;b[o]=1;b[o+1]=a.hour;b[o+2]=a.minute;b[o+3]=u8::from(a.daily);b[o+4..o+12].copy_from_slice(&a.due.to_le_bytes());
        }}
        b[608..612].copy_from_slice(&self.appearance.drowsy_seconds.to_le_bytes());
        b[612..616].copy_from_slice(&self.appearance.sleep_seconds.to_le_bytes());
        b[616]=u8::from(self.appearance.status_bar);
        if self.files.reservations.iter().zip(&self.alarms)
            .any(|(path, alarm)| path.is_some() && alarm.is_none()) {
            return Err(StorageError::Invalid);
        }
        for (slot, path) in b[PATH_START..CRC_AT].chunks_exact_mut(PATH_SLOT)
            .zip([self.files.alarm, self.files.timer].into_iter().chain(self.files.reservations))
        {
            if let Some(path) = path {
                let bytes = path.as_str().as_bytes();
                slot[0] = bytes.len() as u8;
                slot[1..1 + bytes.len()].copy_from_slice(bytes);
            }
        }
        let crc = crc32(&b[..CRC_AT]);
        b[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
        Ok(b)
    }
    pub fn decode(b: &[u8; LEN]) -> Result<Self, StorageError> {
        let legacy=&b[..4]==b"SCS2";
        let current = &b[..4] == b"SCS6";
        let valid=if current { crc32(&b[..CRC_AT]) == u32::from_le_bytes(b[CRC_AT..].try_into().map_err(|_|StorageError::Invalid)?) }
            else if legacy{crc32(&b[..496])==u32::from_le_bytes(b[496..500].try_into().map_err(|_|StorageError::Invalid)?)}
            else if &b[..4]==b"SCS3"{crc32(&b[..508])==u32::from_le_bytes(b[508..512].try_into().map_err(|_|StorageError::Invalid)?)}
            else{matches!(&b[..4],b"SCS4"|b"SCS5")&&crc32(&b[..636])==u32::from_le_bytes(b[636..640].try_into().map_err(|_|StorageError::Invalid)?)};
        if !valid||b[8]>100||b[9]>100||usize::from(b[10])>MAX_PROFILES{return Err(StorageError::Invalid);}
        let mut s = Self { volume:b[8], brightness:b[9], generation:u32::from_le_bytes(b[4..8].try_into().map_err(|_|StorageError::Invalid)?), ..Self::default() };
        if !legacy{s.sounds=Sounds{timer:Tone::from_u8(b[496]).ok_or(StorageError::Invalid)?,alarm:Tone::from_u8(b[497]).ok_or(StorageError::Invalid)?};}
        if current || matches!(&b[..4],b"SCS4"|b"SCS5"){
            if b[498]>1{return Err(StorageError::Invalid);}s.wifi_configured=b[498]==1;
            for i in 0..CAPACITY{let o=512+i*12;match b[o]{
                0=>{if b[o+1..o+12].iter().any(|&v|v!=0){return Err(StorageError::Invalid);}},
                1=>{let a=SavedAlarm{hour:b[o+1],minute:b[o+2],daily:b[o+3]==1,due:i64::from_le_bytes(b[o+4..o+12].try_into().map_err(|_|StorageError::Invalid)?)};if b[o+3]>1||!a.valid(){return Err(StorageError::Invalid);}s.alarms[i]=Some(a);},
                _=>return Err(StorageError::Invalid),
            }}
        }else{s.wifi_configured=b[10]>0;}
        if current || &b[..4]==b"SCS5"{
            let a=crate::power::idle::Appearance{drowsy_seconds:u32::from_le_bytes(b[608..612].try_into().map_err(|_|StorageError::Invalid)?),sleep_seconds:u32::from_le_bytes(b[612..616].try_into().map_err(|_|StorageError::Invalid)?),status_bar:b[616]==1};
            if b[616]>1||!a.valid(){return Err(StorageError::Invalid);}s.appearance=a;
        }
        if current {
            let mut slots = b[PATH_START..CRC_AT].chunks_exact(PATH_SLOT);
            let mut path = || -> Result<Option<SoundPath>, StorageError> {
                let slot = slots.next().ok_or(StorageError::Invalid)?;
                let length = usize::from(slot[0]);
                if length == 0 { return Ok(None); }
                let bytes = slot.get(1..1 + length).ok_or(StorageError::Invalid)?;
                let value = core::str::from_utf8(bytes).map_err(|_| StorageError::Invalid)?;
                SoundPath::parse(value).map(Some).ok_or(StorageError::Invalid)
            };
            s.files.alarm = path()?;
            s.files.timer = path()?;
            for (file, alarm) in s.files.reservations.iter_mut().zip(&s.alarms) {
                *file = path()?;
                if file.is_some() && alarm.is_none() { return Err(StorageError::Invalid); }
            }
        }
        for i in 0..usize::from(b[10]) {
            let o=11+i*97;
            let p=WifiProfile { ssid_len:b[o], password_len:b[o+1],
                ssid:b[o+2..o+34].try_into().map_err(|_|StorageError::Invalid)?,
                password:b[o+34..o+97].try_into().map_err(|_|StorageError::Invalid)? };
            s.profiles.upsert(p)?;
        }
        if s.profiles.iter().count()!=usize::from(b[10]) {return Err(StorageError::Invalid);}
        Ok(s)
    }
}
// Distinguish factory-erased records from damaged or unsupported records.
enum Slot { Empty, Valid(Settings), Invalid }
pub struct Store<F> { flash:F, base:u32, sector:u32 }
impl<F:FlashIo> Store<F> {
    pub fn new(flash:F, base:u32, partition_len:u32)->Result<Self,StorageError>{
        let sector=flash.erase_size();
        let write=flash.write_size();
        if sector<LEN as u32 || write==0 || sector%write!=0 || LEN as u32%write!=0 || base%sector!=0
            || sector.checked_mul(2).ok_or(StorageError::Invalid)?>partition_len
            || base.checked_add(partition_len).ok_or(StorageError::Invalid)?>flash.capacity() {
            return Err(StorageError::Invalid);
        }
        Ok(Self{flash,base,sector})
    }
    fn erased_range(&mut self, mut offset: u32, end: u32) -> Result<bool, StorageError> {
        let mut block = [0; 128];
        while offset < end {
            let count = (end - offset).min(block.len() as u32) as usize;
            self.flash.read(offset, &mut block[..count])?;
            if block[..count].iter().any(|&byte| byte != 0xff) {
                return Ok(false);
            }
            offset += count as u32;
        }
        Ok(true)
    }

    fn read(&mut self,slot:u32)->Result<Slot,StorageError>{
        let mut b=[0;LEN];
        let offset = self.base + slot * self.sector;
        self.flash.read(offset, &mut b)?;
        if b.iter().all(|&byte| byte == 0xff) {
            return if self.erased_range(offset + LEN as u32, offset + self.sector)? {
                Ok(Slot::Empty)
            } else {
                Ok(Slot::Invalid)
            };
        }
        Ok(match Settings::decode(&b){
            Ok(s)=>Slot::Valid(s),
            Err(_)=>Slot::Invalid,
        })
    }
    pub fn load(&mut self)->Result<Option<(u32,Settings)>,StorageError>{
        let a=self.read(0)?;
        let b=self.read(1)?;
        match(a,b){
            (Slot::Valid(a),Slot::Valid(b)) if b.generation>a.generation=>Ok(Some((1,b))),
            (Slot::Valid(a),_)=>Ok(Some((0,a))),
            (_,Slot::Valid(b))=>Ok(Some((1,b))),
            (Slot::Empty,Slot::Empty)=>Ok(None),
            // Never silently overwrite a damaged or unknown settings format.
            _=>Err(StorageError::Invalid),
        }
    }
    pub fn save(&mut self,mut s:Settings)->Result<(),StorageError>{
        let slot=match self.load()?{
            Some((slot,old))=>{
                s.generation=old.generation;
                if s.encode()?==old.encode()?{return Ok(());}
                s.generation=s.generation.checked_add(1).ok_or(StorageError::Exhausted)?;
                1-slot
            },
            None=>{s.generation=1;0}
        };
        let b=s.encode()?;
        let o=self.base+slot*self.sector;
        // A valid journal in the other slot does not authorize erasing
        // unrelated bytes in the destination sector.
        let mut magic = [0; 4];
        self.flash.read(o, &mut magic)?;
        if (magic == [0xff; 4] && !self.erased_range(o, o + self.sector)?)
            || (magic != [0xff; 4] && (!matches!(&magic, b"SCS2" | b"SCS3" | b"SCS4" | b"SCS5" | b"SCS6")
                || !self.erased_range(o + LEN as u32, o + self.sector)?))
        {
            return Err(StorageError::Invalid);
        }
        self.flash.erase(o,o+self.sector)?;
        self.flash.program(o,&b)?;
        let mut check=[0;LEN];
        self.flash.read(o,&mut check)?;
        if check!=b{return Err(StorageError::Io);}
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct MockFlash {
        bytes:[u8;4096],
        erases:u32,
        fail_after:Option<usize>,
    }
    impl MockFlash {
        fn new()->Self{Self{bytes:[0xff;4096],erases:0,fail_after:None}}
    }
    impl FlashIo for MockFlash {
        fn capacity(&self)->u32{4096}
        fn erase_size(&self)->u32{2048}
        fn write_size(&self)->u32{4}
        fn read(&mut self,o:u32,b:&mut[u8])->Result<(),StorageError>{
            b.copy_from_slice(&self.bytes[o as usize..o as usize+b.len()]);Ok(())
        }
        fn erase(&mut self,a:u32,b:u32)->Result<(),StorageError>{
            self.bytes[a as usize..b as usize].fill(0xff);self.erases+=1;Ok(())
        }
        fn program(&mut self,o:u32,b:&[u8])->Result<(),StorageError>{
            let n=self.fail_after.take().unwrap_or(b.len()).min(b.len());
            for (dst,src) in self.bytes[o as usize..o as usize+n].iter_mut().zip(&b[..n]){
                if *dst & *src != *src{return Err(StorageError::Io);}
                *dst &= *src;
            }
            if n!=b.len(){return Err(StorageError::Io);} Ok(())
        }
    }
    #[test] fn interrupted_update_preserves_previous_record(){
        let mut s=Store::new(MockFlash::new(),0,4096).unwrap();
        assert!(s.load().unwrap().is_none());
        let mut v=Settings::default();
        s.save(v).unwrap();
        s.save(v).unwrap();
        assert_eq!(s.flash.erases,1);
        v.volume=80;
        s.flash.fail_after=Some(32);
        assert_eq!(s.save(v),Err(StorageError::Io));
        assert_eq!(s.load().unwrap().unwrap().1.volume,50);
        s.save(v).unwrap();
        let (_,loaded)=s.load().unwrap().unwrap();
        assert_eq!(loaded.volume,80);
        assert_eq!(loaded.generation,2);
    }
    #[test] fn no_valid_record_blocks_erase(){
        let mut flash=MockFlash::new();
        flash.bytes[0]=0;
        let mut s=Store::new(flash,0,4096).unwrap();
        assert!(matches!(s.load(),Err(StorageError::Invalid)));
        assert_eq!(s.save(Settings::default()),Err(StorageError::Invalid));
        assert_eq!(s.flash.erases,0);
    }
    #[test]
    fn blank_prefix_and_foreign_suffix_cannot_be_initialized() {
        let mut flash = MockFlash::new();
        flash.bytes[2047] = 0;
        let mut store = Store::new(flash, 0, 4096).unwrap();
        assert!(matches!(store.load(), Err(StorageError::Invalid)));
        assert_eq!(store.save(Settings::default()), Err(StorageError::Invalid));
        assert_eq!(store.flash.erases, 0);
    }

    #[test]
    fn legacy_record_migrates_only_on_explicit_save_and_preserves_original() {
        let mut flash = MockFlash::new();
        let mut encoded = Settings::default().encode().unwrap();
        encoded[..4].copy_from_slice(b"SCS5");
        encoded[8] = 71;
        let crc = crc32(&encoded[..636]);
        encoded[636..640].copy_from_slice(&crc.to_le_bytes());
        flash.bytes[..640].copy_from_slice(&encoded[..640]);
        let original: [u8; 2048] = flash.bytes[..2048].try_into().unwrap();
        let mut store = Store::new(flash, 0, 4096).unwrap();
        let (_, mut settings) = store.load().unwrap().unwrap();
        assert_eq!(settings.volume, 71);
        assert_eq!(store.flash.erases, 0);
        store.flash.bytes[4095] = 0;
        settings.volume = 60;
        assert_eq!(store.save(settings), Err(StorageError::Invalid));
        assert_eq!(store.flash.erases, 0);
        store.flash.bytes[4095] = 0xff;
        store.save(settings).unwrap();
        assert_eq!(store.flash.bytes[..2048], original);
        assert_eq!(store.load().unwrap().unwrap().1.volume, 60);
    }

    #[test] fn settings_snapshot_is_independent(){
        let mut original=Settings::default();
        crate::network::profiles::apply_web_change(&mut original.profiles,"lab\npassword123",false).unwrap();
        let mut staged=original;
        staged.volume=80;
        crate::network::profiles::apply_web_change(&mut staged.profiles,"lab",true).unwrap();
        assert_eq!(original.volume,50);
        assert_eq!(original.profiles.iter().count(),1);
        assert_eq!(staged.profiles.iter().count(),0);
    }
    #[test] fn legacy_migration_and_tones(){
        let mut s=Settings::default();s.sounds.select(None,Tone::High);
        let b=s.encode().unwrap();assert_eq!(Settings::decode(&b).unwrap().sounds,s.sounds);
        let mut old=[0xff;LEN];old[..496].copy_from_slice(&b[..496]);old[..4].copy_from_slice(b"SCS2");
        let crc=crc32(&old[..496]);old[496..500].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(Settings::decode(&old).unwrap().sounds,Sounds::new());
    }
    #[test] fn alarms_and_explicit_empty_wifi_roundtrip(){
        let mut s=Settings::default();s.wifi_configured=true;
        let mut scheduler=crate::apps::reminder::Scheduler::new();
        scheduler.alarm(1_800_000_000_000,7,0,true).unwrap();s.alarms=scheduler.saved_alarms();
        s.files.alarm = SoundPath::parse("/sd/朝.wav");
        s.files.timer = SoundPath::parse("/sd/timer.wav");
        s.files.reservations[0] = SoundPath::parse("/sd/個別.wav");
        let d=Settings::decode(&s.encode().unwrap()).unwrap();assert_eq!(d.alarms,s.alarms);assert!(d.wifi_configured);
        assert_eq!(d.files, s.files);
        s.alarms[0] = None;
        assert!(matches!(s.encode(), Err(StorageError::Invalid)));
    }
    #[test] fn appearance_roundtrip_and_scs4_defaults(){
        let mut s=Settings::default();s.appearance=crate::power::idle::Appearance{drowsy_seconds:30,sleep_seconds:90,status_bar:false};
        let mut b=s.encode().unwrap();assert_eq!(Settings::decode(&b).unwrap().appearance,s.appearance);
        b[..4].copy_from_slice(b"SCS4");b[608..636].fill(0);let crc=crc32(&b[..636]);b[636..640].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(Settings::decode(&b).unwrap().appearance,crate::power::idle::Appearance::defaults());
    }
    #[test] fn empty_and_full(){
        let mut s=Settings::default();
        assert_eq!(Settings::decode(&s.encode().unwrap()).unwrap().profiles.iter().count(),0);
        for i in 0..5 {
            let mut ssid=[0;32];ssid[0]=b'a'+i;
            s.profiles.upsert(WifiProfile{ssid,ssid_len:1,password:[0;63],password_len:0}).unwrap();
        }
        let mut b=s.encode().unwrap();
        assert_eq!(Settings::decode(&b).unwrap().profiles.iter().count(),5);
        b[20]^=1;
        assert!(Settings::decode(&b).is_err());
    }
}
