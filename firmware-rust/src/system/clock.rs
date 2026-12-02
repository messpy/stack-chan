use crate::Error;

const JST_MS: i64 = 9 * 3_600_000;
const DAY_MS: i64 = 86_400_000;
pub fn next_daily_due(now_ms: i64, hour: u8, minute: u8) -> Result<i64, Error> {
    if hour > 23 || minute > 59 { return Err(Error::InvalidInput); }
    let local = now_ms.checked_add(JST_MS).ok_or(Error::Overflow)?;
    let day = local.div_euclid(DAY_MS);
    let start = day.checked_mul(DAY_MS).and_then(|x| x.checked_sub(JST_MS)).ok_or(Error::Overflow)?;
    let due = start.checked_add(i64::from(hour)*3_600_000 + i64::from(minute)*60_000).ok_or(Error::Overflow)?;
    if due > now_ms { Ok(due) } else { due.checked_add(DAY_MS).ok_or(Error::Overflow) }
}
pub fn japanese_clock(epoch_ms: i64) -> Result<(u8,u8), Error> {
    let ms = epoch_ms.checked_add(JST_MS).ok_or(Error::Overflow)?.rem_euclid(DAY_MS);
    Ok(((ms / 3_600_000) as u8, ((ms / 60_000) % 60) as u8))
}
