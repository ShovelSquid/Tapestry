//! A Wacom tablet's fingers, through Wacom's own multi-touch library.
//!
//! A tablet's touch surface is not a trackpad: its driver turns fingers into
//! its own scroll and zoom events, and macOS never sees the fingers, so a
//! pinch can't also pan or turn. Wacom's driver ships a library that hands
//! apps every finger (`/Library/Frameworks/WacomMultiTouch.framework`, API
//! version 4). It is loaded at run time if it is there, so the app runs the
//! same without it.
//!
//! The app only observes (the driver's gestures keep working everywhere
//! else). From two fingers, each packet gives one transform: the move of
//! their midpoint (pan), the change in their distance (zoom) and in their
//! angle (turn), measured on the tablet's physical surface so a wide tablet
//! doesn't skew it. The view takes what built up since its last frame
//! ([`take`]); while two fingers are down it ignores the driver's own zoom
//! and scroll events, so nothing is applied twice.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const LIBRARY: &str = "/Library/Frameworks/WacomMultiTouch.framework/WacomMultiTouch";
const API_VERSION: i32 = 4;
/// `WMTProcessingModeObserver`: read the fingers, consume nothing.
const MODE_OBSERVER: i32 = 1;
/// `WMTFingerStateDown` and `WMTFingerStateHold`.
const DOWN: i32 = 1;
const HOLD: i32 = 2;
/// After the second finger lifts, the driver's own gesture events are still
/// ignored this long (its last ones trail the fingers).
const GRACE: Duration = Duration::from_millis(150);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Capability {
    version: i32,
    device_id: i32,
    kind: i32,
    logical_origin_x: f32,
    logical_origin_y: f32,
    logical_width: f32,
    logical_height: f32,
    physical_size_x: f32,
    physical_size_y: f32,
    reported_size_x: i32,
    reported_size_y: i32,
    scan_size_x: i32,
    scan_size_y: i32,
    finger_max: i32,
    blob_max: i32,
    blob_points_max: i32,
    capability_flags: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Finger {
    finger_id: i32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    sensitivity: u16,
    orientation: f32,
    confidence: bool,
    touch_state: i32,
}

#[repr(C)]
struct FingerCollection {
    version: i32,
    device_id: i32,
    frame_number: i32,
    finger_count: i32,
    fingers: *mut Finger,
}

#[repr(C)]
#[allow(dead_code)] // Only ever passed as a null pointer.
struct HitRect {
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
}

type FingerCallback = extern "C" fn(*mut FingerCollection, *mut c_void) -> i32;
type AttachCallback = extern "C" fn(Capability, *mut c_void);

/// Two fingers' combined motion since the last [`take`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoFingers {
    /// The midpoint's move, as a share of the tablet (0..1 each way, y down).
    pub pan: [f32; 2],
    /// The change in the fingers' distance (1 is none).
    pub zoom: f32,
    /// The change in their angle, radians, clockwise.
    pub turn: f32,
    /// Where the midpoint is now, as a share of the tablet.
    pub center: [f32; 2],
    /// Two fingers are down (or just lifted): the driver's own gestures
    /// should be ignored.
    pub active: bool,
}

/// One tablet's surface: where its logical coordinates start and how big
/// they are, and its physical size.
#[derive(Clone, Copy, Debug)]
struct Surface {
    origin: [f32; 2],
    size: [f32; 2],
    mm: [f32; 2],
}

impl Surface {
    fn of(c: &Capability) -> Surface {
        let pos = |v: f32| if v > 0.0 { v } else { 1.0 };
        Surface {
            origin: [c.logical_origin_x, c.logical_origin_y],
            size: [pos(c.logical_width), pos(c.logical_height)],
            mm: [pos(c.physical_size_x), pos(c.physical_size_y)],
        }
    }

    /// A finger's place as a share of the surface (0..1, y down).
    fn share(&self, f: &Finger) -> [f32; 2] {
        [(f.x - self.origin[0]) / self.size[0], (f.y - self.origin[1]) / self.size[1]]
    }
}

#[derive(Debug)]
struct Track {
    /// The two fingers followed: id, share of the surface, millimetres.
    pair: Option<[(i32, [f32; 2], [f32; 2]); 2]>,
    pan: [f32; 2],
    zoom: f32,
    turn: f32,
    center: [f32; 2],
    last_pair: Option<Instant>,
    /// The tablet's longer side, in its own units, for the smallest
    /// finger spread that counts as a zoom or turn.
    reach: f32,
    fingers: usize,
    packets: u64,
}

impl Track {
    const NEW: Track = Track {
        pair: None,
        pan: [0.0; 2],
        zoom: 1.0,
        turn: 0.0,
        center: [0.5; 2],
        last_pair: None,
        reach: 0.0,
        fingers: 0,
        packets: 0,
    };

    /// One packet's touching fingers: (id, share, millimetres).
    fn packet(&mut self, touching: &[(i32, [f32; 2], [f32; 2])], now: Instant) {
        self.packets += 1;
        self.fingers = touching.len();
        if touching.len() < 2 {
            self.pair = None;
            return;
        }
        let mut two = [touching[0], touching[1]];
        two.sort_by_key(|f| f.0);
        let mid = |p: &[(i32, [f32; 2], [f32; 2]); 2]| {
            [(p[0].1[0] + p[1].1[0]) / 2.0, (p[0].1[1] + p[1].1[1]) / 2.0]
        };
        let center = mid(&two);
        if let Some(prev) = self.pair
            && prev[0].0 == two[0].0
            && prev[1].0 == two[1].0
        {
            let was = mid(&prev);
            self.pan[0] += center[0] - was[0];
            self.pan[1] += center[1] - was[1];
            let span = |p: &[(i32, [f32; 2], [f32; 2]); 2]| {
                let d = [p[1].2[0] - p[0].2[0], p[1].2[1] - p[0].2[1]];
                ((d[0] * d[0] + d[1] * d[1]).sqrt(), d[1].atan2(d[0]))
            };
            let (d0, a0) = span(&prev);
            let (d1, a1) = span(&two);
            // Fingers almost on top of each other give no steady angle or
            // spread: 2% of the tablet (whatever its units).
            let least = (self.reach * 0.02).max(1e-4);
            if d0 > least && d1 > least {
                self.zoom *= d1 / d0;
                let mut da = a1 - a0;
                if da > std::f32::consts::PI {
                    da -= std::f32::consts::TAU;
                } else if da < -std::f32::consts::PI {
                    da += std::f32::consts::TAU;
                }
                self.turn += da;
            }
        }
        self.center = center;
        self.pair = Some(two);
        self.last_pair = Some(now);
    }

    fn take(&mut self, now: Instant) -> TwoFingers {
        TwoFingers {
            pan: std::mem::take(&mut self.pan),
            zoom: std::mem::replace(&mut self.zoom, 1.0),
            turn: std::mem::take(&mut self.turn),
            center: self.center,
            // Packets stopping (fingers lifted without a last packet that
            // says so) ends it too, or the trackpad stays ignored.
            active: self.last_pair.is_some_and(|t| now - t < GRACE),
        }
    }
}

static TRACK: Mutex<Track> = Mutex::new(Track::NEW);
static SURFACES: Mutex<Option<HashMap<i32, Surface>>> = Mutex::new(None);
static REPAINT: OnceLock<eframe::egui::Context> = OnceLock::new();
static STATUS: Mutex<Status> = Mutex::new(Status::NotStarted);

/// Whether the library is there and working, for the readout.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    NotStarted,
    NoLibrary,
    Failed(String),
    On { devices: usize },
}

/// The last device's capability and registration results, for the readout.
static DETAIL: Mutex<String> = Mutex::new(String::new());

#[allow(dead_code)] // For diagnosing input; no readout shows it now.
pub fn detail() -> String {
    DETAIL.lock().map(|d| d.clone()).unwrap_or_default()
}

#[allow(dead_code)] // For diagnosing input; no readout shows it now.
pub fn status() -> Status {
    STATUS.lock().map(|s| s.clone()).unwrap_or(Status::NotStarted)
}

/// Fingers down on the tablet right now, and finger packets so far.
#[allow(dead_code)] // For diagnosing input; no readout shows it now.
pub fn fingers() -> (usize, u64) {
    TRACK.lock().map(|t| (t.fingers, t.packets)).unwrap_or((0, 0))
}

/// The two fingers' motion since the last call.
pub fn take() -> TwoFingers {
    watch_late();
    TRACK.lock().map(|mut t| t.take(Instant::now())).unwrap_or(TwoFingers {
        pan: [0.0; 2],
        zoom: 1.0,
        turn: 0.0,
        center: [0.5; 2],
        active: false,
    })
}

extern "C" fn on_fingers(packet: *mut FingerCollection, _: *mut c_void) -> i32 {
    if QUITTING.load(Ordering::Acquire) {
        return 0;
    }
    // SAFETY: the library hands a packet valid for the call, its fingers an
    // array of `finger_count`.
    let Some(p) = (unsafe { packet.as_ref() }) else {
        return 0;
    };
    let fingers: &[Finger] = if p.fingers.is_null() || p.finger_count <= 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(p.fingers, p.finger_count as usize) }
    };
    let surface = SURFACES
        .lock()
        .ok()
        .and_then(|s| s.as_ref().and_then(|m| m.get(&p.device_id).copied()))
        .unwrap_or(Surface { origin: [0.0; 2], size: [1.0; 2], mm: [1.0; 2] });
    let touching: Vec<_> = fingers
        .iter()
        .filter(|f| (f.touch_state == DOWN || f.touch_state == HOLD) && f.confidence)
        .map(|f| {
            let s = surface.share(f);
            (f.finger_id, s, [s[0] * surface.mm[0], s[1] * surface.mm[1]])
        })
        .collect();
    if let Ok(mut t) = TRACK.lock() {
        t.reach = surface.mm[0].max(surface.mm[1]);
        t.packet(&touching, Instant::now());
    }
    if let Some(ctx) = REPAINT.get() {
        ctx.request_repaint();
    }
    0
}

extern "C" fn on_attach(cap: Capability, _: *mut c_void) {
    if QUITTING.load(Ordering::Acquire) {
        return;
    }
    if let Some(lib) = LIB.get() {
        lib.watch_once(cap.device_id);
    }
}

/// Tablets attached at startup that the attach callback hasn't reported
/// after a second are registered from the frame loop instead.
fn watch_late() {
    let Some(lib) = LIB.get() else { return };
    let due = PENDING.lock().ok().and_then(|mut p| match p.as_ref() {
        Some((at, _)) if at.elapsed() >= LATE => p.take().map(|(_, ids)| ids),
        _ => None,
    });
    for d in due.unwrap_or_default() {
        lib.watch_once(d);
    }
}

/// How long the attach callback gets before the frame loop steps in.
const LATE: Duration = Duration::from_secs(1);
/// Devices attached at startup, and when the library started.
static PENDING: Mutex<Option<(Instant, Vec<i32>)>> = Mutex::new(None);
/// Devices whose fingers are being watched.
static WATCHED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

struct Lib {
    library: libloading::Library,
}

static LIB: OnceLock<Lib> = OnceLock::new();
/// Set once the app starts quitting: a late callback then does nothing.
static QUITTING: AtomicBool = AtomicBool::new(false);

impl Lib {
    /// Watches a device once, however many times it's reported.
    fn watch_once(&self, device: i32) {
        let n = {
            let Ok(mut w) = WATCHED.lock() else { return };
            if w.contains(&device) {
                return;
            }
            w.push(device);
            w.len()
        };
        self.watch(device);
        if let Ok(mut st) = STATUS.lock()
            && !matches!(*st, Status::Failed(_))
        {
            *st = Status::On { devices: n };
        }
    }

    /// Reads a device's surface and starts watching its fingers.
    fn watch(&self, device: i32) {
        // SAFETY: the symbols' signatures are the header's (API version 4).
        unsafe {
            let caps: libloading::Symbol<unsafe extern "C" fn(i32, *mut Capability) -> i32> =
                match self.library.get(b"WacomMTGetDeviceCapabilities\0") {
                    Ok(f) => f,
                    Err(_) => return,
                };
            let mut cap = Capability { version: API_VERSION, ..Default::default() };
            let caps_err = caps(device, &mut cap);
            if caps_err == 0
                && let Ok(mut s) = SURFACES.lock()
            {
                s.get_or_insert_with(HashMap::new).insert(device, Surface::of(&cap));
            }
            let register: libloading::Symbol<
                unsafe extern "C" fn(i32, *mut HitRect, i32, FingerCallback, *mut c_void) -> i32,
            > = match self.library.get(b"WacomMTRegisterFingerReadCallback\0") {
                Ok(f) => f,
                Err(_) => return,
            };
            // A null rect is the whole tablet. (The crash once blamed on it
            // was the missing bundle identifier: see build.rs.)
            let err = register(device, std::ptr::null_mut(), MODE_OBSERVER, on_fingers, std::ptr::null_mut());
            if let Ok(mut d) = DETAIL.lock() {
                *d = format!(
                    "caps {caps_err} ({}x{} at {},{}, {}x{} mm, {} fingers), register {err}",
                    cap.logical_width,
                    cap.logical_height,
                    cap.logical_origin_x,
                    cap.logical_origin_y,
                    cap.physical_size_x,
                    cap.physical_size_y,
                    cap.finger_max
                );
            }
            if err != 0
                && let Ok(mut st) = STATUS.lock()
            {
                *st = Status::Failed(format!("finger callback for device {device} returned {err}"));
            }
        }
    }
}

/// Starts watching every attached Wacom tablet's fingers, and any attached
/// later. Without Wacom's library this does nothing.
pub fn install(ctx: &eframe::egui::Context) {
    let _ = REPAINT.set(ctx.clone());
    let set = |s: Status| {
        if let Ok(mut st) = STATUS.lock() {
            *st = s;
        }
    };
    if !std::path::Path::new(LIBRARY).exists() {
        set(Status::NoLibrary);
        return;
    }
    // SAFETY: Wacom's own library, loaded once and never unloaded.
    let library = match unsafe { libloading::Library::new(LIBRARY) } {
        Ok(l) => l,
        Err(e) => return set(Status::Failed(e.to_string())),
    };
    let lib = LIB.get_or_init(|| Lib { library });
    // SAFETY: the signatures are the header's (API version 4).
    unsafe {
        let init: libloading::Symbol<unsafe extern "C" fn(i32) -> i32> =
            match lib.library.get(b"WacomMTInitialize\0") {
                Ok(f) => f,
                Err(e) => return set(Status::Failed(e.to_string())),
            };
        let err = init(API_VERSION);
        if err != 0 {
            // 1 is "driver not found": the tablet driver isn't running.
            return set(Status::Failed(format!("WacomMTInitialize returned {err}")));
        }
        let ids: libloading::Symbol<unsafe extern "C" fn(*mut i32, usize) -> i32> =
            match lib.library.get(b"WacomMTGetAttachedDeviceIDs\0") {
                Ok(f) => f,
                Err(e) => return set(Status::Failed(e.to_string())),
            };
        let mut devices = [0i32; 16];
        let n = ids(devices.as_mut_ptr(), devices.len()).clamp(0, devices.len() as i32) as usize;
        // Registering for fingers straight after initializing sometimes
        // crashes inside the library (it isn't ready yet): wait for its
        // attach callback, as Wacom's samples do, or a second at most.
        if let Ok(mut p) = PENDING.lock() {
            *p = Some((Instant::now(), devices[..n].to_vec()));
        }
        if let Ok(attach) =
            lib.library.get::<unsafe extern "C" fn(AttachCallback, *mut c_void) -> i32>(b"WacomMTRegisterAttachCallback\0")
        {
            attach(on_attach, std::ptr::null_mut());
        }
        if let Ok(mut st) = STATUS.lock()
            && matches!(*st, Status::NotStarted)
        {
            *st = Status::On { devices: 0 };
        }
    }
}

/// Stops Wacom's library before the app exits: its reader thread otherwise
/// keeps calling into a process that is tearing down.
pub fn quit() {
    if QUITTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(lib) = LIB.get() else { return };
    // SAFETY: `WacomMTQuit(void)`, per the header.
    unsafe {
        if let Ok(f) = lib.library.get::<unsafe extern "C" fn()>(b"WacomMTQuit\0") {
            f();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(id: i32, x: f32, y: f32, mm: [f32; 2]) -> (i32, [f32; 2], [f32; 2]) {
        (id, [x, y], [x * mm[0], y * mm[1]])
    }

    #[test]
    fn packets_that_stop_end_the_gesture_and_small_units_still_zoom() {
        // A tablet that reports its size in inches (8 × 5).
        let mm = [8.0, 5.0];
        let mut t = Track::NEW;
        t.reach = 8.0;
        let now = Instant::now();
        t.packet(&[f(1, 0.45, 0.5, mm), f(2, 0.55, 0.5, mm)], now);
        t.packet(&[f(1, 0.40, 0.5, mm), f(2, 0.60, 0.5, mm)], now);
        let g = t.take(now);
        assert!((g.zoom - 2.0).abs() < 1e-4, "{}", g.zoom);
        assert!(g.active);
        // The fingers lift and no packet says so: still over after the grace.
        assert!(!t.take(now + GRACE * 2).active);
    }

    #[test]
    fn two_fingers_pan_zoom_and_turn_at_once() {
        let mm = [200.0, 100.0];
        let mut t = Track::NEW;
        let now = Instant::now();
        t.packet(&[f(1, 0.4, 0.5, mm), f(2, 0.6, 0.5, mm)], now);
        // The pair turns a quarter about a midpoint that moves down 0.1.
        t.packet(&[f(1, 0.5, 0.4, mm), f(2, 0.5, 0.8, mm)], now);
        let got = t.take(now);
        assert!((got.pan[0] - 0.0).abs() < 1e-5 && (got.pan[1] - 0.1).abs() < 1e-5, "{got:?}");
        // 40 mm apart, then 40 mm apart vertically: same distance, a quarter turn.
        assert!((got.zoom - 1.0).abs() < 1e-4, "{got:?}");
        assert!((got.turn - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "{got:?}");
        assert!(got.active);
        // Taken: nothing more until the fingers move again.
        let again = t.take(now);
        assert_eq!((again.pan, again.zoom, again.turn), ([0.0; 2], 1.0, 0.0));
    }

    #[test]
    fn spreading_zooms_and_a_new_finger_pair_starts_fresh() {
        let mm = [100.0, 100.0];
        let mut t = Track::NEW;
        let now = Instant::now();
        t.packet(&[f(1, 0.45, 0.5, mm), f(2, 0.55, 0.5, mm)], now);
        t.packet(&[f(1, 0.4, 0.5, mm), f(2, 0.6, 0.5, mm)], now);
        assert!((t.take(now).zoom - 2.0).abs() < 1e-4);
        // Other fingers: no jump from the old pair.
        t.packet(&[f(7, 0.1, 0.1, mm), f(8, 0.9, 0.9, mm)], now);
        let got = t.take(now);
        assert_eq!((got.pan, got.zoom, got.turn), ([0.0; 2], 1.0, 0.0));
        // One finger: no pair, and the gesture winds down after the grace.
        t.packet(&[f(7, 0.1, 0.1, mm)], now);
        assert!(t.take(now).active);
        assert!(!t.take(now + GRACE * 2).active);
    }
}
