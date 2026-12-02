//! Native Rust SimpleFace task, no upstream avatar VM or JavaScript at runtime.
use embassy_time::{Duration, Instant, Timer};
use m5stack_avatar_rs::stackchan::AsyncDisplay;
use stackchan_super_core::face::{Motion, Pose, TILES, MAX_BAND_BYTES, render_band};
use log::{info, error};
use crate::board::DisplayTy;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering};
use stackchan_super_core::face::Emotion;
use stackchan_super_core::network::wifi::WifiQr;
use crate::network::{config, control};

use stackchan_super_core::ui::{QrWindow, QrPage, QrTap, QrAuto, QR_DISPLAY_MS, menu};
use menu::Screen;
use stackchan_super_core::power::{IdlePolicy,IdleStage};
static ACTIVITY:AtomicU32=AtomicU32::new(0);
pub fn note_activity(){ACTIVITY.fetch_add(1,Ordering::Relaxed);}
static SCREEN_REQUEST:AtomicU8=AtomicU8::new(0);
static SCREEN_VISIBLE:AtomicU8=AtomicU8::new(255);
static DRAWER_SCROLL:AtomicU16=AtomicU16::new(0);
pub fn drawer_scroll()->u16{DRAWER_SCROLL.load(Ordering::Relaxed)}
pub fn scroll_drawer(screen:Screen,delta:i32){
    let next=(i32::from(drawer_scroll())+delta).clamp(0,i32::from(stackchan_super_core::ui::menu::max_scroll(screen))) as u16;
    if next!=drawer_scroll(){SCREEN_VISIBLE.store(255,Ordering::Relaxed);DRAWER_SCROLL.store(next,Ordering::Relaxed);}
}
pub fn navigate(screen:Screen){note_activity();SCREEN_VISIBLE.store(255,Ordering::Relaxed);DRAWER_SCROLL.store(0,Ordering::Relaxed);SCREEN_REQUEST.store(screen as u8,Ordering::Relaxed);}
pub fn visible_screen()->Option<Screen>{let n=SCREEN_VISIBLE.load(Ordering::Relaxed);if n==255{None}else{Some(Screen::from_u8(n))}}
fn requested_screen()->Screen{Screen::from_u8(SCREEN_REQUEST.load(Ordering::Relaxed))}
async fn paint_menu(display:&mut DisplayTy,buf:&mut[u8;MAX_BAND_BYTES],screen:Screen,wifi:menu::WifiState,pose:Pose,status:stackchan_super_core::ui::status::Status,scroll:u16,speaker:bool,local:stackchan_super_core::ui::local_apps::View,idle:IdleStage)->bool{
    // Full composited draw on navigation; no second LCD owner or framebuffer.
    for y in (0..240).step_by(2){
        for row in 0..2{
            for x in 0..320{
                let value=menu::pixel_view(screen,x as u16,(y+row) as u16,wifi,status,scroll,pose.emotion,speaker,local).unwrap_or_else(||{
                    if if idle==IdleStage::Awake{stackchan_super_core::face::white_pixel(pose,x as u16,(y+row) as u16)}else{stackchan_super_core::power::idle::sleep_pixel(idle,x as u16,(y+row) as u16,0)}{0xffff}else{0}
                });
                let i=(row*320+x)*2;
                buf[i..i+2].copy_from_slice(&value.to_be_bytes());
            }
        }
        if display.blit(0,y as i32,320,2,&buf[..1280]).await.is_err(){return false;}
    }
    true
}
async fn sleep_marks(display:&mut DisplayTy,buf:&mut[u8;MAX_BAND_BYTES],step:u8)->bool{
    // The original Zzz region does not overlap the eyes or AppBar.
    for y in (63..117).step_by(2){
        for row in 0..2{for x in 244..320{
            let v=if stackchan_super_core::power::idle::sleep_pixel(IdleStage::Deep,x as u16,(y+row) as u16,step){255}else{0};
            let i=(row*76+x-244)*2;buf[i]=v;buf[i+1]=v;
        }}
        if display.blit(244,y as i32,76,2,&buf[..304]).await.is_err(){return false;}
    }
    true
}
fn current_status()->stackchan_super_core::ui::status::Status{
    use stackchan_super_core::ui::status::{Status,Network,Clock};
    let network=match control::state(){
        control::State::Ap=>Network::Ap,
        control::State::Station if control::sta_connected()=>Network::Connected,
        control::State::Station|control::State::Switching=>Network::Connecting,
        _=>Network::Offline,
    };
    let (battery,charging)=crate::runtime::wall_clock::battery();
    Status{clock:Clock::from_epoch(crate::runtime::wall_clock::now()),network,battery,charging}
}
fn menu_wifi()->menu::WifiState{
    match control::state(){
        control::State::Ap=>menu::WifiState::Ap,
        control::State::Station if control::ap_allowed()=>menu::WifiState::Station,
        control::State::OfflineReady=>menu::WifiState::Ready,
        control::State::Switching=>menu::WifiState::Busy,
        _=>menu::WifiState::Unavailable,
    }
}

static QR_TOGGLE:AtomicBool=AtomicBool::new(false);
static QR_VISIBLE:AtomicBool=AtomicBool::new(false);
static QR_PAGE:AtomicU8=AtomicU8::new(0);
static QR_SELECT:AtomicU8=AtomicU8::new(0);
pub fn qr_page()->Option<QrPage>{QrPage::from_u8(QR_PAGE.load(Ordering::Relaxed))}
pub fn qr_tap(x:u16,y:u16){
    if !qr_visible(){return;}
    match stackchan_super_core::ui::qr_hit(x,y,!config::WEB_TOKEN.is_empty()){
        Some(QrTap::Select(page))=>QR_SELECT.store(page as u8,Ordering::Relaxed),
        Some(QrTap::Close)=>{let _=toggle_qr();},
        None=>{},
    }
}
pub fn qr_visible()->bool{QR_VISIBLE.load(Ordering::Relaxed)}
pub fn toggle_qr()->bool{
    if control::state()!=control::State::Ap{return false;}
    QR_TOGGLE.store(true,Ordering::Relaxed);
    true
}

// Two full LCD scanlines fit in the existing 1440-byte DMA band buffer.
// The face task remains the only owner of the display.
async fn paint_setup(display: &mut DisplayTy, buf: &mut [u8; MAX_BAND_BYTES], qr: Option<(&WifiQr,QrPage)>) -> bool {
    const WIDTH: usize = 320;
    const ROWS: usize = 2;
    const LEN: usize = WIDTH * ROWS * 2;
    for y in (0..240).step_by(ROWS) {
        if qr.is_some() && control::state() != control::State::Ap { return false; }
        for row in 0..ROWS {
            for x in 0..WIDTH {
                let color = if let Some((q,page))=qr {
                    let yy=(y+row) as u16;
                    let xx=x as u16;
                    if yy<22 {
                        let left=xx<160;
                        let enabled=left||!config::WEB_TOKEN.is_empty();
                        let active=if left{page==QrPage::Wifi}else{page==QrPage::Browser};
                        let label=if left{"1. Wi-Fi"}else{"2. Browser"};
                        let center=if left{80}else{240};
                        let start=center-stackchan_super_core::ui::font::width(label,12)/2;
                        let ink=stackchan_super_core::ui::font::pixel(label,xx,yy,start,3,12);
                        if ink{menu::rgb565(if enabled{menu::TEXT}else{menu::MUTED})}
                        else if active{menu::rgb565(0x18516a)}else{menu::rgb565(menu::SURFACE)}
                    } else if yy>=218 {
                        let label="Close";
                        let start=160-stackchan_super_core::ui::font::width(label,12)/2;
                        if stackchan_super_core::ui::font::pixel(label,xx,yy,start,221,12){0xffff}else{menu::rgb565(menu::SURFACE)}
                    } else if q.white_pixel_in(x as i32,i32::from(yy),22,196){0xffff}else{0}
                }else{0};
                let i = (row * WIDTH + x) * 2;
                buf[i..i+2].copy_from_slice(&color.to_be_bytes());
            }
        }
        if display.blit(0, y as i32, WIDTH as u32, ROWS as u32, &buf[..LEN]).await.is_err() {
            return false;
        }
    }
    true
}

static REQUESTED: AtomicU8 = AtomicU8::new(0);
static APPLIED: AtomicU8 = AtomicU8::new(255);
fn encode(e: Emotion) -> u8 { match e { Emotion::Neutral=>0, Emotion::Happy=>1, Emotion::Angry=>2, Emotion::Sad=>3, Emotion::Sleepy=>4, _=>0 } }
fn decode(n:u8)->Option<Emotion>{match n{0=>Some(Emotion::Neutral),1=>Some(Emotion::Happy),2=>Some(Emotion::Angry),3=>Some(Emotion::Sad),4=>Some(Emotion::Sleepy),_=>None}}
pub fn request_expression(e:Emotion){note_activity();REQUESTED.store(encode(e),Ordering::Relaxed);}
pub fn expression_status()->(Emotion,Option<Emotion>){(decode(REQUESTED.load(Ordering::Relaxed)).unwrap_or(Emotion::Neutral),decode(APPLIED.load(Ordering::Relaxed)))}

#[embassy_executor::task]
pub async fn render(display: &'static mut DisplayTy) {
    let started = Instant::now().as_millis();
    let mut motion = Motion::new(0x53434641);
    let mut previous: Option<Pose> = None;
    let mut buf = [0u8; MAX_BAND_BYTES];
    let mut failures = 0u32;
    let mut qr_window=QrWindow::default();
    let mut qr_dirty = false;
    let mut qr_page=QrPage::Wifi;
    let mut qr_auto=QrAuto::default();
    let mut menu_drawn=None;
    let mut ring_previous:Option<Screen>=None;
    let mut idle=IdlePolicy::default();
    let mut idle_tick=started;
    let mut activity=ACTIVITY.load(Ordering::Relaxed);
    let mut last_mark=None;
    let mut frames = 0u32;
    let mut window_frames = 0u32;
    let mut window_draw_ms = 0u64;
    let mut max_draw_ms = 0u64;
    let mut window_start = started;
    let mut report_at = started.saturating_add(30_000);
    loop {
        let now = Instant::now().as_millis();
        let ringing=crate::runtime::ringing();
        if ringing&&ring_previous.is_none(){ring_previous=Some(requested_screen());navigate(Screen::Ringing);}
        else if !ringing{if let Some(previous_screen)=ring_previous.take(){navigate(previous_screen);}}
        let ap = control::state() == control::State::Ap;
        let toggle=QR_TOGGLE.swap(false,Ordering::Relaxed);
        // Complete the first face frame before presenting the setup overlay.
        let mut wanted=qr_window.observe(now,ap&&frames>0&&!ringing,toggle);
        let local_status=crate::runtime::status();
        let mic_busy=matches!(crate::runtime::mic::status().0,crate::runtime::mic::State::Queued|crate::runtime::mic::State::Recording);
        let head_busy=matches!(crate::runtime::head::status().0,crate::runtime::head::State::Queued|crate::runtime::head::State::Commanded);
        let ir_busy=matches!(crate::runtime::ir::status().0,crate::runtime::ir::State::Learning|crate::runtime::ir::State::Sending);
        let active=ACTIVITY.load(Ordering::Relaxed);
        if active!=activity||requested_screen()!=Screen::Face||ringing||wanted||qr_dirty||mic_busy||head_busy||ir_busy||matches!(local_status.sound,crate::runtime::SoundState::Queued|crate::runtime::SoundState::Playing){idle.activity();}else{idle.advance(now.saturating_sub(idle_tick).min(1_800_000) as u32);}
        activity=active;idle_tick=now;
        let stage=idle.stage();
        if wanted&&requested_screen()!=Screen::Face {navigate(Screen::Face);}
        let web_enabled=!config::WEB_TOKEN.is_empty();
        let selected=QrPage::from_u8(QR_SELECT.swap(0,Ordering::Relaxed));
        let automatic=qr_auto.observe(ap,control::ap_lease(),wanted&&qr_dirty&&qr_page==QrPage::Wifi,web_enabled);
        let next_page=if !qr_dirty { QrPage::Wifi }
            else if let Some(p)=selected {if p==QrPage::Browser&&!web_enabled{qr_page}else{p}}
            else if automatic {QrPage::Browser} else {qr_page};
        if wanted&&(!qr_dirty||next_page!=qr_page) {
            qr_page=next_page;
            QR_VISIBLE.store(false,Ordering::Relaxed);
            QR_PAGE.store(0,Ordering::Relaxed);
            let encoded=match qr_page{
                QrPage::Wifi=>WifiQr::new(config::AP_SSID,config::AP_PASSWORD),
                QrPage::Browser=>WifiQr::browser(),
            };
            if let Ok(qr) = encoded {
                // Mark dirty BEFORE transferring any credential-bearing pixels.
                qr_dirty = true;
                SCREEN_VISIBLE.store(255,Ordering::Relaxed);
                menu_drawn=None;
                APPLIED.store(255, Ordering::Relaxed);
                if paint_setup(display, &mut buf, Some((&qr,qr_page))).await && control::state()==control::State::Ap {
                    qr_window.drawn(Instant::now().as_millis());
                    QR_PAGE.store(qr_page as u8,Ordering::Relaxed);
                    QR_VISIBLE.store(true,Ordering::Relaxed);
                    info!("[wifi] qr=shown page={:?} duration_ms={}", qr_page, QR_DISPLAY_MS);
                } else {
                    qr_window.failed();
                    wanted=false;
                    error!("[wifi] qr=failed reason=lcd_or_session");
                }
            } else {
                qr_window.failed();
                wanted=false;
                error!("[wifi] qr=failed reason=encode");
            }
        }
        if qr_dirty {
            if wanted&&control::state()==control::State::Ap {
                // Keep overlay polling local; face draw status remains unconfirmed.
                Timer::after(Duration::from_millis(100)).await;
                continue;
            }
            QR_VISIBLE.store(false,Ordering::Relaxed);
            QR_PAGE.store(0,Ordering::Relaxed);
            if !paint_setup(display, &mut buf, None).await {
                qr_window.failed();
                error!("[wifi] qr=clear_failed reason=lcd");
                Timer::after(Duration::from_millis(500)).await;
                continue;
            }
            qr_dirty = false;
            menu_drawn=None;
            previous = None;
            info!("[wifi] qr=hidden");
        }
        let mut pose = motion.at(now.saturating_sub(started));
        pose.emotion = decode(REQUESTED.load(Ordering::Relaxed)).unwrap_or(Emotion::Neutral);
        let screen=requested_screen();
        let wifi=menu_wifi();
        let status=current_status();
        let scroll=drawer_scroll();
        let speaker=crate::runtime::status().speaker;
        let local=if stackchan_super_core::ui::local_apps::is_local(screen){crate::runtime::local_view()}else{stackchan_super_core::ui::local_apps::View::default()};
        let view_emotion=if stackchan_super_core::ui::drawer::is_drawer(screen){Some(pose.emotion)}else{None};
        // First face transfer remains measured by the existing boot path.
        if frames>0 {
            let key=(screen,wifi,status,scroll,speaker,view_emotion,local,stage);
            if menu_drawn!=Some(key){
                SCREEN_VISIBLE.store(255,Ordering::Relaxed);
                APPLIED.store(255,Ordering::Relaxed);
                if !paint_menu(display,&mut buf,screen,wifi,pose,status,scroll,speaker,local,stage).await{
                    menu_drawn=None;
                    error!("[ui] state=draw_failed");
                    Timer::after(Duration::from_millis(500)).await;
                    continue;
                }
                menu_drawn=Some(key);
                last_mark=None;
                SCREEN_VISIBLE.store(screen as u8,Ordering::Relaxed);
                previous=None;
            }
            if screen==Screen::Face&&stage!=IdleStage::Awake{
                if stage==IdleStage::Deep{
                    let step=((now/250)%12) as u8;
                    if last_mark!=Some(step){if !sleep_marks(display,&mut buf,step).await{menu_drawn=None;error!("[idle-face] state=draw_failed");}else{last_mark=Some(step);}}
                }
                Timer::after(Duration::from_millis(100)).await;continue;
            }
            if screen!=Screen::Face{
                Timer::after(Duration::from_millis(100)).await;
                continue;
            }
        }
        if previous != Some(pose) {
            let mut ok = true;
            'tiles: for tile in TILES {
                let mut row = 0;
                while row < tile.h {
                    let rows = (tile.h-row).min(8);
                    let len = render_band(pose,tile,row,rows,&mut buf).expect("validated band");
                    if let Err(e) = display.blit(i32::from(tile.x),i32::from(tile.y+row),u32::from(tile.w),u32::from(rows),&buf[..len]).await {
                        error!("[face] state=failed reason={:?}",e);
                        ok = false;
                        break 'tiles;
                    }
                    row += rows;
                }
            }
            if ok {
                let finished = Instant::now().as_millis();
                let draw_ms = finished.saturating_sub(now);
                if frames == 0 {
                    info!("[startup] component=face-first-frame state=done elapsed_ms={} draw_ms={}",finished.saturating_sub(started),draw_ms);
                }
                window_frames = window_frames.saturating_add(1);
                window_draw_ms = window_draw_ms.saturating_add(draw_ms);
                max_draw_ms = max_draw_ms.max(draw_ms);
                frames = frames.saturating_add(1);
                previous = Some(pose);
                APPLIED.store(encode(pose.emotion),Ordering::Relaxed);
                failures = 0;
            } else {
                previous = None;
                APPLIED.store(255,Ordering::Relaxed);
                failures = failures.saturating_add(1);
                if failures >= 3 {
                    error!("[FATAL] STEP=FACE_DRAW REASON=three consecutive LCD errors");
                    loop {Timer::after(Duration::from_secs(60)).await;}
                }
            }
        }
        let sampled = Instant::now().as_millis();
        if sampled >= report_at {
            let window_ms = sampled.saturating_sub(window_start);
            let avg_draw_ms = window_draw_ms.checked_div(u64::from(window_frames)).unwrap_or(0);
            info!("[face] state=alive updated_frames={} uptime_ms={} window_frames={} window_ms={} avg_draw_ms={} max_draw_ms={}",
                frames,sampled.saturating_sub(started),window_frames,window_ms,avg_draw_ms,max_draw_ms);
            window_frames=0;
            window_draw_ms=0;
            max_draw_ms=0;
            window_start=sampled;
            report_at=sampled.saturating_add(30_000);
        }
        Timer::after(Duration::from_millis(33)).await;
    }
}
