//! Bounded read-only FAT32 file access. The hardware adapter owns SPI and
//! must release it between sectors. Rename planning prepares a sector update
//! without writing or allocating.
use super::sdcard::{self,Error};
pub trait Blocks {
    fn read(&mut self,lba:u32,out:&mut [u8;512])->Result<(),Error>;
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Volume {base:u32,fat:u32,data:u32,end:u32,clusters:u32,spc:u32,root:u32}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct File {pub first:u32,pub size:u32}
fn le16(b:&[u8],i:usize)->u16{u16::from_le_bytes([b[i],b[i+1]])}
fn le32(b:&[u8],i:usize)->u32{u32::from_le_bytes([b[i],b[i+1],b[i+2],b[i+3]])}
impl Volume {
    pub fn mount(io:&mut (impl Blocks + ?Sized))->Result<Self,Error>{
        let mut b=[0;512];io.read(0,&mut b)?;
        let (base,limit)=if sdcard::fat32_boot_sector(&b){(0,u32::MAX)}else{
            let base=sdcard::fat32_partition(&b).ok_or(Error::Unsupported)?;
            let p=b[446..510].chunks_exact(16).find(|p|matches!(p[0],0|0x80)&&matches!(p[4],0x0b|0x0c)&&le32(p,8)==base).ok_or(Error::Unsupported)?;
            let limit=le32(p,12);io.read(base,&mut b)?;(base,limit)
        };
        if !sdcard::fat32_boot_sector(&b){return Err(Error::Unsupported)}
        let total=le32(&b,32);if total>limit{return Err(Error::Address)}
        let reserved=u32::from(le16(&b,14));let fats=u32::from(b[16]);let fat_len=le32(&b,36);
        let flags=le16(&b,40);
        let active=if flags&0x80!=0{u32::from(flags&15)}else{0};
        if active>=fats{return Err(Error::Address)}
        let end=base.checked_add(total).ok_or(Error::Address)?;
        let fat=base.checked_add(reserved).and_then(|n|n.checked_add(active.checked_mul(fat_len)?)).ok_or(Error::Address)?;
        let data=base.checked_add(reserved).and_then(|n|n.checked_add(fats.checked_mul(fat_len)?)).ok_or(Error::Address)?;
        let spc=u32::from(b[13]);
        Ok(Self{base,fat,data,end,clusters:(end-data)/spc,spc,root:le32(&b,44)})
    }
    pub fn partition(&self) -> (u32, u32) {
        (self.base, self.end - self.base)
    }

    fn valid(&self,c:u32)->bool{c>=2&&c<self.clusters+2}
    fn sector(&self,c:u32,within:u32)->Result<u32,Error>{
        if !self.valid(c)||within>=self.spc{return Err(Error::Address)}
        let lba=self.data.checked_add((c-2).checked_mul(self.spc).ok_or(Error::Address)?).and_then(|n|n.checked_add(within)).ok_or(Error::Address)?;
        if lba>=self.end{return Err(Error::Address)}Ok(lba)
    }
    fn next(&self,io:&mut (impl Blocks + ?Sized),c:u32)->Result<Option<u32>,Error>{
        if !self.valid(c){return Err(Error::Address)}
        let mut b=[0;512];io.read(self.fat.checked_add(c/128).ok_or(Error::Address)?,&mut b)?;
        let n=le32(&b,(c%128) as usize*4)&0x0fff_ffff;
        if n>=0x0fff_fff8{return Ok(None)}if !self.valid(n)||n==c{return Err(Error::Address)}Ok(Some(n))
    }
    fn resolve(&self, io: &mut (impl Blocks + ?Sized), path: &str) -> Result<Entry, Error> {
        let mut directory = self.root;
        let mut parts = path.trim_start_matches('/').split('/').peekable();
        while let Some(name) = parts.next() {
            if !valid_name(name) { return Err(Error::Address); }
            let mut cursor = Directory::new(*self, directory);
            let entry = loop {
                match cursor.step(io)? {
                    DirectoryStep::Entry(entry) if entry.matches(name) => break entry,
                    DirectoryStep::End => return Err(Error::Address),
                    _ => {}
                }
            };
            if (entry.is_dir || entry.file.size > 0) && !self.valid(entry.file.first) {
                return Err(Error::Address);
            }
            if parts.peek().is_none() { return Ok(entry); }
            if !entry.is_dir { return Err(Error::Address); }
            directory = entry.file.first;
        }
        Err(Error::Address)
    }

    pub fn open(&self, io: &mut (impl Blocks + ?Sized), path: &str) -> Result<File, Error> {
        let entry = self.resolve(io, path)?;
        if entry.is_dir { return Err(Error::Unsupported); }
        Ok(entry.file)
    }

    pub fn directory(&self, io: &mut (impl Blocks + ?Sized), path: &str) -> Result<Directory, Error> {
        let cluster = if path.is_empty() || path == "/" {
            self.root
        } else {
            let entry = self.resolve(io, path)?;
            if !entry.is_dir { return Err(Error::Unsupported); }
            entry.file.first
        };
        Ok(Directory::new(*self, cluster))
    }

    pub fn reader(&self,file:File)->Result<Reader,Error>{
        if file.size>0&&(!self.valid(file.first)||u64::from(file.size)>u64::from(self.clusters)*u64::from(self.spc)*512){return Err(Error::Address)}
        Ok(Reader{volume:*self,cluster:file.first,sector:0,remaining:file.size,visited:1})
    }
}
fn valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.encode_utf16().count() <= 255
        && !name.chars().any(|c| c.is_control() || "/\\:\"*?<>|".contains(c))
}

pub struct Entry {
    pub file: File,
    pub is_dir: bool,
    short: [u8; 12],
    short_len: usize,
    long: [u16; 260],
    long_len: usize,
    name_sector: Option<(u32, usize, usize)>,
    attributes: u8,
}

impl Entry {
    fn matches(&self, name: &str) -> bool {
        (self.long_len != 0 && name.encode_utf16().eq(self.long[..self.long_len].iter().copied()))
            || self.short[..self.short_len].eq_ignore_ascii_case(name.as_bytes())
    }

    /// Maximum UTF-8 bytes for a FAT name, including non-ASCII long names.
    pub const NAME_BYTES: usize = 255 * 3;

    pub fn name<'a>(&self, buf: &'a mut [u8; Self::NAME_BYTES]) -> Option<&'a str> {
        let mut len = 0;
        if self.long_len != 0 {
            for ch in core::char::decode_utf16(self.long[..self.long_len].iter().copied()) {
                let ch = ch.ok()?;
                let end = len + ch.len_utf8();
                ch.encode_utf8(buf.get_mut(len..end)?);
                len = end;
            }
        } else {
            len = self.short_len;
            buf[..len].copy_from_slice(&self.short[..len]);
        }
        let name = core::str::from_utf8(&buf[..len]).ok()?;
        valid_name(name).then_some(name)
    }
}

pub enum DirectoryStep {
    Pending,
    Entry(Entry),
    End,
}

/// Advances one directory slot at a time. A step reads at most one sector
/// plus a FAT link, so hardware callers can yield without keeping SPI locked.
pub struct Directory {
    volume: Volume,
    cluster: u32,
    sector: u32,
    budget: u32,
    buffer: [u8; 512],
    index: usize,
    long: [u16; 260],
    sequence: u8,
    checksum: u8,
    complete: bool,
    finished: bool,
    lba: u32,
    long_start: (u32, usize, usize),
}

impl Directory {
    fn new(volume: Volume, cluster: u32) -> Self {
        Self { volume, cluster, sector: 0, budget: 4096, buffer: [0; 512], index: 512,
            long: [0xffff; 260], sequence: 0, checksum: 0, complete: false, finished: false,
            lba: 0, long_start: (0, 0, 0) }
    }

    pub fn step(&mut self, io: &mut (impl Blocks + ?Sized)) -> Result<DirectoryStep, Error> {
        if self.finished { return Ok(DirectoryStep::End); }
        if self.index == 512 {
            if self.sector == self.volume.spc {
                let Some(next) = self.volume.next(io, self.cluster)? else {
                    self.finished = true;
                    return Ok(DirectoryStep::End);
                };
                self.cluster = next;
                self.sector = 0;
            }
            self.budget = self.budget.checked_sub(1).ok_or(Error::Timeout)?;
            self.lba = self.volume.sector(self.cluster, self.sector)?;
            io.read(self.lba, &mut self.buffer)?;
            self.sector += 1;
            self.index = 0;
        }
        let offset = self.index;
        let e = &self.buffer[offset..offset + 32];
        self.index += 32;
        if e[0] == 0 {
            self.finished = true;
            return Ok(DirectoryStep::End);
        }
        if e[0] == 0xe5 {
            self.sequence = 0;
            self.complete = false;
            return Ok(DirectoryStep::Pending);
        }
        if e[11] == 0x0f {
            let n = e[0] & 0x1f;
            if e[0] & 0x40 != 0 {
                self.long.fill(0xffff);
                self.sequence = n;
                self.checksum = e[13];
                self.long_start = (self.lba, offset, usize::from(n));
            }
            if n == 0 || n > 20 || n != self.sequence || e[13] != self.checksum || e[12] != 0 || le16(e,26) != 0 {
                self.sequence = 0;
                self.complete = false;
                return Ok(DirectoryStep::Pending);
            }
            for (i, p) in [1,3,5,7,9,14,16,18,20,22,24,28,30].into_iter().enumerate() {
                self.long[(usize::from(n) - 1) * 13 + i] = le16(e,p);
            }
            self.sequence -= 1;
            self.complete = self.sequence == 0;
            return Ok(DirectoryStep::Pending);
        }
        let sum = e[..11].iter().fold(0u8, |s, &v| s.rotate_right(1).wrapping_add(v));
        let long_len = if self.complete && sum == self.checksum {
            self.long.iter().position(|&v| v == 0 || v == 0xffff).unwrap_or(self.long.len())
        } else { 0 };
        self.sequence = 0;
        self.complete = false;
        if e[11] & 8 != 0 { return Ok(DirectoryStep::Pending); }
        let mut short = [0; 12];
        let stem = e[..8].iter().rposition(|&v| v != b' ').map_or(0, |n| n + 1);
        let ext = e[8..11].iter().rposition(|&v| v != b' ').map_or(0, |n| n + 1);
        short[..stem].copy_from_slice(&e[..stem]);
        let mut short_len = stem;
        if ext > 0 {
            short[stem] = b'.';
            short[stem + 1..stem + 1 + ext].copy_from_slice(&e[8..8 + ext]);
            short_len += 1 + ext;
        }
        let first = (u32::from(le16(e,20)) << 16 | u32::from(le16(e,26))) & 0x0fff_ffff;
        let (lba, start, slots) = self.long_start;
        let name_sector = (long_len != 0 && lba == self.lba && start + slots * 32 == offset)
            .then_some((lba, start, slots));
        Ok(DirectoryStep::Entry(Entry {
            short, short_len, long: self.long, long_len, name_sector, attributes: e[11],
            file: File { first, size: le32(e,28) }, is_dir: e[11] & 16 != 0,
        }))
    }
}

pub struct RenameSector {
    pub lba: u32,
    pub before: [u8; 512],
    pub after: [u8; 512],
}

/// Plan an in-place long-name change. The existing short alias, file data,
/// FAT chain, and all other sectors stay unchanged. Refuse unsupported
/// layouts instead of allocating new directory slots or changing two sectors.
pub fn plan_audio_rename(
    io: &mut (impl Blocks + ?Sized),
    source: &str,
    new_name: &str,
) -> Result<RenameSector, Error> {
    let (parent, old_name) = source.rsplit_once('/').unwrap_or(("", source));
    let extension = |name: &str| match name.rsplit_once('.') {
        Some((_, ext)) if ext.eq_ignore_ascii_case("wav") => Some(0),
        Some((_, ext)) if ext.eq_ignore_ascii_case("mp3") => Some(1),
        _ => None,
    };
    if !valid_name(old_name) || !valid_name(new_name) || new_name.starts_with([' ', '.'])
        || !new_name.bytes().all(|b| b.is_ascii_alphanumeric() || b" ._-".contains(&b))
        || extension(old_name).is_none() || extension(old_name) != extension(new_name)
    {
        return Err(Error::Address);
    }

    let volume = Volume::mount(io)?;
    let mut dir = volume.directory(io, parent)?;
    let mut name = [0; Entry::NAME_BYTES];
    let mut target = None;
    loop {
        match dir.step(io)? {
            DirectoryStep::Pending => {}
            DirectoryStep::End => break,
            DirectoryStep::Entry(entry) => {
                let collides = entry.matches(new_name) ||
                    entry.name(&mut name).is_some_and(|existing|
                        existing.chars().flat_map(char::to_lowercase).eq(new_name.chars().map(|c| c.to_ascii_lowercase())));
                if collides { return Err(Error::AlreadyExists); }
                if entry.matches(old_name) {
                    if entry.name(&mut name) != Some(old_name) { return Err(Error::Unsupported); }
                    if target.is_some() || entry.attributes & (0x01 | 0x10) != 0
                        || !volume.valid(entry.file.first) || entry.file.size == 0 {
                        return Err(Error::Unsupported);
                    }
                    let (lba, start, slots) = entry.name_sector.ok_or(Error::Unsupported)?;
                    target = Some((lba, start, slots, dir.buffer));
                }
            }
        }
    }
    let (lba, start, slots, before) = target.ok_or(Error::Address)?;
    let needed = new_name.len().div_ceil(13);
    if needed > slots { return Err(Error::Unsupported); }
    let mut after = before;
    let first = start + (slots - needed) * 32;
    for slot in after[start..first].chunks_exact_mut(32) { slot[0] = 0xe5; }
    for (index, slot) in after[first..start + slots * 32].chunks_exact_mut(32).enumerate() {
        let sequence = needed - index;
        slot[0] = sequence as u8 | if index == 0 { 0x40 } else { 0 };
        for (i, offset) in [1,3,5,7,9,14,16,18,20,22,24,28,30].into_iter().enumerate() {
            let source_index = (sequence - 1) * 13 + i;
            let code = match new_name.as_bytes().get(source_index) {
                Some(byte) => u16::from(*byte),
                None if source_index == new_name.len() => 0,
                None => 0xffff,
            };
            slot[offset..offset + 2].copy_from_slice(&code.to_le_bytes());
        }
    }
    Ok(RenameSector { lba, before, after })
}

pub struct Reader{volume:Volume,cluster:u32,sector:u32,remaining:u32,visited:u32}
impl Reader {
    pub fn remaining(&self)->u32{self.remaining}
    /// At most one data sector (and one FAT lookup when crossing a cluster).
    /// Last sector returns only the actual bytes, never directory slack.
    pub fn read(&mut self,io:&mut (impl Blocks + ?Sized),out:&mut [u8;512])->Result<usize,Error>{
        if self.remaining==0{return Ok(0)}
        if self.sector==self.volume.spc{
            if self.visited>=self.volume.clusters{return Err(Error::Address)}
            self.cluster=self.volume.next(io,self.cluster)?.ok_or(Error::Address)?;
            self.visited+=1;self.sector=0;
        }
        io.read(self.volume.sector(self.cluster,self.sector)?,out)?;
        let n=self.remaining.min(512);self.remaining-=n;self.sector+=1;Ok(n as usize)
    }
}
#[cfg(test)]mod tests{
    use super::*;
    struct Image{bad_chain:bool}
    impl Blocks for Image{
        fn read(&mut self,lba:u32,b:&mut [u8;512])->Result<(),Error>{
            b.fill(0);
            match lba{
                0=>{b[0]=0xeb;b[510..].copy_from_slice(&[0x55,0xaa]);b[11..13].copy_from_slice(&512u16.to_le_bytes());b[13]=1;b[14..16].copy_from_slice(&32u16.to_le_bytes());b[16]=1;b[32..36].copy_from_slice(&100000u32.to_le_bytes());b[36..40].copy_from_slice(&800u32.to_le_bytes());b[44..48].copy_from_slice(&2u32.to_le_bytes());},
                32=>{b[12..16].copy_from_slice(&(if self.bad_chain{3u32}else{5u32}).to_le_bytes());b[20..24].copy_from_slice(&0x0fff_ffffu32.to_le_bytes());},
                832=>{b[..11].copy_from_slice(b"ALARM   WAV");b[11]=0x20;b[26]=3;b[28..32].copy_from_slice(&600u32.to_le_bytes());
                    // Add a Japanese LFN followed by its distinct ASCII alias.
                    b[64..75].copy_from_slice(b"JPNAME~1WAV");
                    b[75]=0x20;b[90]=3;b[92..96].copy_from_slice(&600u32.to_le_bytes());
                    let checksum=b[64..75].iter().fold(0u8,|sum,&byte|sum.rotate_right(1).wrapping_add(byte));
                    let lfn=&mut b[32..64];lfn[0]=0x41;lfn[11]=0x0f;lfn[13]=checksum;
                    for (offset, code) in [1,3,5,7,9,14,16,18,20,22,24,28,30].into_iter()
                        .zip("朝の音.wav".encode_utf16().chain([0]).chain(core::iter::repeat(0xffff))) {
                        lfn[offset..offset+2].copy_from_slice(&code.to_le_bytes());
                    }},
                833=>b.fill(17),835=>b.fill(23),_=>return Err(Error::Address),
            }Ok(())
        }
    }
    #[test]fn fragmented_file_and_exact_eof(){
        let mut i=Image{bad_chain:false};let v=Volume::mount(&mut i).unwrap();
        let f=v.open(&mut i,"/alarm.wav").unwrap();assert_eq!(f.size,600);
        let mut r=v.reader(f).unwrap();let mut b=[0;512];
        assert_eq!(r.read(&mut i,&mut b),Ok(512));assert_eq!(b[0],17);
        assert_eq!(r.read(&mut i,&mut b),Ok(88));assert_eq!(b[0],23);
        assert_eq!(r.read(&mut i,&mut b),Ok(0));
        assert!(v.open(&mut i,"../alarm.wav").is_err());
        assert_eq!(v.open(&mut i, "/朝の音.wav"), Ok(f));
        assert_eq!(v.open(&mut i, "/JPNAME~1.WAV"), Ok(f));
    }
    #[test]
    fn listing_returns_short_and_japanese_long_names_and_reaches_end() {
        let mut image = Image { bad_chain: false };
        let volume = Volume::mount(&mut image).unwrap();
        let mut directory = volume.directory(&mut image, "/").unwrap();
        let mut name = [0; Entry::NAME_BYTES];
        let DirectoryStep::Entry(first) = directory.step(&mut image).unwrap() else {
            panic!("missing short entry");
        };
        assert_eq!(first.name(&mut name), Some("ALARM.WAV"));
        assert!(!first.is_dir);
        assert!(matches!(directory.step(&mut image), Ok(DirectoryStep::Pending)));
        let DirectoryStep::Entry(second) = directory.step(&mut image).unwrap() else {
            panic!("missing Japanese entry");
        };
        assert_eq!(second.name(&mut name), Some("朝の音.wav"));
        assert_eq!(second.file.size, 600);
        assert!(matches!(directory.step(&mut image), Ok(DirectoryStep::End)));
    }

    #[test]
    fn rename_changes_only_lfn_bytes_and_keeps_the_short_alias() {
        let mut image = Image { bad_chain: false };
        let plan = plan_audio_rename(&mut image, "朝の音.wav", "Morning.wav").unwrap();
        assert_eq!(plan.lba, 832);
        assert_eq!(plan.before[..32], plan.after[..32]);
        assert_eq!(plan.before[64..], plan.after[64..]);
        struct Renamed { after: [u8; 512], image: Image }
        impl Blocks for Renamed {
            fn read(&mut self, lba: u32, out: &mut [u8; 512]) -> Result<(), Error> {
                if lba == 832 { *out = self.after; Ok(()) } else { self.image.read(lba, out) }
            }
        }
        let mut image = Renamed { after: plan.after, image };
        let volume = Volume::mount(&mut image).unwrap();
        assert_eq!(volume.open(&mut image, "Morning.wav"), volume.open(&mut image, "JPNAME~1.WAV"));
        assert!(volume.open(&mut image, "Morning.wav").is_ok());
        assert!(volume.open(&mut image, "朝の音.wav").is_err());
    }

    #[test]
    fn rename_to_supernisite_can_shrink_three_slots_to_two() {
        struct LongName { image: Image, sector: [u8; 512] }
        impl Blocks for LongName {
            fn read(&mut self, lba: u32, out: &mut [u8; 512]) -> Result<(), Error> {
                if lba == 832 { *out = self.sector; Ok(()) } else { self.image.read(lba, out) }
            }
        }
        let old = "alarm-5a2349f93b69b06a-audio.wav";
        let alias = b"ALARM~1 WAV";
        let checksum = alias.iter().fold(0u8, |sum, &byte| sum.rotate_right(1).wrapping_add(byte));
        let mut sector = [0; 512];
        for (index, slot) in sector[..96].chunks_exact_mut(32).enumerate() {
            let sequence = 3 - index;
            slot[0] = sequence as u8 | if index == 0 { 0x40 } else { 0 };
            slot[11] = 0x0f;
            slot[13] = checksum;
            for (i, offset) in [1,3,5,7,9,14,16,18,20,22,24,28,30].into_iter().enumerate() {
                let index = (sequence - 1) * 13 + i;
                let value = old.as_bytes().get(index).map_or(
                    if index == old.len() { 0 } else { 0xffff }, |&byte| u16::from(byte));
                slot[offset..offset+2].copy_from_slice(&value.to_le_bytes());
            }
        }
        sector[96..107].copy_from_slice(alias);
        sector[107] = 0x20;
        sector[122] = 3;
        sector[124..128].copy_from_slice(&600u32.to_le_bytes());
        let mut image = LongName { image: Image { bad_chain: false }, sector };
        let plan = plan_audio_rename(&mut image, old, "Supernisite.wav").unwrap();
        assert_eq!(plan.after[0], 0xe5);
        assert_eq!(plan.after[96..], plan.before[96..]);
        image.sector = plan.after;
        let volume = Volume::mount(&mut image).unwrap();
        let file = volume.open(&mut image, "Supernisite.wav").unwrap();
        assert_eq!(file, volume.open(&mut image, "ALARM~1.WAV").unwrap());
        assert!(volume.open(&mut image, old).is_err());
    }

    #[test]
    fn rename_refuses_collisions_and_layouts_that_need_more_slots() {
        let mut image = Image { bad_chain: false };
        assert!(matches!(plan_audio_rename(&mut image, "朝の音.wav", "alarm.WAV"), Err(Error::AlreadyExists)));
        assert!(matches!(plan_audio_rename(&mut image, "朝の音.wav", "Supernisite.wav"), Err(Error::Unsupported)));
        assert!(matches!(plan_audio_rename(&mut image, "JPNAME~1.WAV", "Morning.wav"), Err(Error::Unsupported)));
        assert!(matches!(plan_audio_rename(&mut image, "朝の音.wav", "../Morning.wav"), Err(Error::Address)));
    }

    #[test]fn corrupt_chain_stops(){
        let mut i=Image{bad_chain:true};let v=Volume::mount(&mut i).unwrap();let f=v.open(&mut i,"ALARM.WAV").unwrap();
        let mut r=v.reader(f).unwrap();let mut b=[0;512];assert_eq!(r.read(&mut i,&mut b),Ok(512));assert_eq!(r.read(&mut i,&mut b),Err(Error::Address));
    }
}
