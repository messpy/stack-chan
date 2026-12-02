//! Versioned multi-profile settings, independent of physical flash driver.
use super::{crc32, FlashIo, StorageError, WifiProfile};
use crate::network::profiles::{Profiles, MAX_PROFILES};

pub const LEN: usize = 500;
// Bounded value snapshot; all fields are Copy. No heap or hardware ownership.
#[derive(Clone, Copy)]
pub struct Settings {
    pub profiles: Profiles,
    pub volume: u8,
    pub brightness: u8,
    pub generation: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self { profiles: Profiles::new(), volume: 50, brightness: 60, generation: 0 }
    }
}
impl Settings {
    pub fn encode(&self) -> Result<[u8; LEN], StorageError> {
        if self.volume > 100 || self.brightness > 100 { return Err(StorageError::Invalid); }
        let mut b = [0; LEN];
        b[..4].copy_from_slice(b"SCS2");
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
        let crc = crc32(&b[..496]);
        b[496..].copy_from_slice(&crc.to_le_bytes());
        Ok(b)
    }
    pub fn decode(b: &[u8; LEN]) -> Result<Self, StorageError> {
        if &b[..4] != b"SCS2" || crc32(&b[..496]) != u32::from_le_bytes(b[496..].try_into().map_err(|_|StorageError::Invalid)?)
            || b[8]>100 || b[9]>100 || usize::from(b[10])>MAX_PROFILES { return Err(StorageError::Invalid); }
        let mut s = Self { volume:b[8], brightness:b[9], generation:u32::from_le_bytes(b[4..8].try_into().map_err(|_|StorageError::Invalid)?), ..Self::default() };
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
    fn read(&mut self,slot:u32)->Result<Option<Settings>,StorageError>{
        let mut b=[0;LEN];
        self.flash.read(self.base+slot*self.sector,&mut b)?;
        Ok(Settings::decode(&b).ok())
    }
    pub fn load(&mut self)->Result<Option<(u32,Settings)>,StorageError>{
        let a=self.read(0)?;
        let b=self.read(1)?;
        Ok(match(a,b){
            (Some(a),Some(b)) if b.generation>a.generation=>Some((1,b)),
            (Some(a),_)=>Some((0,a)),
            (_,Some(b))=>Some((1,b)),
            _=>None,
        })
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
