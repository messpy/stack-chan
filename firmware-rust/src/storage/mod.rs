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
