//! Native Rust SimpleFace task, no upstream avatar VM or JavaScript at runtime.
use embassy_time::{Duration, Instant, Timer};
use m5stack_avatar_rs::stackchan::AsyncDisplay;
use stackchan_super_core::face::{Motion, Pose, TILES, MAX_BAND_BYTES, render_band};
use log::{info, error};
use crate::board::DisplayTy;
use core::sync::atomic::{AtomicU8, Ordering};
use stackchan_super_core::face::Emotion;
use stackchan_super_core::network::wifi::WifiQr;
use crate::network::{config, control};

const QR_DISPLAY_MS: u64 = 60_000;

// Two full LCD scanlines fit in the existing 1440-byte DMA band buffer.
// The face task remains the only owner of the display.
async fn paint_setup(display: &mut DisplayTy, buf: &mut [u8; MAX_BAND_BYTES], qr: Option<&WifiQr>) -> bool {
    const WIDTH: usize = 320;
    const ROWS: usize = 2;
    const LEN: usize = WIDTH * ROWS * 2;
    for y in (0..240).step_by(ROWS) {
        if qr.is_some() && control::state() != control::State::Ap { return false; }
        for row in 0..ROWS {
            for x in 0..WIDTH {
                let value = if qr.is_some_and(|q| q.white_pixel(x as i32, (y + row) as i32)) { 255 } else { 0 };
                let i = (row * WIDTH + x) * 2;
                buf[i] = value;
                buf[i + 1] = value;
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
pub fn request_expression(e:Emotion){REQUESTED.store(encode(e),Ordering::Relaxed);}
pub fn expression_status()->(Emotion,Option<Emotion>){(decode(REQUESTED.load(Ordering::Relaxed)).unwrap_or(Emotion::Neutral),decode(APPLIED.load(Ordering::Relaxed)))}

#[embassy_executor::task]
pub async fn render(display: &'static mut DisplayTy) {
    let started = Instant::now().as_millis();
    let mut motion = Motion::new(0x53434641);
    let mut previous: Option<Pose> = None;
    let mut buf = [0u8; MAX_BAND_BYTES];
    let mut failures = 0u32;
    let mut ap_seen = false;
    let mut qr_dirty = false;
    let mut qr_until = 0u64;
    let mut frames = 0u32;
    let mut window_frames = 0u32;
    let mut window_draw_ms = 0u64;
    let mut max_draw_ms = 0u64;
    let mut window_start = started;
    let mut report_at = started.saturating_add(30_000);
    loop {
        let now = Instant::now().as_millis();
        let ap = control::state() == control::State::Ap;
        if !ap { ap_seen = false; }
        // Complete the first face frame before presenting the setup overlay.
        if ap && !ap_seen && frames > 0 && !qr_dirty {
            ap_seen = true;
            if let Ok(qr) = WifiQr::new(config::AP_SSID, config::AP_PASSWORD) {
                // Mark dirty BEFORE transferring any credential-bearing pixels.
                qr_dirty = true;
                APPLIED.store(255, Ordering::Relaxed);
                if paint_setup(display, &mut buf, Some(&qr)).await {
                    qr_until = Instant::now().as_millis().saturating_add(QR_DISPLAY_MS);
                    info!("[wifi] qr=shown duration_ms={}", QR_DISPLAY_MS);
                } else {
                    qr_until = 0;
                    error!("[wifi] qr=failed reason=lcd_or_session");
                }
            } else {
                error!("[wifi] qr=failed reason=encode");
            }
        }
        if qr_dirty {
            if control::state() == control::State::Ap && Instant::now().as_millis() < qr_until {
                Timer::after(Duration::from_millis(100)).await;
                continue;
            }
            if !paint_setup(display, &mut buf, None).await {
                error!("[wifi] qr=clear_failed reason=lcd");
                Timer::after(Duration::from_millis(500)).await;
                continue;
            }
            qr_dirty = false;
            previous = None;
            info!("[wifi] qr=hidden");
        }
        let mut pose = motion.at(now.saturating_sub(started));
        pose.emotion = decode(REQUESTED.load(Ordering::Relaxed)).unwrap_or(Emotion::Neutral);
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
