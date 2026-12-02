//! End-to-end host test for manifest -> JST due -> FAT32 fragmented WAV ->
//! ring -> stereo -> exact EOF. No hardware, no simulated hardware success.
use stackchan_super_core::{apps::reminder::sd_alarm::{Config,Planner},system::clock::next_daily_due,
    storage::{fat32::{Blocks,Volume},sdcard::Error},audio::{stream::Ring,wav}};

const DATA:u32=832;
struct Card{manifest:Vec<u8>,audio:Vec<u8>}
fn put16(b:&mut[u8],i:usize,v:u16){b[i..i+2].copy_from_slice(&v.to_le_bytes());}
fn put32(b:&mut[u8],i:usize,v:u32){b[i..i+4].copy_from_slice(&v.to_le_bytes());}
fn entry(b:&mut[u8],name:&[u8;11],cluster:u32,size:u32){
    b[..11].copy_from_slice(name);b[11]=0x20;put16(b,20,(cluster>>16) as u16);put16(b,26,cluster as u16);put32(b,28,size);
}
impl Blocks for Card{
    fn read(&mut self,lba:u32,b:&mut[u8;512])->Result<(),Error>{
        b.fill(0);
        if lba==0{
            b[0]=0xeb;b[510..].copy_from_slice(&[0x55,0xaa]);
            put16(b,11,512);b[13]=1;put16(b,14,32);b[16]=1;
            put32(b,32,100_000);put32(b,36,800);put32(b,44,2);
        }else if (32..DATA).contains(&lba){
            let sectors=self.audio.len().div_ceil(512);
            for i in 0..128{
                let c=(lba-32)*128+i;
                let next=if c==2||c==3{0x0fff_ffff}
                    else if c>=4&&c%2==0&&(((c-4)/2) as usize)<sectors{
                        if ((c-4)/2) as usize+1==sectors{0x0fff_ffff}else{c+2}
                    }else{0};
                put32(b,i as usize*4,next);
            }
        }else if lba==DATA{
            entry(&mut b[..32],b"SCALARM TXT",3,self.manifest.len() as u32);
            entry(&mut b[32..64],b"SONG    WAV",4,self.audio.len() as u32);
        }else if lba==DATA+1{
            b[..self.manifest.len()].copy_from_slice(&self.manifest);
        }else if lba>=DATA+2&&(lba-DATA-2)%2==0{
            let offset=((lba-DATA-2)/2) as usize*512;
            if offset>=self.audio.len(){return Err(Error::Address)}
            let n=(self.audio.len()-offset).min(512);b[..n].copy_from_slice(&self.audio[offset..offset+n]);
        }else{return Err(Error::Address)}
        Ok(())
    }
}
#[test]
fn offline_once_long_fragmented_wav_and_eof(){
    let now=1_800_000_000_000i64;
    let due=next_daily_due(now,7,10).unwrap();
    let size=48_000*3+44;
    let mut audio=vec![0u8;size];
    audio[..4].copy_from_slice(b"RIFF");put32(&mut audio,4,(size-8) as u32);
    audio[8..16].copy_from_slice(b"WAVEfmt ");put32(&mut audio,16,16);put16(&mut audio,20,1);put16(&mut audio,22,1);
    put32(&mut audio,24,24000);put32(&mut audio,28,48000);put16(&mut audio,32,2);put16(&mut audio,34,16);
    audio[36..40].copy_from_slice(b"data");put32(&mut audio,40,(size-44) as u32);
    for (i,p) in audio[44..].chunks_exact_mut(2).enumerate(){p.copy_from_slice(&((i as i32%20_000-10_000) as i16).to_le_bytes());}
    let mut expected=vec![0u8;(size-44)*2];wav::stereo(&audio[44..],75,&mut expected).unwrap();
    let mut sd=Card{manifest:format!("once {}\n/song.wav\n",due/1000).into_bytes(),audio};
    let volume=Volume::mount(&mut sd).unwrap();
    let mf=volume.open(&mut sd,"/SCALARM.TXT").unwrap();
    let mut sector=[0u8;512];let n=volume.reader(mf).unwrap().read(&mut sd,&mut sector).unwrap();
    let config=Config::parse(&sector[..n]).unwrap();assert_eq!(config.clock(),(7,10));
    let mut plan=Planner::new(config.schedule);
    assert!(!plan.tick(None));assert!(!plan.tick(Some(due-1)));assert!(plan.tick(Some(due)));assert!(!plan.tick(Some(due+1)));
    let file=volume.open(&mut sd,config.path()).unwrap();let mut reader=volume.reader(file).unwrap();
    let n=reader.read(&mut sd,&mut sector).unwrap();assert_eq!(wav::stream_bytes(&sector[..44],file.size).unwrap(),(size-44) as u32);
    let mut ring=Ring::<8192>::new().unwrap();ring.push(&sector[44..n]).unwrap();
    let mut got=Vec::new();let mut out=[0u8;4092];
    while !ring.finished(){
        while reader.remaining()>0&&ring.free()>=512{
            let n=reader.read(&mut sd,&mut sector).unwrap();ring.push(&sector[..n]).unwrap();
        }
        if reader.remaining()==0{ring.finish();}
        let n=ring.fill_stereo(&mut out,75).unwrap();
        got.extend_from_slice(&out[..n*2]);
        assert!(out[n*2..].iter().all(|&v|v==0));
    }
    assert_eq!(got,expected);assert_eq!(ring.underruns(),0);
    let mut after_reboot=Planner::new(config.schedule);assert!(!after_reboot.tick(Some(due+1)));
}
