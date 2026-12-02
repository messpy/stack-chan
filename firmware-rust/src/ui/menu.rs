//! Monochrome 320x240 launcher; shared hit testing and pixels, no allocation.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum MenuAction{Wifi,Qr,Timer,Back}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum WifiState{Ap,Station,Ready,Busy,Unavailable}
#[derive(Clone,Copy)]
struct Rect{x:u16,y:u16,w:u16,h:u16}
impl Rect{
    fn contains(self,x:u16,y:u16)->bool{x>=self.x&&x<self.x+self.w&&y>=self.y&&y<self.y+self.h}
    fn edge(self,x:u16,y:u16)->bool{self.contains(x,y)&&(x==self.x||x==self.x+self.w-1||y==self.y||y==self.y+self.h-1)}
}
const BUTTONS:[(Rect,MenuAction);4]=[
    (Rect{x:12,y:42,w:296,h:42},MenuAction::Wifi),
    (Rect{x:12,y:91,w:296,h:42},MenuAction::Qr),
    (Rect{x:12,y:140,w:296,h:42},MenuAction::Timer),
    (Rect{x:12,y:189,w:296,h:42},MenuAction::Back),
];
pub fn hit(x:u16,y:u16)->Option<MenuAction>{
    BUTTONS.iter().find(|(r,_)|r.contains(x,y)).map(|(_,a)|*a)
}
fn glyph(b:u8)->[u8;7]{
    match b{
        b'A'=>[14,17,17,31,17,17,17],
        b'B'=>[30,17,17,30,17,17,30],
        b'C'=>[14,17,16,16,16,17,14],
        b'D'=>[30,17,17,17,17,17,30],
        b'E'=>[31,16,16,30,16,16,31],
        b'F'=>[31,16,16,30,16,16,16],
        b'G'=>[14,17,16,23,17,17,14],
        b'I'=>[31,4,4,4,4,4,31],
        b'K'=>[17,18,20,24,20,18,17],
        b'L'=>[16,16,16,16,16,16,31],
        b'M'=>[17,27,21,21,17,17,17],
        b'N'=>[17,25,21,19,17,17,17],
        b'O'=>[14,17,17,17,17,17,14],
        b'P'=>[30,17,17,30,16,16,16],
        b'Q'=>[14,17,17,17,21,18,13],
        b'R'=>[30,17,17,30,20,18,17],
        b'S'=>[15,16,16,14,1,1,30],
        b'T'=>[31,4,4,4,4,4,4],
        b'U'=>[17,17,17,17,17,17,14],
        b'V'=>[17,17,17,17,17,10,4],
        b'W'=>[17,17,17,21,21,21,10],
        b'Y'=>[17,17,10,4,4,4,4],
        _=>[0;7],
    }
}
fn text_pixel(text:&[u8],x:u16,y:u16,left:u16,top:u16,scale:u16)->bool{
    if x<left||y<top{return false;}
    let dx=(x-left)/scale;let dy=(y-top)/scale;
    if dy>=7||dx%6>=5{return false;}
    let Some(&b)=text.get(usize::from(dx/6))else{return false;};
    glyph(b)[usize::from(dy)]&(1<<(4-dx%6))!=0
}
pub fn white_pixel(x:u16,y:u16,wifi:WifiState)->bool{
    if x>=320||y>=240{return false;}
    if text_pixel(b"APPS",x,y,136,12,2){return true;}
    for (rect,action) in BUTTONS {
        let label:&[u8]=match action{
            MenuAction::Wifi=>match wifi{
                WifiState::Ap=>b"WIFI STOP AP",WifiState::Station|WifiState::Ready=>b"WIFI START AP",
                WifiState::Busy=>b"WIFI BUSY",WifiState::Unavailable=>b"WIFI UNAVAILABLE",
            },
            MenuAction::Qr=>if wifi==WifiState::Ap{b"QR CODE"}else{b"QR AP ONLY"},
            MenuAction::Timer=>b"TIMER TOGGLE",
            MenuAction::Back=>b"BACK TO FACE",
        };
        if rect.edge(x,y)||text_pixel(label,x,y,rect.x+12,rect.y+14,2){return true;}
    }
    false
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn hitboxes_match_bounds(){
        for (r,a) in BUTTONS{
            assert_eq!(hit(r.x,r.y),Some(a));
            assert_eq!(hit(r.x+r.w-1,r.y+r.h-1),Some(a));
            assert_eq!(hit(r.x+r.w,r.y),None);
            assert_eq!(hit(r.x,r.y+r.h),None);
            assert!(white_pixel(r.x,r.y,WifiState::Ap));
        }
        assert_eq!(hit(0,0),None);
        assert_eq!(hit(320,240),None);
    }
    #[test]fn every_label_letter_has_a_glyph(){
        for b in b"APPS WIFI STOP AP WIFI START AP WIFI BUSY WIFI UNAVAILABLE QR CODE QR AP ONLY TIMER TOGGLE BACK TO FACE"{
            if *b!=b' ' {assert_ne!(glyph(*b),[0;7]);}
        }
    }
    #[test]fn labels_and_background(){
        assert!(white_pixel(137+1,12,WifiState::Ap));
        assert!(!white_pixel(0,0,WifiState::Ap));
        assert!(!white_pixel(320,12,WifiState::Ap));
        assert_ne!((12..308).flat_map(|x|(42..84).map(move|y|white_pixel(x,y,WifiState::Ap))).filter(|b|*b).count(),
                   (12..308).flat_map(|x|(42..84).map(move|y|white_pixel(x,y,WifiState::Ready))).filter(|b|*b).count());
    }
}
