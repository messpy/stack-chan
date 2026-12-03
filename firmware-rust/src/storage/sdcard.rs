//! SD SPI protocol with block reads and explicit single-block writes. Transport must enforce SPI timing and deadlines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error { Io, Timeout, Response, Unsupported, Address, Crc, AlreadyExists }
pub trait Spi {
    fn select(&mut self, active: bool) -> Result<(), Error>;
    fn transfer(&mut self, byte: u8) -> Result<u8, Error>;
    fn read_bytes(&mut self, data: &mut [u8]) -> Result<(), Error> {
        for byte in data { *byte = self.transfer(0xff)?; }
        Ok(())
    }
    fn write_bytes(&mut self, data: &[u8]) -> Result<(), Error> {
        for &byte in data { self.transfer(byte)?; }
        Ok(())
    }
    fn write_wait_expired(&self) -> bool { false }
    fn data_wait_expired(&self) -> bool { false }
    fn delay_ms(&mut self, ms: u32);
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addressing { Byte, Block }
pub struct Card { addressing: Addressing }
fn command_crc(bytes: &[u8]) -> u8 {
    let mut crc=0u8;
    for &b in bytes {
        let mut d=b;
        for _ in 0..8 {
            crc <<= 1;
            if (d ^ crc) & 0x80 != 0 { crc ^= 0x09; }
            d <<= 1;
        }
    }
    (crc << 1) | 1
}
fn data_crc(bytes: &[u8]) -> u16 {
    let mut crc=0u16;
    for &b in bytes {
        crc ^= u16::from(b)<<8;
        for _ in 0..8 { crc=if crc&0x8000!=0 {(crc<<1)^0x1021} else {crc<<1}; }
    }
    crc
}
fn transaction<T>(spi: &mut impl Spi, f: impl FnOnce(&mut dyn Spi)->Result<T,Error>) -> Result<T,Error> {
    spi.select(true)?;
    let result=f(spi);
    spi.select(false)?;
    spi.transfer(0xff)?;
    result
}
fn command(spi: &mut dyn Spi, cmd:u8,arg:u32)->Result<u8,Error>{
    let a=arg.to_be_bytes();
    let mut packet=[0x40|cmd,a[0],a[1],a[2],a[3],0];
    packet[5]=command_crc(&packet[..5]);
    spi.transfer(0xff)?;
    for b in packet {spi.transfer(b)?;}
    for _ in 0..8 {let r=spi.transfer(0xff)?;if r&0x80==0{return Ok(r)}}
    Err(Error::Timeout)
}
fn simple(spi:&mut impl Spi,cmd:u8,arg:u32)->Result<u8,Error>{
    transaction(spi,|s|command(s,cmd,arg))
}
impl Card {
    /// Start at <=400 kHz. Caller may increase clock after success.
    /// Supports SD v2 only; does not issue write or erase commands.
    pub fn init(spi:&mut impl Spi)->Result<Self,Error>{
        spi.select(false)?;
        spi.delay_ms(10);
        for _ in 0..10 {spi.transfer(0xff)?;}
        let mut idle=false;
        for _ in 0..10 {if simple(spi,0,0)?==1 {idle=true;break} spi.delay_ms(10);}
        if !idle{return Err(Error::Timeout)}
        transaction(spi,|s|{
            if command(s,8,0x1aa)?!=1{return Err(Error::Unsupported)}
            let mut r=[0;4];for b in &mut r{*b=s.transfer(0xff)?;}
            if r[2]!=1||r[3]!=0xaa{return Err(Error::Unsupported)} Ok(())
        })?;
        let mut ready=false;
        for _ in 0..100 {
            if simple(spi,55,0)?!=1{return Err(Error::Response)}
            match simple(spi,41,0x40000000)?{0=>{ready=true;break},1=>{},_=>return Err(Error::Response)}
            spi.delay_ms(10);
        }
        if !ready{return Err(Error::Timeout)}
        let ocr=transaction(spi,|s|{
            if command(s,58,0)?!=0{return Err(Error::Response)}
            let mut r=[0;4];for b in &mut r{*b=s.transfer(0xff)?;} Ok(u32::from_be_bytes(r))
        })?;
        if ocr&0x80000000==0||ocr&0x00ff8000==0{return Err(Error::Unsupported)}
        let addressing=if ocr&0x40000000!=0{Addressing::Block}else{
            if simple(spi,16,512)?!=0{return Err(Error::Response)} Addressing::Byte
        };
        Ok(Self{addressing})
    }
    pub fn addressing(&self)->Addressing{self.addressing}
    fn argument(&self,lba:u32)->Result<u32,Error>{
        match self.addressing{Addressing::Block=>Ok(lba),Addressing::Byte=>lba.checked_mul(512).ok_or(Error::Address)}
    }
    pub fn read_block(&self,spi:&mut impl Spi,lba:u32,out:&mut [u8;512])->Result<(),Error>{
        let arg=self.argument(lba)?;
        transaction(spi,|s|{
            if command(s,17,arg)?!=0{return Err(Error::Response)}
            let mut token=false;
            for _ in 0..10000 {
                if s.data_wait_expired() { return Err(Error::Timeout); }
                match s.transfer(0xff)?{0xfe=>{token=true;break},0xff=>{},_=>return Err(Error::Response)}
            }
            if !token{return Err(Error::Timeout)}
            s.read_bytes(out)?;
            let crc=u16::from_be_bytes([s.transfer(0xff)?,s.transfer(0xff)?]);
            if data_crc(out)!=crc{return Err(Error::Crc)} Ok(())
        })
    }
    pub fn read_cid(&self, spi: &mut impl Spi) -> Result<[u8; 16], Error> {
        transaction(spi, |s| {
            if command(s, 10, 0)? != 0 { return Err(Error::Response); }
            for _ in 0..10000 {
                if s.data_wait_expired() { return Err(Error::Timeout); }
                match s.transfer(0xff)? {
                    0xff => {}
                    0xfe => {
                        let mut cid = [0; 16];
                        s.read_bytes(&mut cid)?;
                        let crc = u16::from_be_bytes([s.transfer(0xff)?, s.transfer(0xff)?]);
                        if data_crc(&cid) != crc { return Err(Error::Crc); }
                        return Ok(cid);
                    }
                    _ => return Err(Error::Response),
                }
            }
            Err(Error::Timeout)
        })
    }

    pub fn write_block(&self, spi: &mut impl Spi, lba: u32, data: &[u8; 512]) -> Result<(), Error> {
        let arg = self.argument(lba)?;
        transaction(spi, |s| {
            if command(s, 24, arg)? != 0 { return Err(Error::Response); }
            s.transfer(0xff)?;
            s.transfer(0xfe)?;
            s.write_bytes(data)?;
            s.write_bytes(&data_crc(data).to_be_bytes())?;
            let mut accepted = false;
            for _ in 0..8 {
                match s.transfer(0xff)? {
                    0xff => {}
                    response if response & 0x1f == 0x05 => { accepted = true; break; }
                    _ => return Err(Error::Response),
                }
            }
            if !accepted { return Err(Error::Timeout); }
            for _ in 0..250_000 {
                if s.write_wait_expired() { return Err(Error::Timeout); }
                if s.transfer(0xff)? == 0xff { return Ok(()); }
            }
            Err(Error::Timeout)
        })?;
        transaction(spi, |s| {
            let status = command(s, 13, 0)?;
            if status == 0 && s.transfer(0xff)? == 0 { Ok(()) } else { Err(Error::Response) }
        })
    }

}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn crc_vectors(){
        assert_eq!(command_crc(&[0x40,0,0,0,0]),0x95);
        assert_eq!(command_crc(&[0x48,0,0,1,0xaa]),0x87);
        assert_eq!(data_crc(b"123456789"),0x31c3);
    }
    struct WriteCard {
        active: bool,
        transaction: usize,
        byte: usize,
        reject: bool,
        expire: bool,
        writes: [usize; 2],
        crc: [u8; 2],
        command: [u8; 2],
    }
    impl WriteCard {
        fn new() -> Self {
            Self { active: false, transaction: 0, byte: 0, reject: false, expire: false,
                writes: [0; 2], crc: [0; 2], command: [0; 2] }
        }
    }
    impl Spi for WriteCard {
        fn select(&mut self, active: bool) -> Result<(), Error> {
            if active { self.transaction += 1; self.byte = 0; }
            self.active = active;
            Ok(())
        }
        fn transfer(&mut self, sent: u8) -> Result<u8, Error> {
            if !self.active { return Ok(0xff); }
            let byte = self.byte;
            self.byte += 1;
            if byte == 1 { self.command[self.transaction - 1] = sent; }
            Ok(match (self.transaction, byte) {
                (_, 7) | (2, 8) | (1, 11) => 0,
                (1, 10) if self.reject => 0x0b,
                (1, 10) => 0x05,
                _ => 0xff,
            })
        }
        fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), Error> {
            if self.writes[0] == 0 { self.writes[0] = bytes.len(); }
            else { self.writes[1] = bytes.len(); self.crc.copy_from_slice(bytes); }
            Ok(())
        }
        fn write_wait_expired(&self) -> bool { self.expire }
        fn delay_ms(&mut self, _: u32) {}
    }
    #[test]
    fn single_block_write_checks_crc_response_busy_and_status() {
        let card = Card { addressing: Addressing::Block };
        let data = [42; 512];
        let mut spi = WriteCard::new();
        assert_eq!(card.write_block(&mut spi, 17, &data), Ok(()));
        assert_eq!(spi.command, [0x40 | 24, 0x40 | 13]);
        assert_eq!(spi.writes, [512, 2]);
        assert_eq!(spi.crc, data_crc(&data).to_be_bytes());
        assert!(!spi.active);

        let mut rejected = WriteCard::new();
        rejected.reject = true;
        assert_eq!(card.write_block(&mut rejected, 17, &data), Err(Error::Response));
        assert!(!rejected.active);
        let mut busy = WriteCard::new();
        busy.expire = true;
        assert_eq!(card.write_block(&mut busy, 17, &data), Err(Error::Timeout));
        assert!(!busy.active);
    }

    #[test] fn addressing(){
        assert_eq!(Card{addressing:Addressing::Block}.argument(7),Ok(7));
        assert_eq!(Card{addressing:Addressing::Byte}.argument(7),Ok(3584));
        assert_eq!(Card{addressing:Addressing::Byte}.argument(u32::MAX),Err(Error::Address));
    }
}

fn le16(b:&[u8],i:usize)->u16{u16::from_le_bytes([b[i],b[i+1]])}
fn le32(b:&[u8],i:usize)->u32{u32::from_le_bytes([b[i],b[i+1],b[i+2],b[i+3]])}
/// Conservative FAT32 boot-sector recognition, not a filesystem mount.
pub fn fat32_boot_sector(b:&[u8;512])->bool{
    if b[510..]!=[0x55,0xaa]||!matches!(b[0],0xeb|0xe9)||le16(b,11)!=512{return false;}
    let cluster=u32::from(b[13]);let reserved=u32::from(le16(b,14));let fats=u32::from(b[16]);let total=le32(b,32);let fat=le32(b,36);
    if cluster==0||cluster>128||!cluster.is_power_of_two()||reserved==0||!(1..=2).contains(&fats)||le16(b,17)!=0||le16(b,19)!=0||le16(b,22)!=0||fat==0{return false;}
    let Some(overhead)=fat.checked_mul(fats).and_then(|n|n.checked_add(reserved))else{return false;};
    let Some(data)=total.checked_sub(overhead)else{return false;};
    let count=data/cluster;let root=le32(b,44);
    (65_525..0x0fff_fff5).contains(&count)&&root>=2&&root<count+2&&u64::from(fat)*128>=u64::from(count)+2
}
/// Find only the first conventional FAT32 MBR entry. No GPT or arbitrary probing.
pub fn fat32_partition(b:&[u8;512])->Option<u32>{
    if b[510..]!=[0x55,0xaa]{return None;}
    for p in b[446..510].chunks_exact(16){
        if matches!(p[0],0|0x80)&&matches!(p[4],0x0b|0x0c){
            let start=le32(p,8);let len=le32(p,12);
            if start>0&&len>0&&start.checked_add(len).is_some(){return Some(start);}
        }
    }None
}
#[cfg(test)]mod fat_tests{
    use super::*;
    #[test]fn recognizes_only_bounded_geometry(){
        let mut b=[0;512];b[0]=0xeb;b[510..].copy_from_slice(&[0x55,0xaa]);
        b[11..13].copy_from_slice(&512u16.to_le_bytes());b[13]=8;b[14..16].copy_from_slice(&32u16.to_le_bytes());b[16]=2;
        b[32..36].copy_from_slice(&1_000_000u32.to_le_bytes());b[36..40].copy_from_slice(&1024u32.to_le_bytes());b[44..48].copy_from_slice(&2u32.to_le_bytes());
        assert!(fat32_boot_sector(&b));b[13]=3;assert!(!fat32_boot_sector(&b));
        let mut m=[0;512];m[510..].copy_from_slice(&[0x55,0xaa]);m[450]=0x0c;m[454..458].copy_from_slice(&2048u32.to_le_bytes());m[458..462].copy_from_slice(&1_000_000u32.to_le_bytes());assert_eq!(fat32_partition(&m),Some(2048));
    }
}
