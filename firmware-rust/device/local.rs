//! Experimental local timer integrated with the actual board's avatar/audio tasks.
//! A request is coalesced in a one-slot mailbox; this task owns the timer state.
use core::sync::atomic::{AtomicBool, Ordering};
use embassy_time::{Duration, Instant, Timer};
use log::{info, warn};
use stackchan_super_core::policy::{Countdown, TimerState};
use crate::shared_state::{STATE, Sound};

static TOGGLE: AtomicBool = AtomicBool::new(false);
const TIMER_SECONDS: u32 = 180;
const ALARM_INTERVAL_MS: u64 = 2000;
const ALARM_LIMIT_MS: u64 = 30_000;

pub fn request_toggle() { TOGGLE.store(true, Ordering::Release); }

#[embassy_executor::task]
pub async fn local() {
    let mut timer: Option<Countdown> = None;
    let mut ringing_since: Option<u64> = None;
    let mut next_sound = 0u64;
    info!("[startup] component=super-local-timer state=ready seconds={}", TIMER_SECONDS);
    loop {
        let now = Instant::now().as_millis();
        if TOGGLE.swap(false, Ordering::AcqRel) {
            if timer.take().is_some() {
                ringing_since = None;
                // An already submitted short tone may finish; no new tone is posted.
                STATE.post_balloon("タイマー停止");
                info!("[timer] state=stopped");
            } else {
                match Countdown::new(now, TIMER_SECONDS) {
                    Ok(t) => {
                        timer = Some(t);
                        STATE.post_balloon("3分タイマー開始");
                        info!("[timer] state=scheduled seconds={}", TIMER_SECONDS);
                    }
                    Err(_) => warn!("[timer] state=failed reason=invalid-deadline"),
                }
            }
        }
        if let Some(t) = timer.as_mut() {
            if t.tick(now) {
                ringing_since = Some(now);
                next_sound = now;
                STATE.post_balloon("時間です！ 右上長押しで停止");
                info!("[timer] state=pending");
            }
            if t.state() == TimerState::Pending {
                if let Some(start) = ringing_since {
                    if now.saturating_sub(start) >= ALARM_LIMIT_MS {
                        t.stop();
                        STATE.post_balloon("タイマー終了");
                        info!("[timer] state=completed");
                    } else if now >= next_sound {
                        STATE.post_sound(Sound::Arpeggio);
                        next_sound = now.saturating_add(ALARM_INTERVAL_MS);
                    }
                }
            }
        }
        if timer.as_ref().is_some_and(|t| t.state() == TimerState::Stopped) {
            timer = None;
            ringing_since = None;
        }
        Timer::after(Duration::from_millis(100)).await;
    }
}
