//! Source-backed Drawer rows from default-behavior/on-context-created.ts.
use crate::face::Emotion;
use super::{font,icons::{self,Icon},menu::{MenuAction,Screen,SURFACE,DIVIDER,TEXT,MUTED,BG}};
#[derive(Clone,Copy)]
enum Kind{Choice,Toggle,Action}
#[derive(Clone,Copy)]
struct Row{label:&'static str,kind:Kind,action:Option<MenuAction>,icon:Option<Icon>}
const fn row(label:&'static str,kind:Kind,action:Option<MenuAction>,icon:Option<Icon>)->Row{Row{label,kind,action,icon}}
use Kind::*;
use MenuAction::Navigate;
const MAIN:&[Row]=&[
    row("顔",Choice,Some(Navigate(Screen::FaceChoice)),None),
    row("表情",Choice,Some(Navigate(Screen::EmotionChoice)),None),
    row("吹き出し",Toggle,None,None),
    row("Speak",Action,None,None),
    row("手",Choice,None,None),
    row("カメラ",Action,None,None),
    row("見回す",Toggle,None,None),
    row("サーボ",Action,Some(Navigate(Screen::Head)),None),
    row("LED",Toggle,None,None),
    row("音を再生",Action,Some(MenuAction::Sound),None),
    row("録音と再生",Action,None,None),
    row("配色",Choice,None,None),
    row("Wi-Fi設定",Action,Some(Navigate(Screen::Wifi)),Some(Icon::Wifi)),
    row("アラーム設定",Action,Some(Navigate(Screen::Alarm)),Some(Icon::Clock)),
    row("設定",Action,Some(Navigate(Screen::Settings)),Some(Icon::Apps)),
    row("時計設定",Action,Some(Navigate(Screen::ClockSetup)),Some(Icon::Clock)),
];
const FACES:&[Row]=&[
    row("戻る",Action,Some(Navigate(Screen::Drawer)),Some(Icon::Back)),
    row("シンプル",Action,Some(Navigate(Screen::Drawer)),None),
    row("いぬ",Action,None,None),row("画像",Action,None,None),
    row("Deal with it",Action,None,None),row("ジト目",Action,None,None),
];
const EMOTIONS:&[Row]=&[
    row("戻る",Action,Some(Navigate(Screen::Drawer)),Some(Icon::Back)),
    row("通常",Action,Some(MenuAction::Expression(Emotion::Neutral)),None),
    row("うれしい",Action,Some(MenuAction::Expression(Emotion::Happy)),None),
    row("怒り",Action,Some(MenuAction::Expression(Emotion::Angry)),None),
    row("悲しい",Action,Some(MenuAction::Expression(Emotion::Sad)),None),
    row("暑い",Action,None,None),
    row("眠い",Action,Some(MenuAction::Expression(Emotion::Sleepy)),None),
];
pub fn is_drawer(screen:Screen)->bool{matches!(screen,Screen::Drawer|Screen::FaceChoice|Screen::EmotionChoice)}
fn rows(screen:Screen)->&'static[Row]{match screen{Screen::Drawer=>MAIN,Screen::FaceChoice=>FACES,Screen::EmotionChoice=>EMOTIONS,_=>&[]}}
fn height(row:Row)->u16{if matches!(row.kind,Choice){52}else{44}}
pub fn max_scroll(screen:Screen)->u16{rows(screen).iter().copied().map(height).sum::<u16>().saturating_sub(226)}
fn at(screen:Screen,y:u16)->Option<(usize,Row,u16)>{
    let mut top=0;
    for (i,&r) in rows(screen).iter().enumerate(){
        let h=height(r);
        if y>=top&&y<top+h{return Some((i,r,y-top));}
        top+=h;
    }
    None
}
pub fn hit(screen:Screen,y:u16)->Option<MenuAction>{at(screen,y)?.1.action}
fn emotion_label(e:Emotion)->&'static str{match e{Emotion::Neutral=>"通常",Emotion::Happy=>"うれしい",Emotion::Angry=>"怒り",Emotion::Sad=>"悲しい",Emotion::Sleepy=>"眠い",Emotion::Hot=>"暑い",_=>"-"}}
pub fn pixel(screen:Screen,x:u16,y:u16,emotion:Emotion,speaker:bool)->u32{
    let Some((i,r,local))=at(screen,y) else{return SURFACE;};
    let enabled=r.action.is_some()&&(r.action!=Some(MenuAction::Sound)||speaker);
    let ink=if enabled{TEXT}else{MUTED};
    let choice=matches!(r.kind,Choice);
    let selected=match screen{
        Screen::FaceChoice=>i==1,
        Screen::EmotionChoice=>r.action==Some(MenuAction::Expression(emotion)),
        _=>false,
    };
    let bg=if selected{DIVIDER}else{SURFACE};
    let text_left=if matches!(r.kind,Toggle)||r.icon.is_some(){36}else{12};
    let text_top=if choice{7}else{16};
    if font::pixel(r.label,x,local,text_left,text_top,12){return ink;}
    if choice{
        let value=match i{0=>"シンプル",1=>emotion_label(emotion),_=>"-"};
        if font::pixel(value,x,local,20,29,12)||font::pixel(">",x,local,142,29,12){return ink;}
    }
    if matches!(r.kind,Toggle)&&(12..28).contains(&x)&&(14..30).contains(&local){return 0x60666c;}
    if let Some(icon)=r.icon{
        match icons::pixel(icon,i32::from(x)-20,i32::from(local)-22){Some(true)=>return ink,Some(false)=>return BG,_=>{}}
    }
    if local==height(r)-1{DIVIDER}else{bg}
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn original_order_and_scroll(){
        assert_eq!(hit(Screen::Drawer,0),Some(Navigate(Screen::FaceChoice)));
        assert_eq!(hit(Screen::Drawer,51),Some(Navigate(Screen::FaceChoice)));
        assert_eq!(hit(Screen::Drawer,52),Some(Navigate(Screen::EmotionChoice)));
        assert_eq!(hit(Screen::Drawer,104),None);
        assert!(max_scroll(Screen::Drawer)>0);
        assert!(max_scroll(Screen::EmotionChoice)>0);
        assert_eq!(hit(Screen::EmotionChoice,44),Some(MenuAction::Expression(Emotion::Neutral)));
        assert_eq!(hit(Screen::EmotionChoice,220),None);
    }
}
