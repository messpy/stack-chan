//! Native Rust SimpleFace task, no upstream avatar VM or JavaScript at runtime.
use embassy_time::{Duration, Instant, Timer};
use stackchan_super_core::face::{Motion, Pose, TILES, MAX_BAND_BYTES, render_band};
use log::{info, error};
use crate::board::DisplayTy;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering};
use stackchan_super_core::face::Emotion;
use stackchan_super_core::network::wifi::WifiQr;
use crate::network::{config, control};

use stackchan_super_core::ui::{QrWindow, QR_DISPLAY_MS, menu};
use menu::Screen;
use stackchan_super_core::power::{IdlePolicy,IdleStage};
use stackchan_super_core::power::idle::Appearance;
use core::cell::Cell;
use critical_section::Mutex;
static APPEARANCE:Mutex<Cell<Appearance>>=Mutex::new(Cell::new(Appearance::defaults()));
static IDLE_STAGE:AtomicU8=AtomicU8::new(0);
static IDLE_MS:AtomicU32=AtomicU32::new(0);
static BAR_REVEAL:AtomicBool=AtomicBool::new(false);
pub fn appearance()->Appearance{critical_section::with(|cs|APPEARANCE.borrow(cs).get())}
pub fn set_appearance(a:Appearance)->Result<(),stackchan_super_core::Error>{
    if !a.valid(){return Err(stackchan_super_core::Error::InvalidInput);}
    critical_section::with(|cs|APPEARANCE.borrow(cs).set(a));note_activity();Ok(())
}
pub fn idle_status()->(IdleStage,u32){(match IDLE_STAGE.load(Ordering::Relaxed){1=>IdleStage::Drowsy,2=>IdleStage::Deep,_=>IdleStage::Awake},IDLE_MS.load(Ordering::Relaxed))}
pub fn reveal_bar(){BAR_REVEAL.store(true,Ordering::Relaxed);note_activity();}
pub fn bar_visible()->bool{appearance().status_bar||BAR_REVEAL.load(Ordering::Relaxed)}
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
pub fn navigate(screen:Screen){BAR_REVEAL.store(false,Ordering::Relaxed);note_activity();SCREEN_VISIBLE.store(255,Ordering::Relaxed);DRAWER_SCROLL.store(0,Ordering::Relaxed);SCREEN_REQUEST.store(screen as u8,Ordering::Relaxed);}
pub fn file_stop_hit(x: u16, y: u16) -> bool {
    (108..212).contains(&x) && (192..228).contains(&y)
}
pub fn visible_screen()->Option<Screen>{let n=SCREEN_VISIBLE.load(Ordering::Relaxed);if n==255{None}else{Some(Screen::from_u8(n))}}
fn requested_screen()->Screen{Screen::from_u8(SCREEN_REQUEST.load(Ordering::Relaxed))}
async fn paint_menu(display:&DisplayTy,buf:&mut[u8;MAX_BAND_BYTES],screen:Screen,wifi:menu::WifiState,pose:Pose,status:stackchan_super_core::ui::status::Status,scroll:u16,speaker:bool,local:stackchan_super_core::ui::local_apps::View,idle:IdleStage,bar:bool,file_playing:bool)->bool{
    // Full composited draw on navigation; no second LCD owner or framebuffer.
    for y in (0..240).step_by(2){
        for row in 0..2{
            for x in 0..320{
                let chrome=if screen==Screen::Face&&!bar{None}else{menu::pixel_view(screen,x as u16,(y+row) as u16,wifi,status,scroll,pose.emotion,speaker,local)};
                let chrome = if file_playing && file_stop_hit(x as u16, (y + row) as u16) {
                    let text = stackchan_super_core::ui::font::pixel("停止", x as u16, (y + row) as u16, 144, 202, 16);
                    Some(if text { 0xffff } else { 0xc208 })
                } else { chrome };
                let value=chrome.unwrap_or_else(||{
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
async fn sleep_marks(display:&DisplayTy,buf:&mut[u8;MAX_BAND_BYTES],step:u8)->bool{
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
pub fn qr_tap(x:u16,y:u16){
    if qr_visible()&&stackchan_super_core::ui::qr_close_hit(x,y){let _=toggle_qr();}
}
pub fn qr_visible()->bool{QR_VISIBLE.load(Ordering::Relaxed)}
pub fn toggle_qr()->bool{
    if control::state()!=control::State::Ap{return false;}
    QR_TOGGLE.store(true,Ordering::Relaxed);
    true
}

// Two full LCD scanlines fit in the existing 1440-byte DMA band buffer.
// The face task remains the only owner of the display.
async fn paint_setup(display: &DisplayTy, buf: &mut [u8; MAX_BAND_BYTES], qr: Option<(&WifiQr,Option<&WifiQr>)>) -> bool {
    const WIDTH: usize = 320;
    const ROWS: usize = 2;
    const LEN: usize = WIDTH * ROWS * 2;
    for y in (0..240).step_by(ROWS) {
        if qr.is_some() && control::state() != control::State::Ap { return false; }
        for row in 0..ROWS {
            for x in 0..WIDTH {
                let color = if let Some((wifi,browser))=qr {
                    stackchan_super_core::ui::qr_screen_pixel(wifi,browser,x as u16,(y+row) as u16)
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
pub async fn render(display: &'static DisplayTy) {
    let started = Instant::now().as_millis();
    let mut motion = Motion::new(0x53434641);
    let mut previous: Option<Pose> = None;
    let mut buf = [0u8; MAX_BAND_BYTES];
    let mut failures = 0u32;
    let mut qr_window=QrWindow::default();
    let mut qr_dirty = false;
    let mut menu_drawn=None;
    let mut ring_previous:Option<Screen>=None;
    let mut idle=IdlePolicy::default();
    let mut idle_tick=started;
    let mut reveal_until=0u64;
    let mut last_reveal=false;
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
        let file_playing = crate::runtime::sound::file_playing();
        if ringing {
            ring_previous.get_or_insert_with(requested_screen);
            let target = if file_playing { Screen::Face } else { Screen::Ringing };
            if requested_screen() != target { navigate(target); }
        } else if let Some(previous_screen) = ring_previous.take() {
            navigate(previous_screen);
        }
        let ap = control::state() == control::State::Ap;
        let toggle=QR_TOGGLE.swap(false,Ordering::Relaxed);
        // Complete the first face frame before presenting the setup overlay.
        let mut wanted=qr_window.observe(now,ap&&frames>0&&!ringing,toggle);
        let local_status=crate::runtime::status();
        let mic_busy=matches!(crate::runtime::mic::status().0,crate::runtime::mic::State::Queued|crate::runtime::mic::State::Recording);
        let head_busy=matches!(crate::runtime::head::status().0,crate::runtime::head::State::Queued|crate::runtime::head::State::Commanded);
        let ir_busy=matches!(crate::runtime::ir::status().0,crate::runtime::ir::State::Learning|crate::runtime::ir::State::Sending);
        let appearance=appearance();
        let _=idle.configure(appearance);
        let reveal=BAR_REVEAL.load(Ordering::Relaxed);
        if reveal&&!last_reveal{reveal_until=now.saturating_add(5000);}
        if reveal&&now>=reveal_until{BAR_REVEAL.store(false,Ordering::Relaxed);}
        last_reveal=BAR_REVEAL.load(Ordering::Relaxed);
        let bar=appearance.status_bar||last_reveal;
        let active=ACTIVITY.load(Ordering::Relaxed);
        if active!=activity||requested_screen()!=Screen::Face||ringing||wanted||qr_dirty||mic_busy||head_busy||ir_busy||crate::runtime::camera::busy()||matches!(crate::runtime::sound::clip_status().0,crate::runtime::sound::ClipState::Playing|crate::runtime::sound::ClipState::Queued)||matches!(local_status.sound,crate::runtime::SoundState::Queued|crate::runtime::SoundState::Playing){idle.activity();}else{idle.advance(now.saturating_sub(idle_tick).min(86_400_000) as u32);}
        activity=active;idle_tick=now;
        let stage=idle.stage();
        IDLE_STAGE.store(match stage{IdleStage::Awake=>0,IdleStage::Drowsy=>1,IdleStage::Deep=>2},Ordering::Relaxed);
        IDLE_MS.store(idle.elapsed_ms(),Ordering::Relaxed);
        if wanted&&requested_screen()!=Screen::Face {navigate(Screen::Face);}
        if wanted&&!qr_dirty {
            QR_VISIBLE.store(false,Ordering::Relaxed);
            let encoded=WifiQr::new(config::AP_SSID,config::AP_PASSWORD).and_then(|wifi|{
                let browser=if config::WEB_TOKEN.is_empty(){None}else{Some(WifiQr::browser()?)};
                Ok((wifi,browser))
            });
            if let Ok((wifi,browser)) = encoded {
                // Mark dirty BEFORE transferring any credential-bearing pixels.
                qr_dirty = true;
                SCREEN_VISIBLE.store(255,Ordering::Relaxed);
                menu_drawn=None;
                APPLIED.store(255, Ordering::Relaxed);
                if paint_setup(display, &mut buf, Some((&wifi,browser.as_ref()))).await && control::state()==control::State::Ap {
                    qr_window.drawn(Instant::now().as_millis());
                    QR_VISIBLE.store(true,Ordering::Relaxed);
                    info!("[wifi] qr=shown wifi=true browser={} duration_ms={}", browser.is_some(), QR_DISPLAY_MS);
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
            let key=(screen,wifi,status,scroll,speaker,view_emotion,local,stage,bar,file_playing);
            if menu_drawn!=Some(key){
                SCREEN_VISIBLE.store(255,Ordering::Relaxed);
                APPLIED.store(255,Ordering::Relaxed);
                if !paint_menu(display,&mut buf,screen,wifi,pose,status,scroll,speaker,local,stage,bar,file_playing).await{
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
