//! Bounded read-only FAT32 file access. The hardware adapter owns SPI and
//! must release it between sectors; this module never writes or allocates.
use super::sdcard::{self,Error};
pub trait Blocks {
    fn read(&mut self,lba:u32,out:&mut [u8;512])->Result<(),Error>;
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Volume {fat:u32,data:u32,end:u32,clusters:u32,spc:u32,root:u32}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct File {pub first:u32,pub size:u32}
fn le16(b:&[u8],i:usize)->u16{u16::from_le_bytes([b[i],b[i+1]])}
fn le32(b:&[u8],i:usize)->u32{u32::from_le_bytes([b[i],b[i+1],b[i+2],b[i+3]])}
impl Volume {
    pub fn mount(io:&mut impl Blocks)->Result<Self,Error>{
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
        Ok(Self{fat,data,end,clusters:(end-data)/spc,spc,root:le32(&b,44)})
    }
    fn valid(&self,c:u32)->bool{c>=2&&c<self.clusters+2}
    fn sector(&self,c:u32,within:u32)->Result<u32,Error>{
        if !self.valid(c)||within>=self.spc{return Err(Error::Address)}
        let lba=self.data.checked_add((c-2).checked_mul(self.spc).ok_or(Error::Address)?).and_then(|n|n.checked_add(within)).ok_or(Error::Address)?;
        if lba>=self.end{return Err(Error::Address)}Ok(lba)
    }
    fn next(&self,io:&mut impl Blocks,c:u32)->Result<Option<u32>,Error>{
        if !self.valid(c){return Err(Error::Address)}
        let mut b=[0;512];io.read(self.fat.checked_add(c/128).ok_or(Error::Address)?,&mut b)?;
        let n=le32(&b,(c%128) as usize*4)&0x0fff_ffff;
        if n>=0x0fff_fff8{return Ok(None)}if !self.valid(n)||n==c{return Err(Error::Address)}Ok(Some(n))
    }
    /// Exact UTF-16 long filename or ASCII short name, bounded directory scan.
    /// No '.'/'..', hidden path traversal, symlinks, wildcard or write support.
    pub fn open(&self,io:&mut impl Blocks,path:&str)->Result<File,Error>{
        let mut directory=self.root;
        let mut parts=path.trim_start_matches('/').split('/').peekable();
        while let Some(name)=parts.next(){
            if name.is_empty()||name=="."||name==".."||name.contains('\\')||name.chars().any(char::is_control)||name.encode_utf16().count()>255{return Err(Error::Address)}
            let last=parts.peek().is_none();
            let (file,is_dir)=self.lookup(io,directory,name)?;
            if last{return if is_dir{Err(Error::Unsupported)}else{Ok(file)}}
            if !is_dir||!self.valid(file.first){return Err(Error::Address)}directory=file.first;
        }
        Err(Error::Address)
    }
    fn lookup(&self,io:&mut impl Blocks,mut cluster:u32,name:&str)->Result<(File,bool),Error>{
        let mut b=[0;512];let mut lfn=[0xffffu16;260];let mut seq=0u8;let mut checksum=0u8;let mut complete=false;
        // Limit each component to 4096 sectors even if a corrupted chain cycles.
        let mut budget=4096u32;
        loop{
            for offset in 0..self.spc{
                if budget==0{return Err(Error::Timeout)}budget-=1;
                io.read(self.sector(cluster,offset)?,&mut b)?;
                for e in b.chunks_exact(32){
                    if e[0]==0{return Err(Error::Address)}
                    if e[0]==0xe5{seq=0;complete=false;continue}
                    if e[11]==0x0f{
                        let n=e[0]&0x1f;
                        if e[0]&0x40!=0{lfn.fill(0xffff);seq=n;checksum=e[13];complete=false;}
                        if n==0||n>20||n!=seq||e[13]!=checksum||e[12]!=0||le16(e,26)!=0{seq=0;complete=false;continue}
                        for (i,p) in [1,3,5,7,9,14,16,18,20,22,24,28,30].into_iter().enumerate(){lfn[(usize::from(n)-1)*13+i]=le16(e,p)}
                        seq-=1;complete=seq==0;continue
                    }
                    let sum=e[..11].iter().fold(0u8,|s,&v|s.rotate_right(1).wrapping_add(v));
                    let len=lfn.iter().position(|&v|v==0||v==0xffff).unwrap_or(lfn.len());
                    let long=complete&&sum==checksum&&name.encode_utf16().eq(lfn[..len].iter().copied());
                    let mut short=[0u8;12];let stem=e[..8].iter().rposition(|&v|v!=b' ').map_or(0,|n|n+1);let ext=e[8..11].iter().rposition(|&v|v!=b' ').map_or(0,|n|n+1);
                    short[..stem].copy_from_slice(&e[..stem]);let mut size=stem;
                    if ext>0{short[size]=b'.';size+=1;short[size..size+ext].copy_from_slice(&e[8..8+ext]);size+=ext}
                    let short_match=short[..size].eq_ignore_ascii_case(name.as_bytes());
                    seq=0;complete=false;
                    if e[11]&8!=0||!(long||short_match){continue}
                    let first=(u32::from(le16(e,20))<<16|u32::from(le16(e,26)))&0x0fff_ffff;
                    let size=le32(e,28);let dir=e[11]&16!=0;
                    if (dir||size>0)&&!self.valid(first){return Err(Error::Address)}
                    return Ok((File{first,size},dir))
                }
            }
            cluster=self.next(io,cluster)?.ok_or(Error::Address)?;
        }
    }
    /// Enumerate actual WAV basenames, with validated LFN checksum. No writes,
    /// no recursion or traversal, bounded sectors per requested directory.
    /// Returns true for complete scan, false for visitor/budget truncation.
    pub fn visit_wavs(&self,io:&mut impl Blocks,directory:&str,mut visit:impl FnMut(&str,File)->bool)->Result<bool,Error>{
        let mut cluster=if directory=="/"{self.root}else{
            if !matches!(directory,"/stackchan"|"/music"){return Err(Error::Address)}
            let (file,dir)=self.lookup(io,self.root,&directory[1..])?;
            if !dir{return Err(Error::Address)}file.first
        };
        let mut b=[0;512];let mut lfn=[0xffffu16;260];let mut seq=0u8;let mut checksum=0u8;let mut complete=false;
        let mut budget=128u32;
        loop{
            for offset in 0..self.spc{
                if budget==0{return Ok(false)}budget-=1;io.read(self.sector(cluster,offset)?,&mut b)?;
                for e in b.chunks_exact(32){
                    if e[0]==0{return Ok(true)}
                    if e[0]==0xe5{seq=0;complete=false;continue}
                    if e[11]==0x0f{
                        let n=e[0]&0x1f;
                        if e[0]&0x40!=0{lfn.fill(0xffff);seq=n;checksum=e[13];complete=false;}
                        if n==0||n>20||n!=seq||e[13]!=checksum||e[12]!=0||le16(e,26)!=0{seq=0;complete=false;continue}
                        for (i,p) in [1,3,5,7,9,14,16,18,20,22,24,28,30].into_iter().enumerate(){lfn[(usize::from(n)-1)*13+i]=le16(e,p)}
                        seq-=1;complete=seq==0;continue
                    }
                    let sum=e[..11].iter().fold(0u8,|s,&v|s.rotate_right(1).wrapping_add(v));
                    let long=complete&&sum==checksum;seq=0;complete=false;
                    if e[11]&0x18!=0{continue}
                    let mut name=[0u8;120];let mut n=0;
                    if long{
                        let len=lfn.iter().position(|&v|v==0||v==0xffff).unwrap_or(lfn.len());
                        let mut valid=true;
                        for c in char::decode_utf16(lfn[..len].iter().copied()){
                            let Ok(c)=c else{valid=false;break};let mut tmp=[0;4];let t=c.encode_utf8(&mut tmp);
                            if n+t.len()>name.len(){valid=false;break}name[n..n+t.len()].copy_from_slice(t.as_bytes());n+=t.len();
                        }
                        if !valid{continue}
                    }else{
                        let stem=e[..8].iter().rposition(|&v|v!=b' ').map_or(0,|i|i+1);let ext=e[8..11].iter().rposition(|&v|v!=b' ').map_or(0,|i|i+1);
                        name[..stem].copy_from_slice(&e[..stem]);n=stem;
                        if ext>0{name[n]=b'.';n+=1;name[n..n+ext].copy_from_slice(&e[8..8+ext]);n+=ext;}
                    }
                    let Ok(name)=core::str::from_utf8(&name[..n])else{continue};
                    if !name.get(name.len().saturating_sub(4)..).is_some_and(|v|v.eq_ignore_ascii_case(".wav"))||name.chars().any(|c|c.is_control()||c=='/'||c=='\\'){continue}
                    let first=(u32::from(le16(e,20))<<16|u32::from(le16(e,26)))&0x0fff_ffff;let size=le32(e,28);
                    if size>=46&&self.valid(first)&&!visit(name,File{first,size}){return Ok(false)}
                }
            }
            match self.next(io,cluster)?{Some(next)=>cluster=next,None=>return Ok(true)}
        }
    }
    pub fn reader(&self,file:File)->Result<Reader,Error>{
        if file.size>0&&(!self.valid(file.first)||u64::from(file.size)>u64::from(self.clusters)*u64::from(self.spc)*512){return Err(Error::Address)}
        Ok(Reader{volume:*self,cluster:file.first,sector:0,remaining:file.size,visited:1})
    }
}
pub struct Reader{volume:Volume,cluster:u32,sector:u32,remaining:u32,visited:u32}
impl Reader {
    pub fn remaining(&self)->u32{self.remaining}
    /// At most one data sector (and one FAT lookup when crossing a cluster).
    /// Last sector returns only the actual bytes, never directory slack.
    pub fn read(&mut self,io:&mut impl Blocks,out:&mut [u8;512])->Result<usize,Error>{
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
                832=>{b[..11].copy_from_slice(b"ALARM   WAV");b[11]=0x20;b[26]=3;b[28..32].copy_from_slice(&600u32.to_le_bytes());},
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
    }
    #[test]fn enumerate_actual_wav(){
        let mut i=Image{bad_chain:false};let v=Volume::mount(&mut i).unwrap();let mut found=0;
        assert_eq!(v.visit_wavs(&mut i,"/",|name,file|{assert_eq!(name,"ALARM.WAV");assert_eq!(file.size,600);found+=1;true}),Ok(true));assert_eq!(found,1);
    }
    #[test]fn corrupt_chain_stops(){
        let mut i=Image{bad_chain:true};let v=Volume::mount(&mut i).unwrap();let f=v.open(&mut i,"ALARM.WAV").unwrap();
        let mut r=v.reader(f).unwrap();let mut b=[0;512];assert_eq!(r.read(&mut i,&mut b),Ok(512));assert_eq!(r.read(&mut i,&mut b),Err(Error::Address));
    }
}
