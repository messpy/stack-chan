//! Geometry from archive-timer-ui.js, archive-alarm-ui.js and settings-view.ts.
use crate::apps::{timer::controller::Phase,alarm::Phase as AlarmPhase,reminder::{Kind,Tone,Sounds,Row,CAPACITY}};
use super::{font,icons::{self,Icon},menu::{Screen,MenuAction,BG,SURFACE,TEXT,MUTED,DIVIDER,ACCENT}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action{TimerPreset(u16),TimerAdjust(i16),TimerStart,TimerCancel,AlarmHour(i8),AlarmMinute(i8),AlarmRepeat,AlarmArm,AlarmCancel,AlarmStop,ReservationNext,ReservationPrev,ReservationCancel,ReminderTone(Option<Kind>,Tone),Volume(u8),IrSend,Head(crate::motion::Direction),ClockAdjust(i8),ClockNext,ClockSave,SaveSettings,StopRinging,ToggleStatusBar,IdlePreset(u8)}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Draft{pub seconds:u16,pub hour:u8,pub minute:u8,pub daily:bool}
impl Draft{pub const fn new()->Self{Self{seconds:180,hour:7,minute:0,daily:true}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct View{pub clock_parts:crate::system::rtc::Parts,pub clock_field:u8,pub clock_result:u8,pub rtc_state:u8,pub ir_state:u8,pub ir_count:usize,pub head_state:u8,pub draft:Draft,pub phase:Phase,pub remaining:u32,pub alarm:AlarmPhase,pub armed_hour:u8,pub armed_minute:u8,pub armed_daily:bool,pub selected:Option<Row>,pub count:u8,pub sounds:Sounds,pub appearance:crate::power::idle::Appearance,pub storage_state:u8,pub clock_ready:bool,pub ring_clock:Option<(u8,u8)>,pub sd_alarm_name:Option<crate::apps::reminder::sd_alarm::Name>,pub sd_alarm_fallback:bool,pub sd_preview:bool,pub volume:u8,pub speaker:bool}
impl Default for View{fn default()->Self{Self{clock_parts:crate::system::rtc::Parts::initial(),clock_field:0,clock_result:0,rtc_state:0,ir_state:0,ir_count:0,head_state:0,draft:Draft::new(),phase:Phase::Idle,remaining:0,alarm:AlarmPhase::Idle,armed_hour:7,armed_minute:0,armed_daily:true,selected:None,count:0,sounds:Sounds::new(),appearance:crate::power::idle::Appearance::defaults(),storage_state:0,clock_ready:false,ring_clock:None,sd_alarm_name:None,sd_alarm_fallback:false,sd_preview:false,volume:30,speaker:false}}}
pub fn is_local(s:Screen)->bool{matches!(s,Screen::Timer|Screen::Alarm|Screen::Reservations|Screen::Settings|Screen::Volume|Screen::Appearance|Screen::Ir|Screen::Head|Screen::ClockSetup|Screen::Ringing|Screen::Appearance)}
#[derive(Clone,Copy)]
struct Button{x:u16,y:u16,w:u16,h:u16,label:&'static str,action:MenuAction}
const fn b(x:u16,y:u16,w:u16,h:u16,label:&'static str,action:MenuAction)->Button{Button{x,y,w,h,label,action}}
use MenuAction::{Local,Navigate};
use Action::*;
const TIMER:&[Button]=&[
 b(8,94,70,30,"10秒",Local(TimerPreset(10))),b(86,94,70,30,"1分",Local(TimerPreset(60))),b(164,94,70,30,"3分",Local(TimerPreset(180))),b(242,94,70,30,"5分",Local(TimerPreset(300))),
 b(8,124,148,32,"-1分",Local(TimerAdjust(-60))),b(164,124,148,32,"+1分",Local(TimerAdjust(60))),
 b(8,162,304,34,"開始",Local(TimerStart)),b(8,202,304,32,"予約一覧・解除",Navigate(Screen::Reservations))];
const ALARM:&[Button]=&[
 b(10,80,68,34,"時 -",Local(AlarmHour(-1))),b(87,80,68,34,"時 +",Local(AlarmHour(1))),b(165,80,68,34,"分 -",Local(AlarmMinute(-1))),b(242,80,68,34,"分 +",Local(AlarmMinute(1))),
 b(10,120,300,34,"繰り返し",Local(AlarmRepeat)),b(10,160,145,34,"登録",Local(AlarmArm)),b(165,160,145,34,"予約一覧",Navigate(Screen::Reservations))];
const LIST:&[Button]=&[b(10,116,300,38,"この予約を解除",Local(ReservationCancel)),b(10,160,92,36,"前へ",Local(ReservationPrev)),b(114,160,92,36,"次へ",Local(ReservationNext)),b(218,160,92,36,"設定",Navigate(Screen::Alarm))];
const SETTINGS:&[Button]=&[b(0,40,320,44,"Wi-Fi設定",Navigate(Screen::Wifi)),b(0,84,320,44,"音量",Navigate(Screen::Volume)),b(0,128,320,44,"画面・スリープ",Navigate(Screen::Appearance)),b(0,172,320,44,"保存して再起動",Local(SaveSettings))];
const APPEARANCE:&[Button]=&[
 b(8,48,304,36,"ステータスバー",Local(ToggleStatusBar)),
 b(8,118,148,34,"1分 / 5分",Local(IdlePreset(0))),b(164,118,148,34,"5分 / 15分",Local(IdlePreset(1))),
 b(8,158,148,34,"10分 / 30分",Local(IdlePreset(2))),b(164,158,148,34,"無効",Local(IdlePreset(3))),
 b(8,200,304,34,"設定へ戻る",Navigate(Screen::Settings))];
const IR:&[Button]=&[b(8,170,304,30,"試送信",Local(IrSend)),b(8,206,304,30,"スマホで設定",Navigate(Screen::Wifi))];
const HEAD:&[Button]=&[b(112,65,96,40,"上",Local(Head(crate::motion::Direction::Up))),b(8,113,96,40,"左",Local(Head(crate::motion::Direction::Left))),b(112,113,96,40,"中央",Local(Head(crate::motion::Direction::Center))),b(216,113,96,40,"右",Local(Head(crate::motion::Direction::Right))),b(112,161,96,40,"下",Local(Head(crate::motion::Direction::Down)))];
const CLOCK:&[Button]=&[b(8,114,92,38,"-",Local(ClockAdjust(-1))),b(114,114,92,38,"項目を切替",Local(ClockNext)),b(220,114,92,38,"+",Local(ClockAdjust(1))),b(8,164,304,42,"この日時を保存",Local(ClockSave))];
const RINGING:&[Button]=&[b(12,122,296,104,"停止",Local(StopRinging))];
fn buttons(s:Screen)->&'static[Button]{match s{Screen::Timer=>TIMER,Screen::Alarm=>ALARM,Screen::Reservations=>LIST,Screen::Settings=>SETTINGS,Screen::Appearance=>APPEARANCE,Screen::Ir=>IR,Screen::Head=>HEAD,Screen::ClockSetup=>CLOCK,Screen::Ringing=>RINGING,_=>&[]}}
fn contains(b:Button,x:u16,y:u16)->bool{x>=b.x&&x<b.x+b.w&&y>=b.y&&y<b.y+b.h}
pub fn volume_hit(x:u16)->Option<MenuAction>{Some(Local(Volume(((u32::from(x.clamp(24,296)-24)*100+136)/272) as u8)))}
pub fn hit(s:Screen,x:u16,y:u16)->Option<MenuAction>{
    if x>=320||y>=240||!is_local(s){return None;}
    if s!=Screen::Ringing&&y<if matches!(s,Screen::Settings|Screen::Volume|Screen::Appearance){40}else{44}&&x<44{return Some(Navigate(if matches!(s,Screen::Volume|Screen::Appearance){Screen::Settings}else{Screen::Face}));}
    if s==Screen::Volume&&(98..150).contains(&y){return volume_hit(x);}
    buttons(s).iter().find(|b|contains(**b,x,y)).map(|b|b.action)
}
fn centered(t:&str,x:u16,y:u16,cx:u16,top:u16,size:u16)->bool{font::pixel(t,x,y,cx.saturating_sub(font::width(t,size)/2),top,size)}
fn digits(h:u32,m:u32)->[u8;5]{let h=h.min(99);let m=m.min(59);[b'0'+(h/10) as u8,b'0'+(h%10) as u8,b':',b'0'+(m/10) as u8,b'0'+(m%10) as u8]}
fn timer_digits(n:u32)->[u8;6]{let m=(n/60).min(120);let s=n%60;[if m>=100{b'0'+(m/100) as u8}else{b' '},b'0'+(m/10%10) as u8,b'0'+(m%10) as u8,b':',b'0'+(s/10) as u8,b'0'+(s%10) as u8]}
pub fn pixel(s:Screen,x:u16,y:u16,v:View)->Option<u32>{
    if !is_local(s){return None;}
    let dark=matches!(s,Screen::Settings|Screen::Volume|Screen::Appearance);
    let bar=if dark{40}else{44};
    if y<bar{
        let title=match s{Screen::Timer=>"タイマー",Screen::Alarm=>"アラーム",Screen::Reservations=>"アラーム・タイマー",Screen::Settings=>"設定",Screen::Appearance=>"画面・スリープ",Screen::Ir=>"赤外線リモコン",Screen::Head=>"サーボ",Screen::ClockSetup=>"本体の時計（日本時間）",Screen::Ringing=>if v.sd_preview{"試聴"}else if v.alarm==AlarmPhase::Ringing{"アラーム"}else{"タイマー終了"},_=>"音量"};
        return Some(if (s!=Screen::Ringing&&icons::pixel(Icon::Back,i32::from(x)-22,i32::from(y)-22)==Some(true))||font::pixel(title,x,y,48,14,12){TEXT}else{SURFACE});
    }
    for &b in buttons(s){
        if !contains(b,x,y){continue;}
        let (label,enabled)=match b.action{
            Local(TimerStart)=>(if usize::from(v.count)>=CAPACITY{"予約上限"}else{"開始"},usize::from(v.count)<CAPACITY),
            Local(TimerPreset(_)|TimerAdjust(_))=>(b.label,true),
            Local(IrSend)=>(b.label,v.ir_count>0&&matches!(v.ir_state,1|3|5|6|7)),
            Local(Head(_))=>(b.label,matches!(v.head_state,2|5)),
            Local(AlarmHour(_)|AlarmMinute(_))=>(b.label,true),
            Local(AlarmRepeat)=>(if v.draft.daily{"繰り返し: 毎日"}else{"繰り返し: 1回"},true),
            Local(AlarmArm)=>(if usize::from(v.count)>=CAPACITY{"予約上限"}else{"登録"},v.clock_ready&&usize::from(v.count)<CAPACITY),
            Local(ReservationCancel)=>(b.label,v.selected.is_some()),
            Local(ToggleStatusBar)=>(if v.appearance.status_bar{"ステータスバー: 表示"}else{"ステータスバー: 非表示"},true),
            Local(SaveSettings)=>(match v.storage_state{0=>"保存領域なし",3=>"保存中",4=>"設定保存済み",5=>"保存失敗・再試行",_=>"保存して再起動"},matches!(v.storage_state,1|4|5)),
            _=>(b.label,true),
        };
        let bg=if !enabled{0x60666c}else if s==Screen::Ringing{0xc12d3c}else if s==Screen::Alarm||s==Screen::Reservations{0x236a5a}else{SURFACE};
        return Some(if centered(label,x,y,b.x+b.w/2,b.y+(b.h-12)/2,12){TEXT}else{bg});
    }
    let mut clock=[b'-',b'-',b':',b'-',b'-'];
    let mut note="";
    if s==Screen::Timer{
        let n=u32::from(v.draft.seconds);
        let t=timer_digits(n);
        if centered(core::str::from_utf8(&t).unwrap_or("--:--").trim_start(),x,y,160,48,24){return Some(0);}
        note="時間を選んで開始";
    }else if s==Screen::Alarm{
        clock=digits(u32::from(v.draft.hour),u32::from(v.draft.minute));
        note=if !v.clock_ready{"時刻未同期"}else if v.alarm==AlarmPhase::Ringing{"鳴動中"}else{"時刻を選んで登録"};
    }
    if matches!(s,Screen::Timer|Screen::Alarm){
        if s==Screen::Alarm&&centered(core::str::from_utf8(&clock).unwrap_or("--:--"),x,y,160,48,24){return Some(0);}
        let top=if s==Screen::Timer{78}else{202};
        if centered(note,x,y,160,top,12){return Some(0);}
    }
    if s==Screen::Reservations{
        let count=[b'0'+v.count.min(9),b'/',b'0'+CAPACITY as u8];
        if centered(core::str::from_utf8(&count).unwrap_or(""),x,y,160,52,12){return Some(0);}
        if let Some(row)=v.selected{
            let label=if row.ringing{"鳴動中"}else if row.kind==Kind::Timer{"タイマー 残り"}else if row.daily{"アラーム 毎日"}else{"アラーム 1回"};
            let a=digits(u32::from(row.hour),u32::from(row.minute));
            let t=timer_digits(row.remaining);
            let value=if row.kind==Kind::Timer{core::str::from_utf8(&t).unwrap_or("")}else{core::str::from_utf8(&a).unwrap_or("")};
            if centered(label,x,y,160,74,12)||centered(value,x,y,160,92,12){return Some(0);}
        }else if centered("予約なし・前へ次へで選択",x,y,160,78,12){return Some(0);}
    }
    if s==Screen::Ringing{
        let alarm=v.alarm==AlarmPhase::Ringing;
        let timer=v.phase==Phase::Ringing;
        let time=if v.sd_preview{None}else if alarm{Some((v.armed_hour,v.armed_minute))}else{v.ring_clock};
        let clock=time.map_or(*b"--:--",|(h,m)|digits(u32::from(h),u32::from(m)));
        let clock=core::str::from_utf8(&clock).unwrap_or("--:--");
        let alarm_name=if v.sd_alarm_fallback{"アラーム: 内蔵音に切替"}else if let Some(ref name)=v.sd_alarm_name{name.as_str()}else{match v.sounds.alarm{Tone::Standard=>"アラーム: 内蔵 標準",Tone::Low=>"アラーム: 内蔵 低音",Tone::High=>"アラーム: 内蔵 高音"}};
        // Limit to the visible screen width without splitting UTF-8.
        let mut end=0;let mut width=0u16;
        for (i,ch) in alarm_name.char_indices(){let mut tmp=[0;4];let n=font::width(ch.encode_utf8(&mut tmp),12);if width.saturating_add(n)>300{break;}width+=n;end=i+ch.len_utf8();}
        let alarm_name=&alarm_name[..end];
        let timer_name=match v.sounds.timer{Tone::Standard=>"タイマー: 内蔵 標準",Tone::Low=>"タイマー: 内蔵 低音",Tone::High=>"タイマー: 内蔵 高音"};
        let text=centered(clock,x,y,160,46,24)
            || (alarm&&centered(alarm_name,x,y,160,82,12))
            || (timer&&centered(timer_name,x,y,160,if alarm{101}else{82},12));
        return Some(if text{0}else{0xfff4e6});
    }
    if s==Screen::ClockSetup{
        let bytes=v.clock_parts.bytes();
        let t=core::str::from_utf8(&bytes).unwrap_or("");
        if centered(t,x,y,160,54,12){return Some(0);}
        let field=["年","月","日","時","分"].get(usize::from(v.clock_field)).copied().unwrap_or("年");
        if centered("変更する項目:",x,y,128,82,12)||font::pixel(field,x,y,205,82,12){return Some(0);}
        let note=match v.clock_result{2=>"日時を確認してください",1=>match v.rtc_state{1=>"RTC保存中",2=>"RTCにも保存しました",3=>"RTCへ保存できませんでした",_=>"時刻設定済み"},_=>""};
        if centered(note,x,y,160,215,12){return Some(0);}
    }
    if s==Screen::Ir{
        let state=match v.ir_state{0=>"利用不可",2=>"受信待ち",4=>"送信中",5=>"送信済み・家電未確認",6=>"受信時間切れ",7=>"失敗",_=>"設定・登録はスマホ操作から"};
        if centered(state,x,y,160,70,12)||centered(if v.ir_count>0{"登録あり"}else{"登録なし"},x,y,160,102,12){return Some(0);}
    }
    if s==Screen::Head&&centered(if matches!(v.head_state,2|5){"操作可能"}else{"利用不可・処理中"},x,y,160,205,12){return Some(0);}
    if s==Screen::Appearance{
        let a=v.appearance;
        let text=if (a.drowsy_seconds,a.sleep_seconds)==(0,0){"自動スリープ: 無効"}else if (a.drowsy_seconds,a.sleep_seconds)==(60,300){"現在: 1分 / 5分"}else if (a.drowsy_seconds,a.sleep_seconds)==(300,900){"現在: 5分 / 15分"}else if (a.drowsy_seconds,a.sleep_seconds)==(600,1800){"現在: 10分 / 30分"}else{"現在: カスタム設定"};
        if centered(text,x,y,160,94,12){return Some(TEXT);}
    }
    if s==Screen::Volume{
        let n=v.volume.min(100);let bytes=[b'0'+n/100,b'0'+n/10%10,b'0'+n%10,b'%'];
        let t=core::str::from_utf8(&bytes).unwrap_or("000%");
        let t=if n==0{"0%"}else{t.trim_start_matches('0')};
        if font::pixel("音量:",x,y,16,62,12)||font::pixel(t,x,y,80,62,12){return Some(TEXT);}
        let knob=24+u16::from(n)*272/100;
        if (113..135).contains(&y)&&x.abs_diff(knob)<=7{return Some(if v.speaker{ACCENT}else{MUTED});}
        if (122..126).contains(&y)&&(24..296).contains(&x){return Some(if x<=knob&&v.speaker{ACCENT}else{DIVIDER});}
        if font::pixel(if v.speaker{"指を離すと確認音を再生します"}else{"利用不可"},x,y,16,176,12){return Some(MUTED);}
    }
    Some(if dark{BG}else{TEXT})
}
#[cfg(test)]mod tests{use super::*;#[test]fn timer_full_range(){assert_eq!(timer_digits(7200),*b"120:00");assert_eq!(timer_digits(10),*b" 00:10");}#[test]fn original_timer_bounds(){
 assert_eq!(hit(Screen::Timer,8,94),Some(Local(TimerPreset(10))));
 assert_eq!(hit(Screen::Timer,8,93),None);
 assert_eq!(hit(Screen::Timer,310,233),Some(Navigate(Screen::Reservations)));
 assert_eq!(volume_hit(0),Some(Local(Volume(0))));assert_eq!(volume_hit(319),Some(Local(Volume(100))));
 assert_eq!(hit(Screen::Alarm,10,160),Some(Local(AlarmArm)));
 assert_eq!(pixel(Screen::Timer,0,100,View::default()),Some(TEXT));
}}

#[cfg(test)]mod ringing_display_tests{
    use super::*;
    #[test]fn alarm_uses_scheduled_time_timer_uses_clock(){
        let mut v=View::default();v.alarm=AlarmPhase::Ringing;v.armed_hour=7;v.armed_minute=30;v.ring_clock=Some((8,15));
        let a=v;
        v.ring_clock=Some((9,20));
        for y in 44..76{for x in 0..320{assert_eq!(pixel(Screen::Ringing,x,y,a),pixel(Screen::Ringing,x,y,v));}}
        v.alarm=AlarmPhase::Idle;v.phase=Phase::Ringing;let mut other=v;other.ring_clock=Some((8,15));
        assert!((44..76).any(|y|(0..320).any(|x|pixel(Screen::Ringing,x,y,v)!=pixel(Screen::Ringing,x,y,other))));
        assert_eq!(hit(Screen::Ringing,160,180),Some(Local(StopRinging)));
    }
}
