//! Native Rust SimpleFace task, no upstream avatar VM or JavaScript at runtime.
use embassy_time::{Duration, Instant, Timer};
use m5stack_avatar_rs::stackchan::AsyncDisplay;
use stackchan_super_core::face::{Motion, Pose, TILES, MAX_BAND_BYTES, render_band};
use log::{info, error};
use crate::board::DisplayTy;

#[embassy_executor::task]
pub async fn render(display: &'static mut DisplayTy) {
    let started = Instant::now().as_millis();
    let mut motion = Motion::new(0x53434641);
    let mut previous: Option<Pose> = None;
    let mut buf = [0u8; MAX_BAND_BYTES];
    let mut failures = 0u32;
    let mut frames = 0u32;
    let mut report_at = started.saturating_add(30_000);
    loop {
        let now = Instant::now().as_millis();
        let pose = motion.at(now.saturating_sub(started));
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
                if frames == 0 {info!("[startup] component=face-first-frame state=done elapsed_ms={}",now.saturating_sub(started));}
                frames = frames.saturating_add(1);
                previous = Some(pose);
                failures = 0;
            } else {
                previous = None;
                failures = failures.saturating_add(1);
                if failures >= 3 {
                    error!("[FATAL] STEP=FACE_DRAW REASON=three consecutive LCD errors");
                    loop {Timer::after(Duration::from_secs(60)).await;}
                }
            }
        }
        if now >= report_at {
            info!("[face] state=alive updated_frames={} uptime_ms={}",frames,now.saturating_sub(started));
            report_at=now.saturating_add(30_000);
        }
        Timer::after(Duration::from_millis(33)).await;
    }
}
