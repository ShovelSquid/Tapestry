//! The pen's own telemetry: pressure, tilt, rotation, tangential pressure
//! and the event's time, for every press, drag and release.
//!
//! egui sees a pen as a mouse: winit on macOS reports pressure only as
//! `TouchpadPressure`, which egui-winit drops, and never reads tilt or
//! rotation. So on macOS a local event monitor reads each left-button
//! `NSEvent` before winit does and queues what the pen said, with where it
//! happened. Each frame the queue is drained, and every egui pointer event
//! takes the pen state recorded at its own position (see [`Frame::at`]).
//!
//! macOS normally merges drag events into one per display frame ("mouse
//! coalescing"), which held strokes to about 60 samples a second. The
//! monitor turns that off, so events arrive at the device's own rate.
//!
//! A pinch on a trackpad arrives as zoom alone: the fingers sliding
//! together moves nothing. So the monitor also reads the fingers' own
//! positions during a pinch and reports how far their midpoint travelled,
//! for the view to pan by ([`take_pinch_pan`]).
//!
//! A plain mouse reports pressure 1 while its button is down and no tilt.
//! Elsewhere (no monitor) the queue stays empty and callers fall back to
//! egui's touch force, or full pressure.

use std::collections::VecDeque;
use std::sync::Mutex;

/// What the pen reported with one event.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PenState {
    /// 0..=1. A mouse reports 1 while pressed.
    pub pressure: f32,
    /// -1..=1 on each axis (macOS `tilt`).
    pub tilt: [f32; 2],
    /// Barrel rotation in degrees.
    pub rotation: f32,
    /// -1..=1 (an airbrush wheel, a barrel button on some pens).
    pub tangential: f32,
    /// Seconds since boot (the event's own timestamp).
    pub time: f64,
    /// The event came from a tablet or pen, not a mouse.
    pub tablet: bool,
    /// Where it happened, in window points from the bottom left (macOS's
    /// own coordinates), for pairing with egui's events.
    pub at: [f32; 2],
}

/// Events past this many are dropped (a frame never holds that many).
const CAP: usize = 4096;

static QUEUE: Mutex<VecDeque<PenState>> = Mutex::new(VecDeque::new());
static LATEST: Mutex<Option<PenState>> = Mutex::new(None);

/// A pinch's fingers: the midpoint last seen (trackpad units, 0..1 with y
/// up), the travel not yet taken, and how many fingers the last pinch event
/// carried.
struct Pinch {
    last: Option<[f32; 2]>,
    travel: [f32; 2],
    fingers: usize,
}

/// Whether a pinch or turn is under way on the trackpad.
static PINCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static PINCH: Mutex<Pinch> = Mutex::new(Pinch { last: None, travel: [0.0; 2], fingers: 0 });

/// Records the fingers' midpoint during a pinch (`None` when it ends).
fn pinch_at(mid: Option<[f32; 2]>, fingers: usize) {
    if let Ok(mut p) = PINCH.lock() {
        let same_fingers = p.fingers == fingers;
        p.fingers = fingers;
        match (mid, p.last) {
            // A finger landing or lifting moves the midpoint without the
            // hand moving: start over from the new midpoint.
            (Some(m), Some(_)) if !same_fingers => p.last = Some(m),
            (Some(m), Some(l)) => {
                p.travel[0] += m[0] - l[0];
                p.travel[1] += m[1] - l[1];
                p.last = Some(m);
            }
            (m, _) => p.last = m,
        }
    }
}

/// How far a pinch's fingers have moved together since the last call, in
/// points for a window `size` points large (the whole trackpad spans the
/// whole window), y down like egui.
pub fn take_pinch_pan(size: eframe::egui::Vec2) -> eframe::egui::Vec2 {
    let Ok(mut p) = PINCH.lock() else {
        return eframe::egui::Vec2::ZERO;
    };
    let t = std::mem::take(&mut p.travel);
    eframe::egui::vec2(t[0] * size.x, -t[1] * size.y)
}

/// How many fingers the last pinch carried (0 when the trackpad's touches
/// don't reach the app), for the readout.
#[allow(dead_code)] // For diagnosing input; no readout shows it now.
pub fn pinch_fingers() -> usize {
    PINCH.lock().map(|p| p.fingers).unwrap_or(0)
}

/// What reached the app of two-finger gestures, for the readout: whether
/// the window took the request for touches, how many gesture events came,
/// and the most fingers any carried.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GestureReport {
    pub touches_on: Option<bool>,
    pub events: u64,
    pub most_fingers: usize,
}

static REPORT: Mutex<GestureReport> =
    Mutex::new(GestureReport { touches_on: None, events: 0, most_fingers: 0 });

#[allow(dead_code)] // For diagnosing input; no readout shows it now.
pub fn gesture_report() -> GestureReport {
    REPORT.lock().map(|r| *r).unwrap_or_default()
}

fn report(f: impl FnOnce(&mut GestureReport)) {
    if let Ok(mut r) = REPORT.lock() {
        f(&mut r);
    }
}

fn push(state: PenState) {
    if let Ok(mut q) = QUEUE.lock() {
        if q.len() >= CAP {
            q.pop_front();
        }
        q.push_back(state);
    }
    note(state);
}

fn note(state: PenState) {
    if let Ok(mut l) = LATEST.lock() {
        *l = Some(state);
    }
}

/// The last thing the pen said, for the toolbar's readout.
pub fn latest() -> Option<PenState> {
    LATEST.lock().ok().and_then(|l| *l)
}

/// One frame's pen events, matched to egui's by position.
#[derive(Debug, Default)]
pub struct Frame {
    events: Vec<PenState>,
    next: usize,
    /// egui points to the window's own points, and the window's height in
    /// those points (to flip y).
    zoom: f32,
    height: f32,
}

impl Frame {
    /// Takes the events queued since the last frame.
    pub fn take(ctx: &eframe::egui::Context) -> Frame {
        let events = QUEUE.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        let zoom = ctx.zoom_factor();
        let height = ctx.content_rect().height() * zoom;
        Frame { events, next: 0, zoom, height }
    }

    /// The pen state recorded where egui saw a pointer event at `pos`: the
    /// first queued event at that spot from where the last match left off.
    /// Events skipped over are gone. `None` when nothing matches (no
    /// monitor, or an event that is not a left-button one).
    pub fn at(&mut self, pos: eframe::egui::Pos2) -> Option<PenState> {
        let want = [pos.x * self.zoom, self.height - pos.y * self.zoom];
        let found = self.events[self.next..]
            .iter()
            .position(|e| (e.at[0] - want[0]).abs() <= 1.0 && (e.at[1] - want[1]).abs() <= 1.0)?;
        // A press and the move egui makes from it share one event, so the
        // match stays put until a later one is asked for.
        self.next += found;
        Some(self.events[self.next])
    }

    #[cfg(test)]
    fn of(events: Vec<PenState>, zoom: f32, height: f32) -> Frame {
        Frame { events, next: 0, zoom, height }
    }
}

/// Starts listening to the pen (once; macOS only), and asks the window for
/// the trackpad's own touches, so a pinch carries its fingers.
pub fn install(cc: &eframe::CreationContext<'_>) {
    #[cfg(target_os = "macos")]
    {
        mac::install();
        mac::accept_trackpad_touches(cc);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cc;
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ptr::NonNull;
    use std::sync::Once;

    use block2::RcBlock;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase, NSEventSubtype, NSEventType};

    use super::{PINCHING, PenState, note, pinch_at, push, report};

    static ONCE: Once = Once::new();

    /// winit's view takes no touches, so a pinch's event carries no
    /// fingers: allow the trackpad's (indirect) ones.
    pub fn accept_trackpad_touches(cc: &eframe::CreationContext<'_>) {
        use objc2_app_kit::{NSTouchTypeMask, NSView};
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let on = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::AppKit(h)) => {
                // SAFETY: the handle's view lives as long as the window, and
                // this runs on the main thread while the app is created.
                let view = unsafe { h.ns_view.cast::<NSView>().as_ref() };
                view.setAllowedTouchTypes(NSTouchTypeMask::Indirect | NSTouchTypeMask::Direct);
                #[allow(deprecated)]
                view.setAcceptsTouchEvents(true);
                view.setWantsRestingTouches(true);
                view.allowedTouchTypes().contains(NSTouchTypeMask::Indirect)
            }
            _ => false,
        };
        report(|r| r.touches_on = Some(on));
    }

    pub fn install() {
        ONCE.call_once(|| {
            // Every drag event at the device's own rate, not one per frame.
            NSEvent::setMouseCoalescingEnabled(false);
            let block = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
                // SAFETY: AppKit hands the monitor a live event for the
                // duration of the call.
                let e = unsafe { event.as_ref() };
                record(e);
                event.as_ptr()
            });
            let mask = NSEventMask::LeftMouseDown
                | NSEventMask::LeftMouseDragged
                | NSEventMask::LeftMouseUp
                | NSEventMask::TabletPoint
                | NSEventMask::Magnify
                | NSEventMask::Rotate
                | NSEventMask::Gesture
                | NSEventMask::BeginGesture
                | NSEventMask::EndGesture;
            // SAFETY: the block returns the event it was given, unchanged.
            let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
            // The monitor lives as long as the app.
            std::mem::forget(monitor);
            std::mem::forget(block);
        });
    }

    fn record(e: &NSEvent) {
        let kind = e.r#type();
        let gesture = [
            NSEventType::Magnify,
            NSEventType::Rotate,
            NSEventType::Gesture,
            NSEventType::BeginGesture,
            NSEventType::EndGesture,
        ];
        if gesture.contains(&kind) {
            // The fingers, from whichever gesture event carries them.
            let touches = e.allTouches();
            let mut sum = [0.0f32; 2];
            let mut n = 0usize;
            for t in touches.iter() {
                let p = t.normalizedPosition();
                sum[0] += p.x as f32;
                sum[1] += p.y as f32;
                n += 1;
            }
            report(|r| {
                r.events += 1;
                r.most_fingers = r.most_fingers.max(n);
            });
            let ended = kind == NSEventType::EndGesture
                || (kind != NSEventType::Gesture && e.phase().intersects(NSEventPhase::Ended | NSEventPhase::Cancelled));
            // Travel counts only while a pinch or turn is under way: a
            // two-finger scroll pans by itself, and a midpoint kept from
            // an earlier gesture would jump the view back toward it.
            let pinching = match kind {
                NSEventType::Magnify | NSEventType::Rotate if !ended => {
                    PINCHING.store(true, std::sync::atomic::Ordering::Relaxed);
                    true
                }
                _ if ended => {
                    PINCHING.store(false, std::sync::atomic::Ordering::Relaxed);
                    false
                }
                _ => PINCHING.load(std::sync::atomic::Ordering::Relaxed),
            };
            let mid = (pinching && n >= 2).then(|| [sum[0] / n as f32, sum[1] / n as f32]);
            // Events without touches say nothing about the fingers.
            if n > 0 || ended {
                pinch_at(mid, n);
            }
            return;
        }
        let tablet = kind == NSEventType::TabletPoint || e.subtype() == NSEventSubtype::TabletPoint;
        let at = e.locationInWindow();
        let (tilt, rotation, tangential) = if tablet {
            let t = e.tilt();
            ([t.x as f32, t.y as f32], e.rotation(), e.tangentialPressure())
        } else {
            ([0.0; 2], 0.0, 0.0)
        };
        let state = PenState {
            pressure: e.pressure(),
            tilt,
            rotation,
            tangential,
            time: e.timestamp(),
            tablet,
            at: [at.x as f32, at.y as f32],
        };
        if kind == NSEventType::TabletPoint {
            // Pressure changing with the pen held still: no egui event goes
            // with it, so it only updates the readout.
            note(state);
        } else {
            push(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn at(x: f32, y: f32, p: f32) -> PenState {
        PenState { pressure: p, at: [x, y], ..Default::default() }
    }

    #[test]
    fn egui_events_take_the_pen_state_at_their_own_position() {
        // A 600 pt tall window at UI zoom 1: egui y 100 is 500 from the bottom.
        let mut f = Frame::of(vec![at(10.0, 500.0, 0.1), at(12.0, 498.0, 0.2), at(20.0, 490.0, 0.5)], 1.0, 600.0);
        assert_eq!(f.at(pos2(10.0, 100.0)).unwrap().pressure, 0.1);
        // The press's own move matches the same event again.
        assert_eq!(f.at(pos2(10.0, 100.0)).unwrap().pressure, 0.1);
        // Skipping ahead drops what came between.
        assert_eq!(f.at(pos2(20.0, 110.0)).unwrap().pressure, 0.5);
        assert!(f.at(pos2(12.0, 102.0)).is_none());
    }

    #[test]
    fn a_pinchs_fingers_moving_together_become_a_pan() {
        // Two pinch events with the midpoint 0.1 right and 0.05 down (y up).
        pinch_at(Some([0.5, 0.5]), 2);
        pinch_at(Some([0.6, 0.45]), 2);
        let pan = take_pinch_pan(eframe::egui::vec2(1000.0, 800.0));
        assert!((pan.x - 100.0).abs() < 1e-3 && (pan.y - 40.0).abs() < 1e-3, "{pan:?}");
        assert_eq!(take_pinch_pan(eframe::egui::vec2(1000.0, 800.0)), eframe::egui::Vec2::ZERO);
        // A pinch that ends starts fresh next time.
        pinch_at(None, 0);
        pinch_at(Some([0.1, 0.1]), 2);
        assert_eq!(take_pinch_pan(eframe::egui::vec2(1000.0, 800.0)), eframe::egui::Vec2::ZERO);
        // Fingers that lift with no end event, then land elsewhere, don't
        // jump the view back toward where they were.
        pinch_at(None, 1);
        pinch_at(Some([0.8, 0.8]), 2);
        assert_eq!(take_pinch_pan(eframe::egui::vec2(1000.0, 800.0)), eframe::egui::Vec2::ZERO);
        // Nor does a third finger landing (the midpoint moves, the hand doesn't).
        pinch_at(Some([0.7, 0.7]), 3);
        assert_eq!(take_pinch_pan(eframe::egui::vec2(1000.0, 800.0)), eframe::egui::Vec2::ZERO);
    }

    #[test]
    fn ui_zoom_is_undone_before_matching() {
        let mut f = Frame::of(vec![at(30.0, 300.0, 0.7)], 1.5, 600.0);
        // egui (20, 200) at zoom 1.5 is native (30, 300) from the top: 300 from the bottom.
        assert_eq!(f.at(pos2(20.0, 200.0)).unwrap().pressure, 0.7);
    }
}
