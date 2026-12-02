//! BM8563 UTC calendar codec, based on original archive-local-clock.js.
pub const fn valid_epoch(e:u64)->bool{e>=1_700_000_000&&e<4_102_444_800}
fn leap(y:u32)->bool{y%4==0&&(y%100!=0||y%400==0)}
fn days(y:u32,m:u32)->u32{match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2=>if leap(y){29}else{28},_=>0}}
fn bcd(n:u32)->u8{((n/10)<<4|n%10) as u8}
fn decimal(n:u8)->Option<u32>{if n&15>9||n>>4>9{None}else{Some(u32::from(n>>4)*10+u32::from(n&15))}}
pub fn decode(control:u8,b:[u8;7])->Option<u64>{
    if control&0x20!=0||b[0]&0x80!=0||b[5]&0x80!=0{return None;}
    let sec=decimal(b[0]&127)?;let min=decimal(b[1]&127)?;let hour=decimal(b[2]&63)?;
    let day=decimal(b[3]&63)?;let month=decimal(b[5]&31)?;let year=2000+decimal(b[6])?;
    if sec>59||min>59||hour>23||day==0||day>days(year,month)||b[4]&7>6{return None;}
    let mut n=0u64;
    for y in 1970..year{n+=if leap(y){366}else{365};}
    for m in 1..month{n+=u64::from(days(year,m));}
    n+=u64::from(day-1);
    let epoch=n*86400+u64::from(hour*3600+min*60+sec);
    valid_epoch(epoch).then_some(epoch)
}
pub fn encode(epoch:u64)->Option<[u8;7]>{
    if !valid_epoch(epoch){return None;}
    let mut n=epoch/86400;let weekday=(n+4)%7;let mut year=1970;
    loop{let d=if leap(year){366}else{365};if n<d{break;}n-=d;year+=1;}
    let mut month=1;loop{let d=u64::from(days(year,month));if n<d{break;}n-=d;month+=1;}
    let seconds=(epoch%86400) as u32;
    Some([bcd(seconds%60),bcd(seconds/60%60),bcd(seconds/3600),bcd(n as u32+1),weekday as u8,bcd(month),bcd(year-2000)])
}
#[cfg(test)]mod tests{use super::*;
#[test]fn calendar_roundtrip(){
    for e in [1_700_000_000,1_709_164_800,1_767_225_600,4_102_444_799]{assert_eq!(decode(0,encode(e).unwrap()),Some(e));}
    assert_eq!(encode(1_709_164_800).unwrap()[3],0x29);
}
#[test]fn invalid_flags_and_dates(){
    let b=encode(1_709_164_800).unwrap();assert!(decode(0x20,b).is_none());
    let mut c=b;c[0]|=0x80;assert!(decode(0,c).is_none());
    c=b;c[3]=0x30;assert!(decode(0,c).is_none());
    c=b;c[1]=0x6a;assert!(decode(0,c).is_none());
    assert!(encode(0).is_none());assert!(encode(4_102_444_800).is_none());
}}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Parts{pub year:u16,pub month:u8,pub day:u8,pub hour:u8,pub minute:u8}
impl Parts{
    pub const fn initial()->Self{Self{year:2026,month:1,day:1,hour:0,minute:0}}
    pub fn from_jst(epoch:u64)->Option<Self>{
        let b=encode(epoch.checked_add(32400)?)?;
        Some(Self{year:(2000+decimal(b[6])?) as u16,month:decimal(b[5])? as u8,day:decimal(b[3])? as u8,hour:decimal(b[2])? as u8,minute:decimal(b[1])? as u8})
    }
    pub fn to_jst_epoch(self)->Option<u64>{
        if !(2024..=2099).contains(&self.year)||!(1..=12).contains(&self.month)||self.day==0||u32::from(self.day)>days(self.year.into(),self.month.into())||self.hour>23||self.minute>59{return None;}
        let b=[0,bcd(self.minute as u32),bcd(self.hour as u32),bcd(self.day as u32),0,bcd(self.month as u32),bcd((self.year-2000) as u32)];
        let e=decode(0,b)?.checked_sub(32400)?;
        valid_epoch(e).then_some(e)
    }
    pub fn adjust(&mut self,field:u8,delta:i8){
        fn wrap(v:u16,lo:u16,hi:u16,d:i8)->u16{(i32::from(v)-i32::from(lo)+i32::from(d)).rem_euclid(i32::from(hi-lo+1)) as u16+lo}
        match field{
            0=>self.year=wrap(self.year,2024,2099,delta),
            1=>self.month=wrap(self.month as u16,1,12,delta) as u8,
            2=>self.day=wrap(self.day as u16,1,days(self.year.into(),self.month.into()) as u16,delta) as u8,
            3=>self.hour=wrap(self.hour as u16,0,23,delta) as u8,
            4=>self.minute=wrap(self.minute as u16,0,59,delta) as u8,
            _=>{}
        }
        self.day=self.day.min(days(self.year.into(),self.month.into()) as u8);
    }
    pub fn bytes(self)->[u8;16]{
        let y=self.year;let m=self.month;let d=self.day;let h=self.hour;let n=self.minute;
        [b'0'+(y/1000) as u8,b'0'+(y/100%10) as u8,b'0'+(y/10%10) as u8,b'0'+(y%10) as u8,b'/',b'0'+m/10,b'0'+m%10,b'/',b'0'+d/10,b'0'+d%10,b' ',b'0'+h/10,b'0'+h%10,b':',b'0'+n/10,b'0'+n%10]
    }
}
#[cfg(test)]mod local_tests{use super::*;
#[test]fn jst_calendar_and_leap(){let mut p=Parts{year:2024,month:2,day:29,hour:0,minute:0};let e=p.to_jst_epoch().unwrap();assert_eq!(Parts::from_jst(e),Some(p));p.adjust(0,1);assert_eq!(p.day,28);assert_eq!(p.bytes(),*b"2025/02/28 00:00");p.day=30;assert!(p.to_jst_epoch().is_none());}
}
