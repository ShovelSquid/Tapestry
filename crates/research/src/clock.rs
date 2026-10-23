//! Time as a trait, so spacing, the cache's age and the daily counter can be
//! tested without waiting.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync {
    /// Milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;
    /// Today's local date as `YYYY-MM-DD`; the daily counter resets when it
    /// changes.
    fn local_day(&self) -> String;
    fn sleep(&self, d: Duration);
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    fn local_day(&self) -> String {
        let secs = (self.now_ms() / 1000) as libc::time_t;
        // SAFETY: `localtime_r` writes only into `tm`, which outlives the call.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let ok = unsafe { !libc::localtime_r(&secs, &mut tm).is_null() };
        if !ok {
            return utc_day(self.now_ms());
        }
        format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
    }

    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }
}

/// A clock that only moves when told to; `sleep` moves it forward.
/// `offset_ms` is the local time zone's offset from UTC.
pub struct FakeClock {
    now: AtomicI64,
    offset_ms: i64,
}

impl FakeClock {
    pub fn new(now_ms: i64, offset_ms: i64) -> Self {
        FakeClock {
            now: AtomicI64::new(now_ms),
            offset_ms,
        }
    }

    pub fn set(&self, now_ms: i64) {
        self.now.store(now_ms, Ordering::SeqCst);
    }

    pub fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }

    fn local_day(&self) -> String {
        utc_day(self.now_ms() + self.offset_ms)
    }

    fn sleep(&self, d: Duration) {
        self.advance(d.as_millis() as i64);
    }
}

/// The UTC date of `ms` as `YYYY-MM-DD` (Howard Hinnant's civil-from-days).
pub fn utc_day(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// `ms` as an ISO 8601 UTC time, `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc_iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000).rem_euclid(86_400);
    format!("{}T{:02}:{:02}:{:02}Z", utc_day(ms), secs / 3600, secs / 60 % 60, secs % 60)
}
