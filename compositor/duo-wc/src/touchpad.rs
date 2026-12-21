//! A real touchpad: a laptop's, a Bluetooth one, or an app's virtual one
//! (uinput). libinput reads its fingers; what is set here is how it feels,
//! and what its gestures do.
//!
//! - **Settings:** libinput leaves tap to click off and scrolls the wheel's
//!   way; here a tap clicks (two fingers: the right button, three: the
//!   middle one), a tap then a touch that moves drags, and the content goes
//!   with the fingers, as on the phone's own screen. `touchpad_tap`,
//!   `touchpad_natural_scroll`, `touchpad_speed` (duo-wc.conf) change that.
//! - **The pointer** goes by a curve of its own ([`Curve`]): fine when the
//!   finger is slow, far when it is fast, without a step in between.
//!   `touchpad_accel = libinput` takes libinput's instead.
//! - **Two fingers** pinch, and one or more rest: the app's
//!   (`zwp_pointer_gestures_v1`: smooth zoom in a browser, a picture viewer,
//!   a map).
//! - **Three or four fingers** are the compositor's: up opens the task
//!   overview, down closes it, left and right go to the next and the
//!   previous window.
//!
//! The panel an external display uses as its touchpad is not one of these:
//! that is [`crate::trackpad`].

use smithay::backend::input::{
    Event as _, GestureBeginEvent as _, GestureEndEvent as _, GesturePinchUpdateEvent as _,
    GestureSwipeUpdateEvent as _, InputEvent,
};
use smithay::backend::libinput::LibinputInputBackend;
use smithay::input::pointer::{
    GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent, GesturePinchEndEvent,
    GesturePinchUpdateEvent,
};
use smithay::reexports::input::{self as libinput, AccelProfile, DragLockState};
use smithay::utils::SERIAL_COUNTER;
use tracing::{info, warn};

use crate::state::DuoWc;

/// How far three fingers go before the swipe does its action, in libinput's
/// normalized units (1000 to the inch, about 40 to the mm).
const SWIPE_GO: f64 = 160.0;

/// `touchpad_*` in duo-wc.conf.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub tap: bool,
    pub natural_scroll: bool,
    /// The pointer goes by [`Curve`], not by libinput's acceleration.
    pub curve: bool,
    /// The pointer's speed, -1 (slow) to 1 (fast).
    pub speed: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self { tap: true, natural_scroll: true, curve: true, speed: 0.0 }
    }
}

/// The pointer's acceleration: logical px per mm of finger, by its speed.
#[derive(Debug, Default)]
pub struct Curve {
    /// The finger's speed, mm/s, averaged over about 20 ms.
    mm_s: f64,
    last_us: u64,
}

impl Curve {
    /// What libinput's flat profile sends per mm, on every touchpad (its
    /// unaccelerated deltas are the device's own units: another number on
    /// each). Measured with libinput 1.28.
    const UNITS_PER_MM: f64 = 1000.0 / 25.4 * 0.2968;

    /// px per mm at `mm_s`: 2.7 at rest, rising smoothly to 21.6.
    fn gain(mm_s: f64) -> f64 {
        let s = (mm_s / 90.0).powf(1.6);
        6.0 * (0.45 + 3.15 * s / (1.0 + s))
    }

    /// A finger's motion (libinput's, by its flat profile) as
    /// the pointer's, in logical px.
    pub fn motion(&mut self, dx: f64, dy: f64, time_us: u64, speed: f64) -> (f64, f64) {
        let gap = time_us.saturating_sub(self.last_us) as f64 / 1e6;
        self.last_us = time_us;
        if gap > 0.1 {
            self.mm_s = 0.0; // the finger rested, or a new one
        }
        let dt = gap.clamp(0.002, 0.02);
        let now = dx.hypot(dy) / Self::UNITS_PER_MM / dt;
        self.mm_s += (now - self.mm_s) * (1.0 - (-dt / 0.02).exp());
        let k = Self::gain(self.mm_s) * 3f64.powf(speed) / Self::UNITS_PER_MM;
        (dx * k, dy * k)
    }
}

/// What a swipe of three or four fingers does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OverviewOpen,
    OverviewClose,
    NextWindow,
    PreviousWindow,
}

/// A swipe going on: it does one thing, once it went far enough.
#[derive(Debug, Default)]
pub struct Swipe {
    at: (f64, f64),
    done: bool,
}

impl Swipe {
    /// The fingers went on by `dx`, `dy`.
    pub fn moved(&mut self, dx: f64, dy: f64) -> Option<Action> {
        if self.done {
            return None;
        }
        self.at = (self.at.0 + dx, self.at.1 + dy);
        let (x, y) = self.at;
        if x.abs().max(y.abs()) < SWIPE_GO {
            return None;
        }
        self.done = true;
        Some(match (x.abs() > y.abs(), x < 0.0, y < 0.0) {
            (false, _, true) => Action::OverviewOpen,
            (false, _, false) => Action::OverviewClose,
            (true, true, _) => Action::NextWindow,
            (true, false, _) => Action::PreviousWindow,
        })
    }
}

/// A libinput device came: a touchpad (the only kind that taps) gets its
/// settings.
pub fn device_added(device: &mut libinput::Device, settings: Settings, drag_lock: bool) {
    if device.config_tap_finger_count() == 0 {
        return;
    }
    let lock = if drag_lock { DragLockState::EnabledTimeout } else { DragLockState::Disabled };
    let profile = if settings.curve { AccelProfile::Flat } else { AccelProfile::Adaptive };
    let results = [
        ("tap", device.config_tap_set_enabled(settings.tap)),
        ("drag", device.config_tap_set_drag_enabled(true)),
        ("drag lock", device.config_tap_set_drag_lock_enabled(lock)),
        ("natural scroll", device.config_scroll_set_natural_scroll_enabled(settings.natural_scroll)),
        // The curve wants the finger's plain motion: the same units per mm
        // on every touchpad, no acceleration.
        ("profile", device.config_accel_set_profile(profile)),
        ("speed", device.config_accel_set_speed(if settings.curve { 0.0 } else { settings.speed })),
    ];
    let name = device.name().into_owned();
    for (what, err) in results.into_iter().filter_map(|(what, r)| r.err().map(|e| (what, e))) {
        warn!(device = name, what, ?err, "touchpad: a setting was not taken");
    }
    info!(device = name, ?settings, drag_lock, "touchpad");
}

impl DuoWc {
    /// A touchpad gesture. False: the event is none.
    pub fn touchpad_gesture(&mut self, event: &InputEvent<LibinputInputBackend>) -> bool {
        let Some(pointer) = self.seat.get_pointer() else {
            return false;
        };
        let serial = SERIAL_COUNTER.next_serial();
        match event {
            InputEvent::GestureSwipeBegin { .. } => self.pointer.swipe = Some(Swipe::default()),
            InputEvent::GestureSwipeUpdate { event } => {
                let action =
                    self.pointer.swipe.as_mut().and_then(|s| s.moved(event.delta_x(), event.delta_y()));
                if let Some(action) = action.filter(|_| !self.screen_dark() && !self.lock.locked) {
                    self.touchpad_action(action);
                }
            }
            InputEvent::GestureSwipeEnd { .. } => self.pointer.swipe = None,
            InputEvent::GesturePinchBegin { event } => {
                let (time, fingers) = (event.time_msec(), event.fingers());
                pointer.gesture_pinch_begin(self, &GesturePinchBeginEvent { serial, time, fingers });
            }
            InputEvent::GesturePinchUpdate { event } => {
                let update = GesturePinchUpdateEvent {
                    time: event.time_msec(),
                    delta: (event.delta_x(), event.delta_y()).into(),
                    scale: event.scale(),
                    rotation: event.rotation(),
                };
                pointer.gesture_pinch_update(self, &update);
            }
            InputEvent::GesturePinchEnd { event } => {
                let (time, cancelled) = (event.time_msec(), event.cancelled());
                pointer.gesture_pinch_end(self, &GesturePinchEndEvent { serial, time, cancelled });
            }
            InputEvent::GestureHoldBegin { event } => {
                let (time, fingers) = (event.time_msec(), event.fingers());
                pointer.gesture_hold_begin(self, &GestureHoldBeginEvent { serial, time, fingers });
            }
            InputEvent::GestureHoldEnd { event } => {
                let (time, cancelled) = (event.time_msec(), event.cancelled());
                pointer.gesture_hold_end(self, &GestureHoldEndEvent { serial, time, cancelled });
            }
            _ => return false,
        }
        self.note_activity();
        true
    }

    fn touchpad_action(&mut self, action: Action) {
        info!(?action, "touchpad swipe");
        match action {
            Action::OverviewOpen => self.overview_open("touchpad swipe"),
            Action::OverviewClose => self.overview_close("touchpad swipe"),
            Action::NextWindow | Action::PreviousWindow if self.taskview.open => {}
            Action::NextWindow => _ = self.cycle_windows(false),
            Action::PreviousWindow => _ = self.cycle_windows(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_finger_is_fine_and_a_fast_one_goes_far() {
        // 40 mm at a steady speed, a frame each 8 ms: px per mm.
        let px_per_mm = |mm_s: f64, speed: f64| {
            let (mut c, step) = (Curve::default(), mm_s * 0.008);
            let n = (40.0 / step) as u64;
            let px: f64 = (1..=n)
                .map(|i| c.motion(step * Curve::UNITS_PER_MM, 0.0, 1_000_000 + i * 8000, speed).0)
                .sum();
            px / (n as f64 * step)
        };
        let got: Vec<f64> = [10.0, 60.0, 150.0, 300.0].iter().map(|v| px_per_mm(*v, 0.0)).collect();
        assert!(got[0] < 4.0 && got[3] > 16.0 && got.windows(2).all(|w| w[0] < w[1]), "{got:?}");
        assert!(px_per_mm(60.0, 1.0) > 2.9 * got[1]);
    }

    fn swipe(steps: &[(f64, f64)]) -> Vec<Action> {
        let mut s = Swipe::default();
        steps.iter().filter_map(|(x, y)| s.moved(*x, *y)).collect()
    }

    #[test]
    fn a_swipe_does_one_thing() {
        assert_eq!(swipe(&[(2.0, -50.0); 20]), [Action::OverviewOpen]);
        assert_eq!(swipe(&[(2.0, 50.0); 20]), [Action::OverviewClose]);
        assert_eq!(swipe(&[(-50.0, 3.0); 20]), [Action::NextWindow]);
        assert_eq!(swipe(&[(50.0, 3.0); 20]), [Action::PreviousWindow]);
    }

    #[test]
    fn a_short_one_does_nothing() {
        assert_eq!(swipe(&[(0.0, -50.0); 3]), []);
        assert_eq!(swipe(&[(0.0, -50.0), (0.0, 50.0), (0.0, -50.0), (0.0, 50.0)]), []);
    }
}
