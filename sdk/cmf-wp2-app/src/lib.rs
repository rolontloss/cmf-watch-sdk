#![no_std]

use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

pub mod adpcm;
pub mod display;
pub mod accent;
pub mod mic;
pub mod lv;
pub mod stock;
pub mod storage;
pub mod memory;

pub use display::{Display, DisplayError, Frame};

pub const ABI: u16 = 1;
pub const ABI_MINOR: u16 = 3;
/// The package header's `abi_minor`: `wp2apps pack` reads this symbol from the ELF.
#[unsafe(no_mangle)]
pub static WP2_ABI_MINOR: u16 = ABI_MINOR;

pub const TOUCH_DOWN: u8 = 1;
pub const TOUCH_UP: u8 = 2;
pub const CROWN: u8 = 3;
pub const BUTTON: u8 = 4;
pub const PAUSE: u8 = 5;
pub const RESUME: u8 = 6;
/// ABI 1.1: a host message is in the inbox, `x` = its length; read it with [`Api::recv`].
pub const MESSAGE: u8 = 7;
/// ABI 1.2: an LVGL object event. `x` = the object's handle, `y` = the LVGL event code, `delta` = the value
/// (slider, arc, bar, roller); see [`lv`].
pub const LV: u8 = 8;
/// Heart rate, about once a second after [`Api::heart_rate`]`(true)`: `delta` = beats per minute, 0 = no reading
/// yet or off the wrist; `x` = 1 on the wrist, 0 off. Personal data: do not log it or send it unasked.
pub const HEART: u8 = 9;
/// Phone music state after [`Api::media_bind`], once at the bind and on every change: `x` = 1 playing, `y` = 1 the
/// phone is linked and has media to control (loader of 2026-11-16).
pub const MEDIA: u8 = 10;
/// GPS, about once a second after [`Api::gps`]`(true)`: `x` = fix quality (0 = no fix yet, 1 = GPS fix, 2 =
/// differential), `y` = satellites in use. Read the position with [`Api::gps_fix`] (loader of 2026-11-19).
pub const GPS: u8 = 11;
/// The finger at `x`, `y` while it is down, after [`Api::touch_moves`]: between TOUCH_DOWN and
/// TOUCH_UP, only when it moved, never more than one waiting (its point is the latest when read).
pub const TOUCH_MOVE: u8 = 12;
/// Motion, about five times a second after [`Api::accelerometer`]`(true)` or [`Api::gyroscope`]`(true)`: `x`, `y`,
/// `delta` = the newest acceleration X, Y, Z in mg (1000 = 1 g). Every sample since the last event, and the
/// gyroscope, come from [`Api::motion`].
pub const MOTION: u8 = 13;
/// The always-on display, for an app that is the watch face (`app_features!(FACE)`, stub 27, the AOD setting on):
/// `delta` = 1 the screen went to sleep and the panel stays lit for the app's own dim face (draw it now, then rarely:
/// once a minute), 0 the watch woke up (the full screen again). No other app gets it; without AOD the face app only
/// stops being shown while the screen is dark.
pub const AOD: u8 = 14;
/// The app's [`Api::alarm`] is due. An app that did not run is started for it and gets this first.
pub const ALARM: u8 = 15;
/// `BUTTON`'s `x`: 0 the crown press, 1 the back swipe (loader 3 on; before, both 0).
pub const FROM_SWIPE: i16 = 1;

/// [`Api::swipe_back`]: the back swipe's BUTTON reaches the app.
static SWIPE_BACK: AtomicBool = AtomicBool::new(true);

/// [`Api::media_key`] commands, as the stock music controls send them.
pub const MEDIA_PLAY: u8 = 1;
pub const MEDIA_PAUSE: u8 = 2;
pub const MEDIA_PREV: u8 = 3;
pub const MEDIA_NEXT: u8 = 4;
/// One step of the phone's media volume, as the stock volume popup sends it (its crown sends one per six detents).
/// The loaders of 2026-11-16 to 2026-11-19 answer `-22`: check the result and fall back.
pub const MEDIA_VOLUME_UP: u8 = 5;
pub const MEDIA_VOLUME_DOWN: u8 = 6;

/// SENSOR records for `lv_submit` (docs/abi-1.4.md, "Heart rate"); statics, so they lie in the app block.
#[doc(hidden)]
pub static HEART_ON: &[u8] = &[0x13, 2, 0, 0, 1, 1];
#[doc(hidden)]
pub static HEART_OFF: &[u8] = &[0x13, 2, 0, 0, 1, 0];
#[doc(hidden)]
pub static GPS_ON: &[u8] = &[0x13, 2, 0, 0, 2, 1];
#[doc(hidden)]
pub static GPS_OFF: &[u8] = &[0x13, 2, 0, 0, 2, 0];
#[doc(hidden)]
pub static ACCEL_ON: &[u8] = &[0x13, 2, 0, 0, 3, 1];
#[doc(hidden)]
pub static ACCEL_OFF: &[u8] = &[0x13, 2, 0, 0, 3, 0];
#[doc(hidden)]
pub static GYRO_ON: &[u8] = &[0x13, 2, 0, 0, 4, 1];
#[doc(hidden)]
pub static GYRO_OFF: &[u8] = &[0x13, 2, 0, 0, 4, 0];
/// STATUS records (docs/abi-1.4.md, "Status bar").
#[doc(hidden)]
pub static STATUS_ON: &[u8] = &[0x1F, 1, 0, 0, 1];
#[doc(hidden)]
pub static STATUS_OFF: &[u8] = &[0x1F, 1, 0, 0, 0];
/// MOVES records (docs/abi-1.4.md, "Touch moves").
#[doc(hidden)]
pub static MOVES_ON: &[u8] = &[0x20, 1, 0, 0, 1];
#[doc(hidden)]
pub static MOVES_OFF: &[u8] = &[0x20, 1, 0, 0, 0];
#[doc(hidden)]
pub const GPS_FIX_LEN: usize = 20;

/// Today's steps as the watch counts them. Personal data: do not log it or send it unasked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steps {
    pub today: u32,
    /// The daily goal, the stock steps ring's.
    pub goal: u32,
}

/// The latest GPS fix as the watch parsed it (docs/abi-1.4.md, "GPS"). Personal data: show it, record it on the
/// watch if the user asked for that, but never log it or send it unasked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpsFix {
    /// Latitude and longitude in 1e-7 degrees (north and east positive); 0 without a fix.
    pub lat_e7: i32,
    pub lon_e7: i32,
    /// Altitude above mean sea level in decimetres, as the receiver's GGA gives it.
    pub alt_dm: i32,
    /// `Api.millis` clock when the loader read it.
    pub ms: u32,
    /// GGA fix quality: 0 no fix, 1 GPS, 2 differential.
    pub fix: u8,
    /// Satellites in use.
    pub sats: u8,
    /// Seconds from the GPS start to its first fix, 0 until then.
    pub ttff_s: u16,
}

impl GpsFix {
    #[doc(hidden)]
    pub fn from_bytes(b: &[u8; GPS_FIX_LEN]) -> GpsFix {
        let i = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        GpsFix {
            lat_e7: i(0),
            lon_e7: i(4),
            alt_dm: i(8),
            ms: i(12) as u32,
            fix: b[16],
            sats: b[17],
            ttff_s: u16::from_le_bytes([b[18], b[19]]),
        }
    }
}

/// Most samples in one [`Motion`].
pub const MOTION_SAMPLES: usize = 5;
#[doc(hidden)]
pub const MOTION_LEN: usize = 8 + MOTION_SAMPLES * 12;

/// One motion sample, X Y Z in the stock's watch axes. Lying still with the face up, `accel` is about `[0, 0, 1000]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionSample {
    /// Acceleration in mg (1000 = 1 g).
    pub accel: [i16; 3],
    /// Turning speed in 0.1 degrees per second; zeros when [`Motion::gyro`] is false.
    pub gyro: [i16; 3],
}

/// The latest batch of motion samples (docs/abi-1.4.md, "Motion").
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// The watch's clock at the batch; the same value twice = the same batch.
    pub ms: u32,
    /// The gyroscope runs, so `gyro` in the samples is real.
    pub gyro: bool,
    count: u8,
    batch: [MotionSample; MOTION_SAMPLES],
}

impl Motion {
    /// Oldest first, 25 a second.
    pub fn samples(&self) -> &[MotionSample] {
        &self.batch[..usize::from(self.count).min(MOTION_SAMPLES)]
    }

    #[doc(hidden)]
    pub fn from_bytes(b: &[u8; MOTION_LEN]) -> Motion {
        let mut m = Motion { ms: u32::from_le_bytes([b[0], b[1], b[2], b[3]]), gyro: b[5] != 0, count: b[4], ..Motion::default() };
        for (s, b) in m.batch.iter_mut().zip(b[8..].chunks_exact(12)) {
            let v = |i: usize| i16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
            *s = MotionSample { accel: [v(0), v(1), v(2)], gyro: [v(3), v(4), v(5)] };
        }
        m
    }
}

/// Longest message in either direction.
pub const MSG_MAX: usize = 128;
/// Largest blob [`Api::save`] keeps.
pub const STORE_MAX: usize = 4096;

/// `x`, `y`: touch point for `TOUCH_DOWN`/`TOUCH_UP`. `delta`: for `CROWN`, the direction of one detent,
/// `+1` or `-1` per event, never a magnitude (a fast turn is several events); 0 otherwise.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Event {
    pub kind: u8,
    pub _pad: u8,
    pub x: i16,
    pub y: i16,
    pub delta: i16,
}

#[repr(C)]
pub struct Api {
    pub abi: u16,
    pub abi_minor: u16,
    pub width: u16,
    pub height: u16,
    pub fill_rect: extern "C" fn(x: i16, y: i16, w: u16, h: u16, rgb565: u16),
    pub draw_text: extern "C" fn(x: i16, y: i16, text: *const u8, len: usize, rgb565: u16),
    pub present: extern "C" fn(),
    pub next_event: extern "C" fn(event: *mut Event, timeout_ms: u32) -> bool,
    pub motor: extern "C" fn(duty_permille: u16, freq_hz: u16) -> i32,
    pub millis: extern "C" fn() -> u32,
    pub exit: extern "C" fn(code: i32) -> !,
    // ABI 1.1 (docs/abi-1.1.md)
    pub send_msg: extern "C" fn(data: *const u8, len: usize) -> i32,
    pub recv_msg: extern "C" fn(buf: *mut u8, cap: usize) -> i32,
    pub load_data: extern "C" fn(buf: *mut u8, cap: usize) -> i32,
    pub save_data: extern "C" fn(data: *const u8, len: usize) -> i32,
    pub get_time: extern "C" fn(out: *mut Time) -> i32,
    pub get_battery: extern "C" fn() -> i32,
    pub screen_on: extern "C" fn(on: bool) -> i32,
    // ABI 1.2 (docs/specs/2026-11-11-lvgl-apps-design.md): never read when `abi_minor < 2`
    pub lv_submit: extern "C" fn(buf: *const u8, len: usize) -> i32,
    // ABI 1.3 (docs/abi-1.3.md): never read when `abi_minor < 3`
    pub own_back: extern "C" fn(on: bool),
}

/// Local wall-clock time as the watch shows it. `weekday` 0 = Sunday; `utc_offset_min` as set by the phone app.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Time {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub weekday: u8,
    pub millis: u16,
    pub utc_offset_min: i16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub full: bool,
    pub charger: bool,
}

/// One bitmap asset carried in the app's package: `w * h` row-major RGB565 pixels (2 bytes per pixel), generated
/// from `bitmaps/*.png` next to `Cargo.toml` by `python -m wp2apps.bitmaps` (`scripts/build-app` runs it) behind
/// [`bitmaps!`]. Draw it with [`Api::pixels`] (canvas apps) or [`lv::Batch::set_image`] (LVGL apps); see
/// docs/bitmap-assets.md for the limits.
#[derive(Clone, Copy)]
pub struct Bitmap {
    pub w: u16,
    pub h: u16,
    pub px: &'static [u16],
}

impl Bitmap {
    /// `false` when a side is outside 1..=466 or `px` does not hold exactly `w * h` pixels (drawing refuses it).
    pub fn ok(&self) -> bool {
        (1..=466).contains(&self.w) && (1..=466).contains(&self.h)
            && self.px.len() == usize::from(self.w) * usize::from(self.h)
    }
}
#[derive(Clone, Copy)]
pub struct BitmapA {
    pub w: u16,
    pub h: u16,
    pub px: &'static [u8],
}

impl BitmapA {
    /// `false` when a side is outside 1..=466 or `px` does not hold exactly `w * h * 3` bytes
    /// (RGB565 + A8, 3 bytes per pixel).
    pub fn ok(&self) -> bool {
        (1..=466).contains(&self.w) && (1..=466).contains(&self.h)
            && self.px.len() == usize::from(self.w) * usize::from(self.h) * 3
    }
}

impl Api {
    pub fn rect(&self, x: i16, y: i16, w: u16, h: u16, rgb565: u16) {
        (self.fill_rect)(x, y, w, h, rgb565)
    }

    /// 8x8 font at 2x, 16 px per char. ASCII and Cyrillic (А-я, Ё, ё) have glyphs, any other char draws as `?`.
    pub fn text(&self, x: i16, y: i16, text: &str, rgb565: u16) {
        (self.draw_text)(x, y, text.as_ptr(), text.len(), rgb565)
    }

    /// Draws a bitmap: `w * h` row-major RGB565 pixels at (x, y), clipped to the screen (docs/bitmap-assets.md).
    /// On a loader with bitmap assets and pixels inside the app block (a `static` or a generated bitmap) this is a
    /// single row-wise copy. Older loaders, the simulator, and pixels outside the app block fall back to the same
    /// picture in spans of [`Api::rect`]. Returns `0`, `-1` for a side outside 1..=466 or a `px` shorter than
    /// `w * h`, or `-16` while direct display is active. Canvas apps only: LVGL apps use [`lv::Batch::set_image`].
    pub fn pixels(&self, px: &[u16], x: i16, y: i16, w: u16, h: u16) -> i32 {
        if !(1..=466).contains(&w) || !(1..=466).contains(&h) || px.len() < usize::from(w) * usize::from(h) {
            return -1;
        }
        if self.abi_minor >= 2 {
            // lv_submit takes a record in the app block: a static, not the stack (like HEART_ON)
            static mut BUF: [u8; 16] = [0x1B, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
            buf[4..8].copy_from_slice(&(px.as_ptr() as u32).to_le_bytes());
            buf[8..10].copy_from_slice(&x.to_le_bytes());
            buf[10..12].copy_from_slice(&y.to_le_bytes());
            buf[12..14].copy_from_slice(&w.to_le_bytes());
            buf[14..16].copy_from_slice(&h.to_le_bytes());
            match (self.lv_submit)(buf.as_ptr(), buf.len()) {
                rc @ (0 | -16) => return rc,
                _ => {}
            }
        }
        // Fallback: merge equal neighbours into spans, one rect per span (fast path refused or absent)
        for row in 0..usize::from(h) {
            let r = &px[row * usize::from(w)..(row + 1) * usize::from(w)];
            let mut a = 0;
            while a < r.len() {
                let mut b = a + 1;
                while b < r.len() && r[b] == r[a] {
                    b += 1;
                }
                self.rect(x.saturating_add(a as i16), y.saturating_add(row as i16), (b - a) as u16, 1, r[a]);
                a = b;
            }
        }
        0
    }

    pub fn show(&self) {
        (self.present)()
    }

    pub fn event(&self, timeout_ms: u32) -> Option<Event> {
        loop {
            let mut event = Event::default();
            let got = (self.next_event)(&mut event, timeout_ms).then_some(event)?;
            // the back swipe, off (swipe_back(false)): as if it never came (the wait starts again: a swipe is rare)
            if got.kind != BUTTON || got.x != FROM_SWIPE || SWIPE_BACK.load(Ordering::Relaxed) {
                return Some(got);
            }
        }
    }

    /// `false`: the right swipe is no "back" in this app (a map pans, a list scrolls under the finger); only the crown
    /// press is. For an app that [owns back](Api::own_back) (the loader reads every BUTTON as handled); the swipe
    /// still escapes a hung app. Every app starts with it on.
    pub fn swipe_back(&self, on: bool) {
        SWIPE_BACK.store(on, Ordering::Relaxed);
    }

    /// `duty_permille` 0..=1000 (0 = off), `freq_hz` 1..=20000. Returns 0, or:
    /// `-1` out of range; `-3` paused under a stock popup (between `PAUSE` and `RESUME`);
    /// `-4` locked: the loader cut a run longer than 2000 ms, and the motor stays off until `vibrate(0, _)`;
    /// another negative value is a PWM driver error.
    pub fn vibrate(&self, duty_permille: u16, freq_hz: u16) -> i32 {
        (self.motor)(duty_permille, freq_hz)
    }

    pub fn now(&self) -> u32 {
        (self.millis)()
    }

    /// Queues a message (1..=[`MSG_MAX`] bytes) for the host. `0`, or `-1` bad length, `-11` outbox full
    /// (4 queued), `-107` no wp2apps host connected.
    pub fn send(&self, data: &[u8]) -> i32 {
        (self.send_msg)(data.as_ptr(), data.len())
    }

    /// Takes the oldest host message into `buf`. `None` if the inbox is empty or `buf` is shorter than the message
    /// (then it stays queued; [`MSG_MAX`] always fits).
    pub fn recv<'a>(&self, buf: &'a mut [u8]) -> Option<&'a [u8]> {
        let n = (self.recv_msg)(buf.as_mut_ptr(), buf.len());
        (n > 0).then(|| &buf[..n as usize])
    }

    /// The app's stored blob: its length (`0` = nothing stored), `-1` if `buf` is too short, `-5` I/O error.
    pub fn load(&self, buf: &mut [u8]) -> i32 {
        (self.load_data)(buf.as_mut_ptr(), buf.len())
    }

    /// Replaces the stored blob atomically (at most [`STORE_MAX`] bytes; empty deletes it). Writes NAND: call on
    /// change, not per frame. `0`, `-1` too long, `-5` I/O error.
    pub fn save(&self, data: &[u8]) -> i32 {
        (self.save_data)(data.as_ptr(), data.len())
    }

    pub fn time(&self) -> Option<Time> {
        let mut t = Time::default();
        ((self.get_time)(&mut t) == 0).then_some(t)
    }

    pub fn battery(&self) -> Option<Battery> {
        let b = (self.get_battery)();
        (b >= 0).then(|| Battery {
            percent: b as u8,
            charging: b & 0x100 != 0,
            full: b & 0x200 != 0,
            charger: b & 0x400 != 0,
        })
    }

    /// The LVGL command channel, `None` on a loader older than 1.2 (the table has no `lv_submit` then).
    pub fn lv(&self) -> Option<lv::Lv> {
        (self.abi_minor >= 2).then(|| lv::Lv(self.lv_submit))
    }

    /// Keeps the display on while this app runs in the foreground; the loader drops it on pause and exit.
    pub fn keep_screen_on(&self, on: bool) {
        (self.screen_on)(on);
    }

    /// [`TOUCH_MOVE`] events while a finger is down (`true`), for a drag that follows the finger (a map); every app
    /// starts without them. `0`, or `-22` on an older loader (no moves: TOUCH_DOWN and TOUCH_UP only).
    pub fn touch_moves(&self, on: bool) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        let r = if on { MOVES_ON } else { MOVES_OFF };
        (self.lv_submit)(r.as_ptr(), r.len())
    }

    /// Shows (`true`, as every app starts) or hides the loader's status bar (the time and GPS bars at the top of
    /// the panel) for a screen that needs the top, as a rotary keyboard's ring. `0`, or `-22` on an older loader (the bar
    /// stays).
    pub fn status_bar(&self, on: bool) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        let r = if on { STATUS_ON } else { STATUS_OFF };
        (self.lv_submit)(r.as_ptr(), r.len())
    }

    /// Starts (`true`) or stops the watch's continuous heart-rate measurement for this app; while it runs in the
    /// foreground a [`HEART`] event comes about once a second. The loader stops the measurement on exit, crash,
    /// force stop and `PAUSE`, and starts it again on `RESUME`; a new launch starts with it off. Costs battery:
    /// ask only while the value is on screen or recorded. `0`, or `-22` on a loader older than 2026-11-14 (no
    /// heart rate there; ABI 1.3, no `abi_minor` change).
    pub fn heart_rate(&self, on: bool) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        let r = if on { HEART_ON } else { HEART_OFF };
        (self.lv_submit)(r.as_ptr(), r.len())
    }

    /// Turns the watch's GPS on (`true`) or off for this app; while it runs in the foreground a [`GPS`] event comes
    /// about once a second, and [`Api::gps_fix`] reads the position. The loader turns the GPS off on exit, crash,
    /// force stop and `PAUSE`, and on again on `RESUME`; a new launch starts with it off. A GPS a stock workout
    /// already runs is only read, never turned off. Costs battery (the receiver is on): ask only while the position
    /// is shown or recorded. The stock also stores a point of its own every few seconds while the GPS has a fix
    /// (docs/abi-1.4.md, "GPS"). `0`, or `-22` on a loader older than 2026-11-19 (ABI 1.3, no `abi_minor` change).
    pub fn gps(&self, on: bool) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        let r = if on { GPS_ON } else { GPS_OFF };
        (self.lv_submit)(r.as_ptr(), r.len())
    }

    /// The latest fix after [`Api::gps`]`(true)`; `fix` 0 until the receiver has one. `None` while the app has not
    /// asked for the GPS, and on a loader older than 2026-11-19.
    pub fn gps_fix(&self) -> Option<GpsFix> {
        if self.abi_minor < 2 {
            return None;
        }
        // lv_submit takes only buffers inside the app block: a static, not the stack; the loader fills the payload
        static mut BUF: [u8; 4 + GPS_FIX_LEN] = [0; 4 + GPS_FIX_LEN];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[..4].copy_from_slice(&[0x18, GPS_FIX_LEN as u8, 0, 0]);
        if (self.lv_submit)(buf.as_ptr(), buf.len()) != 0 {
            return None;
        }
        let b = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(BUF)) };
        Some(GpsFix::from_bytes(b[4..].try_into().unwrap()))
    }

    /// Hands this app the accelerometer (`true`) or stops; while the app runs in the foreground a [`MOTION`] event comes
    /// about five times a second. Off at every launch, on `PAUSE` (and on again on `RESUME`) and at exit. The watch
    /// itself always runs this sensor, so it costs only the app's own work. `0`, or `-22` on an older loader (ABI 1.3, no
    /// `abi_minor` change).
    pub fn accelerometer(&self, on: bool) -> i32 {
        self.motion_sensor(if on { ACCEL_ON } else { ACCEL_OFF })
    }

    /// Turns the gyroscope on (`true`) or off for this app: [`MOTION`] events as with [`Api::accelerometer`], and
    /// [`Api::motion`] carries the turning speed too. Same lifecycle; one the stock's wrist gestures already run is
    /// only read. Costs battery. `0`; [`E_UNSUPPORTED`] on a watch without one (Watch Pro 2); `-22` on an
    /// older loader.
    pub fn gyroscope(&self, on: bool) -> i32 {
        self.motion_sensor(if on { GYRO_ON } else { GYRO_OFF })
    }

    /// Today's steps and the goal, read when called: the watch counts them anyway, so it costs nothing to ask once a
    /// minute. `None` on a loader older than 2026-12-22 and on the Watch 3 Pro.
    pub fn steps(&self) -> Option<Steps> {
        if self.abi_minor < 2 {
            return None;
        }
        static mut BUF: [u8; 12] = [0; 12];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[..4].copy_from_slice(&[0x22, 8, 0, 0]);
        if (self.lv_submit)(buf.as_ptr(), buf.len()) != 0 {
            return None;
        }
        let b = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(BUF)) };
        let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some(Steps { today: u(4), goal: u(8) })
    }

    /// Sets the app's one alarm `delay_ms` from now (at most 24 days), 0 = none; a new one replaces it. The watch wakes
    /// for it, also from deep sleep, lights the screen for 5 s and gives the app an [`ALARM`] event; an app that does
    /// not run is started. While another app runs, that one stays and a notification names this app, which gets the
    /// event when it is opened. Kept in RAM: a reboot loses it. `0`; `-1` too long; `-95` an older stub (before 28) or
    /// the Watch 3 Pro; `-22` an older loader.
    pub fn alarm(&self, delay_ms: u32) -> i32 {
        let b = delay_ms.to_le_bytes();
        self.record(&[0x23, 4, 0, 0, b[0], b[1], b[2], b[3]])
    }

    /// A notification like the phone's: popup, vibration (not under do-not-disturb) and an entry in the watch's list.
    /// `title` 1..=59 bytes, `text` at most 180, both cut to whole characters. It covers the app, which gets PAUSE.
    /// `0`; `-11` within 5 s of the last one; `-22` an empty title or an older loader; `-95` on the Watch 3 Pro.
    pub fn notify(&self, title: &str, text: &str) -> i32 {
        let (title, text) = (&title[..title.floor_char_boundary(59)], &text[..text.floor_char_boundary(180)]);
        let n = 5 + title.len();
        let mut rec = [0u8; 5 + 59 + 180];
        rec[..5].copy_from_slice(&[0x24, (1 + title.len() + text.len()) as u8, 0, 0, title.len() as u8]);
        rec[5..n].copy_from_slice(title.as_bytes());
        rec[n..n + text.len()].copy_from_slice(text.as_bytes());
        self.record(&rec[..n + text.len()])
    }

    // the loader takes records from the app block only, and the stack is not in it
    fn record(&self, r: &[u8]) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        static mut BUF: [u8; 244] = [0; 244];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[..r.len()].copy_from_slice(r);
        (self.lv_submit)(buf.as_ptr(), r.len())
    }

    fn motion_sensor(&self, r: &'static [u8]) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        (self.lv_submit)(r.as_ptr(), r.len())
    }

    /// The latest batch of motion samples: call it at every [`MOTION`] event to get them all. `None` while the app has
    /// asked for neither sensor, in the half second after the gyroscope
    /// switched, and on an older loader.
    pub fn motion(&self) -> Option<Motion> {
        if self.abi_minor < 2 {
            return None;
        }
        static mut BUF: [u8; 4 + MOTION_LEN] = [0; 4 + MOTION_LEN];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[..4].copy_from_slice(&[0x21, MOTION_LEN as u8, 0, 0]);
        if (self.lv_submit)(buf.as_ptr(), buf.len()) != 0 {
            return None;
        }
        let b = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(BUF)) };
        Some(Motion::from_bytes(b[4..].try_into().unwrap()))
    }

    /// Sends a music command to the phone ([`MEDIA_PLAY`], [`MEDIA_PAUSE`], [`MEDIA_PREV`], [`MEDIA_NEXT`],
    /// [`MEDIA_VOLUME_UP`], [`MEDIA_VOLUME_DOWN`]), as the stock music controls do. `0`; `-19` when the phone is not
    /// linked or has no media; `-22` for another value, on a loader older than 2026-11-16, and for the volume
    /// commands on the loaders of 2026-11-16 to 2026-11-19. Waits for the loader's UI tick: with the panel dark it returns once it
    /// is lit again.
    pub fn media_key(&self, cmd: u8) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        static mut BUF: [u8; 5] = [0x16, 1, 0, 0, 0];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[4] = cmd;
        (self.lv_submit)(buf.as_ptr(), buf.len())
    }

    /// Has the loader show the phone's track in two labels (`title`, `artist`; `None` = not shown): it writes them
    /// once a second while the app runs in the foreground, and sends [`MEDIA`] at once and on every change of
    /// playing/available. Call again to change the labels; [`Api::media_unbind`] stops it (the app's exit does
    /// too). `0`; `-22` for a handle that is not a live label, before the first LVGL batch, and on a loader older
    /// than 2026-11-16.
    pub fn media_bind(&self, title: Option<lv::Obj>, artist: Option<lv::Obj>) -> i32 {
        self.media_record(true, title.map_or(0, |o| o.0), artist.map_or(0, |o| o.0))
    }

    /// Stops [`Api::media_bind`]: the labels keep their last text, no more [`MEDIA`] events.
    pub fn media_unbind(&self) -> i32 {
        self.media_record(false, 0, 0)
    }

    fn media_record(&self, on: bool, title: u16, artist: u16) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        static mut BUF: [u8; 9] = [0x17, 5, 0, 0, 0, 0, 0, 0, 0];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[4] = on.into();
        buf[5..7].copy_from_slice(&title.to_le_bytes());
        buf[7..9].copy_from_slice(&artist.to_le_bytes());
        (self.lv_submit)(buf.as_ptr(), buf.len())
    }

    /// Opens the speaker for 16-bit mono PCM at `rate_khz` (8, 16, 24, 32 or 48; docs/abi-1.4.md, "Audio"). The
    /// loader plays it while the app runs in the foreground: a pause (call, alarm, notification) stops the sound and
    /// drops what was queued, `RESUME` opens it again by itself; exit, crash and force stop close it. While it plays
    /// the panel stays lit. `0`; `-22` for another rate and on a loader older than 2026-11-21.
    pub fn audio_open(&self, rate_khz: u8) -> i32 {
        static mut BUF: [u8; 6] = [0x18, 2, 0, 0, 1, 0];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[5] = rate_khz;
        self.audio_record(buf)
    }

    /// Queues samples (little-endian i16) for the speaker; returns how many **bytes** it took (0 when the loader's
    /// 6 KiB queue is full: try again after a short wait), `-107` when not open, `-12` when the speaker could not
    /// be opened, `-22` for a buffer outside the app block or an odd length. `pcm` must be a `static` (the stack
    /// is not in the app block).
    pub fn audio_write(&self, pcm: &[u8]) -> i32 {
        self.pcm_record(2, pcm.as_ptr() as usize, pcm.len())
    }

    /// Speaker volume, 0..=100 % of the watch's maximum (0 mutes). Until the first call the system's level is used.
    pub fn audio_volume(&self, percent: u8) -> i32 {
        static mut BUF: [u8; 6] = [0x18, 2, 0, 0, 4, 0];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[5] = percent.min(100);
        self.audio_record(buf)
    }

    /// Bytes still queued in the loader (not yet given to the speaker), or the negative error of the last open.
    pub fn audio_queued(&self) -> i32 {
        static BUF: [u8; 5] = [0x18, 1, 0, 0, 5];
        self.audio_record(&BUF)
    }

    /// Stops the sound and drops what is queued.
    pub fn audio_close(&self) -> i32 {
        static BUF: [u8; 5] = [0x18, 1, 0, 0, 3];
        self.audio_record(&BUF)
    }

    /// Starts the mic: 16 kHz mono 16-bit PCM (docs/abi-1.4.md, "Mic"), collected by the loader (256 ms of it)
    /// while the app runs in the foreground; a pause stops it, `RESUME` starts it again; exit, crash and force stop
    /// end it. While it records the panel stays lit. `0`; `-22` on a loader before 6.
    pub fn mic_open(&self) -> i32 {
        static BUF: [u8; 5] = [0x18, 1, 0, 0, 6];
        self.audio_record(&BUF)
    }

    /// Takes recorded samples (little-endian i16) into `pcm`: bytes taken (0: none yet), or `-12` when the mic
    /// could not be opened. `pcm` must be a `static` (the stack is not in the app block).
    pub fn mic_read(&self, pcm: &mut [u8]) -> i32 {
        self.pcm_record(7, pcm.as_mut_ptr() as usize, pcm.len())
    }

    /// Stops the mic.
    pub fn mic_close(&self) -> i32 {
        static BUF: [u8; 5] = [0x18, 1, 0, 0, 8];
        self.audio_record(&BUF)
    }

    /// AUDIO write / MIC read: `[0x18, 9, 0, 0, op, ptr:u32, len:u32]`; the simulator (64-bit) takes the whole
    /// pointer, `[0x18, 13, 0, 0, op, ptr:u64, len:u32]`.
    fn pcm_record(&self, op: u8, ptr: usize, len: usize) -> i32 {
        const P: usize = core::mem::size_of::<usize>();
        static mut BUF: [u8; 9 + P] = [0; 9 + P];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[..5].copy_from_slice(&[0x18, (5 + P) as u8, 0, 0, op]);
        buf[5..5 + P].copy_from_slice(&ptr.to_le_bytes());
        buf[5 + P..].copy_from_slice(&(len as u32).to_le_bytes());
        self.audio_record(buf)
    }

    fn audio_record(&self, buf: &[u8]) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        (self.lv_submit)(buf.as_ptr(), buf.len())
    }

    /// The app's widget on the cards left of the watch face (`wp2apps cards set widgets:0x40/<slot + 1>`): a
    /// `title` (one line, up to 23 bytes) and a `value` (up to 39 bytes, `\n` starts a second line), cut at a char
    /// boundary. Kept on NAND until the next call or the app's removal; the card shows it from its next layout
    /// (the face shown again). Each call writes NAND: call it when the value changes, not every frame. `0`, `-5` on
    /// a write error, `-22` on a loader without widgets.
    pub fn widget(&self, title: &str, value: &str) -> i32 {
        if self.abi_minor < 2 {
            return -22;
        }
        // lv_submit takes only buffers inside the app block: a static, not the stack
        static mut BUF: [u8; WIDGET_BATCH] = [0; WIDGET_BATCH];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        *buf = widget_record(title, value);
        (self.lv_submit)(buf.as_ptr(), buf.len())
    }

    /// A `columns` card (stub 10, docs/app-guide.md "Widget"): one to four columns, each a caption, one of the app's
    /// widget icons (`widget-icons/` next to `Cargo.toml`, by index in file name order) and a value, laid out as the
    /// stock weather-by-hour widget. Text over 9 bytes is cut at a char boundary. `0`; `-22` when the watch's stub
    /// cannot draw it (before stub 10, or a loader up to `loader-2026-11-22-884e9a6`), for 0 or more than 4 columns or
    /// an icon index over 15: fall back to [`Api::widget`] (with `º`, its font has no `°`). An icon the package lacks
    /// is left out, the card stays. Writes NAND like `widget`.
    pub fn widget_columns(&self, columns: &[Column]) -> i32 {
        match columns_record(columns) {
            Some((rec, n)) => self.widget_v2(&rec[..n]),
            None => -22,
        }
    }

    /// A v2 widget record as is (`FF ‖ template ‖ fields`, up to 128 bytes, docs/widget-push.md). `-22` for a record
    /// the loader refuses or the running stub does not draw.
    pub fn widget_v2(&self, rec: &[u8]) -> i32 {
        if self.abi_minor < 2 || rec.is_empty() || rec.len() > WIDGET_V2_MAX {
            return -22;
        }
        // lv_submit takes only buffers inside the app block: a static, not the stack
        static mut BUF: [u8; 4 + WIDGET_V2_MAX] = [0; 4 + WIDGET_V2_MAX];
        let buf = unsafe { &mut *core::ptr::addr_of_mut!(BUF) };
        buf[..4].copy_from_slice(&[0x14, rec.len() as u8, 0, 0]);
        buf[4..4 + rec.len()].copy_from_slice(rec);
        (self.lv_submit)(buf.as_ptr(), 4 + rec.len())
    }

    /// `true` when the app runs as its page next to the watch face (`app_features!(PAGE)`, docs/app-guide.md "Page"),
    /// `false` in the Apps menu and on a loader without pages. On a page the crown and the button stay with the
    /// watch (no BUTTON), and swiping away gives PAUSE, back RESUME.
    pub fn on_page(&self) -> bool {
        if self.abi_minor < 2 {
            return false;
        }
        static mut BUF: [u8; 4] = [0x15, 0, 0, 0];
        (self.lv_submit)(unsafe { core::ptr::addr_of!(BUF) } as *const u8, 4) == 1
    }

    /// ABI 1.3: `true` = this app handles BUTTON ("back") itself and exits by returning; the loader then stops it
    /// only if it leaves a BUTTON unread for 1 s (hung). A no-op on an older loader.
    pub fn own_back(&self, on: bool) {
        if self.abi_minor >= 3 {
            (self.own_back)(on);
        }
    }
}

const WIDGET_BATCH: usize = 4 + 64;
const WIDGET_V2_MAX: usize = 128;

/// One column of [`Api::widget_columns`]: `icon` is an index into the app's widget icons, `None` for none.
#[derive(Clone, Copy, Debug)]
pub struct Column<'a> {
    pub caption: &'a str,
    pub icon: Option<u8>,
    pub value: &'a str,
}

/// The v2 `columns` record (`FF 01 n`, then per column caption[10] ‖ icon ‖ value[10]) and its length; None for 0
/// or more than 4 columns or an icon over 15. The same bytes as `wp2apps.install.columns_record`.
#[doc(hidden)]
pub fn columns_record(columns: &[Column]) -> Option<([u8; WIDGET_V2_MAX], usize)> {
    if columns.is_empty() || columns.len() > 4 || columns.iter().any(|c| c.icon.is_some_and(|i| i > 15)) {
        return None;
    }
    let mut out = [0u8; WIDGET_V2_MAX];
    out[..3].copy_from_slice(&[0xFF, 1, columns.len() as u8]);
    for (i, c) in columns.iter().enumerate() {
        let at = 3 + 21 * i;
        put(&mut out[at..at + 10], c.caption);
        out[at + 10] = c.icon.unwrap_or(0xFF);
        put(&mut out[at + 11..at + 21], c.value);
    }
    Some((out, 3 + 21 * columns.len()))
}

/// `s` into `out`, cut at a char boundary so a NUL stays
fn put(out: &mut [u8], s: &str) {
    let mut n = s.len().min(out.len() - 1);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    out[..n].copy_from_slice(&s.as_bytes()[..n]);
}

/// FILE batches (lv_submit op 0x16): one static buffer in the app block; a read comes back in it.
const FILE_BATCH: usize = 2048;
/// Longest name for [`Api::file_write`] and friends: `[a-z0-9_.]`, not starting with a dot.
pub const FILE_NAME_MAX: usize = 20;
/// Most bytes one [`Api::file_write`] takes (append more for a bigger file).
pub const FILE_CHUNK: usize = FILE_BATCH - 6 - FILE_NAME_MAX;
static mut FILE_REC: [u8; FILE_BATCH] = [0; FILE_BATCH];

impl Api {
    /// `cap`: the record's length for a read (the bytes land in it), 0 for the exact record.
    fn file_rec(&self, cmd: u8, name: &str, rest: &[u8], cap: usize) -> (i32, &'static [u8]) {
        let n = name.len();
        if self.abi_minor < 2 || n == 0 || n > FILE_NAME_MAX || 6 + n + rest.len() > FILE_BATCH {
            return (-22, &[]);
        }
        // one app thread
        let r = unsafe { &mut *core::ptr::addr_of_mut!(FILE_REC) };
        r[..6].copy_from_slice(&[0x16, 0, 0, 0, cmd, n as u8]);
        r[6..6 + n].copy_from_slice(name.as_bytes());
        r[6 + n..6 + n + rest.len()].copy_from_slice(rest);
        let len = cap.clamp(6 + n + rest.len(), FILE_BATCH);
        let rc = (self.lv_submit)(r.as_ptr(), len);
        (rc, &r[..rc.clamp(0, len as i32) as usize])
    }

    fn read_chunks(&self, cmd: u8, name: &str, skip: usize, buf: &mut [u8]) -> i32 {
        let mut got = 0;
        while got < buf.len() {
            // only what is left: the loader's open file then stands at the next call's byte (no reopen and re-skip)
            let want = (buf.len() - got).clamp(10 + name.len(), FILE_BATCH);
            let (rc, data) = self.file_rec(cmd, name, &((skip + got) as u32).to_le_bytes(), want);
            if rc < 0 {
                return if got > 0 { got as i32 } else { rc };
            }
            let k = data.len().min(buf.len() - got);
            buf[got..got + k].copy_from_slice(&data[..k]);
            got += k;
            if data.len() < want {
                break;
            }
        }
        got as i32
    }

    /// Reads the app's own file `name` from byte `skip` into `buf`: bytes read, or < 0 (no such file). Big data that
    /// does not fit the 4 KiB [`Api::save`] blob, such as offline map tiles. Needs a loader with FILE (-22 before).
    pub fn file_read(&self, name: &str, skip: usize, buf: &mut [u8]) -> i32 {
        self.read_chunks(1, name, skip, buf)
    }

    /// Writes `data` (at most [`FILE_CHUNK`] bytes) to the app's file `name`, replacing it, or after its end with
    /// `append`. Writes NAND synchronously.
    pub fn file_write(&self, name: &str, data: &[u8], append: bool) -> i32 {
        self.file_rec(if append { 3 } else { 2 }, name, data, 0).0
    }

    /// Reads the watch's own emoji font (`/NAND:C/emoji28.font`, read-only: the 52 emoji the stock notifications
    /// draw) from byte `skip`, as [`Api::file_read`]. `-22` on a loader before 6.
    pub fn emoji_read(&self, skip: usize, buf: &mut [u8]) -> i32 {
        self.read_chunks(5, "emoji", skip, buf)
    }

    pub fn file_delete(&self, name: &str) -> i32 {
        self.file_rec(4, name, &[], 0).0
    }
}

/// WIDGET record for `lv_submit` (op 0x14, handle 0): title NUL-padded to 24 bytes, then the value NUL-padded to 40.
#[doc(hidden)]
pub fn widget_record(title: &str, value: &str) -> [u8; WIDGET_BATCH] {
    let mut out = [0u8; WIDGET_BATCH];
    out[..4].copy_from_slice(&[0x14, 64, 0, 0]);
    put(&mut out[4..28], title);
    put(&mut out[28..], value);
    out
}

static API: AtomicPtr<Api> = AtomicPtr::new(core::ptr::null_mut());

pub fn api() -> Option<&'static Api> {
    unsafe { API.load(Ordering::Relaxed).as_ref() }
}

#[doc(hidden)]
/// # Safety
/// Call at app entry with the trusted `api` table for this app. If the table
/// supports the memory service, a successful TAKE must return a live,
/// initialized, exclusive block valid until release or app unload.
pub unsafe fn __start(api: &'static Api, main: fn(&'static Api) -> i32) -> i32 {
    // the volatile read keeps WP2_ABI_MINOR in the linked image for the packager
    if api.abi != ABI || api.abi_minor < unsafe { core::ptr::read_volatile(&WP2_ABI_MINOR) } {
        return -2;
    }
    API.store(api as *const Api as *mut Api, Ordering::Relaxed);
    main(api)
}

#[cfg(not(wp2_sim))]
#[macro_export]
macro_rules! entry {
    ($main:path) => {
        #[unsafe(no_mangle)]
        #[unsafe(link_section = ".entry")]
        pub unsafe extern "C" fn _start(api: &'static $crate::Api) -> i32 {
            // SAFETY: the loader supplies the API table for this app.
            unsafe { $crate::__start(api, $main) }
        }
    };
}

#[cfg(wp2_sim)]
#[macro_export]
macro_rules! entry {
    ($main:path) => {
        unsafe extern "C" fn _start(api: &'static $crate::Api) -> i32 {
            // SAFETY: the simulator supplies the API table for this app.
            unsafe { $crate::__start(api, $main) }
        }
        #[unsafe(export_name = "main")]
        extern "C" fn __wp2_sim_main() -> i32 {
            // SAFETY: _start accepts the simulator's API table.
            unsafe { $crate::__sim_run(_start) }
        }
    };
}

// `scripts/sim` builds apps for the host with `--cfg wp2_sim` (docs/app-guide.md). Keep it below the code with
// panics: their line numbers are in the watch build.
#[cfg(wp2_sim)]
extern crate std;

/// Runs the app in the host simulator (`sim/`, linked by `scripts/sim`).
///
/// # Safety
/// `start` must accept the simulator's API table on the app thread.
#[cfg(wp2_sim)]
#[doc(hidden)]
pub unsafe fn __sim_run(start: unsafe extern "C" fn(&'static Api) -> i32) -> i32 {
    #[link(name = "wp2_sim")]
    unsafe extern "C" {
        fn wp2_sim_run(start: unsafe extern "C" fn(&'static Api) -> i32) -> i32;
    }
    // like the panic handler below: motor off, exit(-1)
    std::panic::set_hook(std::boxed::Box::new(|info| {
        std::eprintln!("{info}");
        if let Some(api) = api() {
            api.vibrate(0, 0);
            (api.exit)(-1)
        }
    }));
    unsafe { wp2_sim_run(start) }
}

/// The app's menu icon, in front of the code (docs/app-icons.md). `scripts/build-app` renders the crate's
/// `icon.svg` and passes the descriptor in `WP2_ICON`.
#[cfg(not(wp2_sim))]
#[macro_export]
macro_rules! app_icon {
    () => {
        // `static mut`: an app may use the pixels as RAM once it runs (the menu shows its own copy; examples/atlas ram.rs)
        #[used]
        #[unsafe(link_section = ".wp2info")]
        pub(crate) static mut WP2_ICON: [u8; include_bytes!(env!("WP2_ICON")).len()] = *include_bytes!(env!("WP2_ICON"));

        /// The icon file (cmf_wp2_ui::logo reads it): read it before using its memory as RAM.
        #[allow(dead_code)]
        pub(crate) fn app_icon_bytes() -> &'static [u8] {
            unsafe { &*core::ptr::addr_of!(WP2_ICON) }
        }

        /// The icon's memory, to write (cmf_wp2_ui::logo::load_in_place keeps the small icon there).
        #[allow(dead_code)]
        pub(crate) fn app_icon_ram() -> &'static mut [u8] {
            unsafe { &mut *core::ptr::addr_of_mut!(WP2_ICON) }
        }
    };
}

#[cfg(wp2_sim)]
#[macro_export]
macro_rules! app_icon {
    () => {
        /// The simulator: the icon as `scripts/build-app` built it for the watch, if it is there.
        #[allow(dead_code)]
        pub(crate) fn app_icon_bytes() -> &'static [u8] {
            app_icon_ram()
        }

        /// Read once, as the watch's one image: what the app writes there it reads back.
        #[allow(dead_code)]
        pub(crate) fn app_icon_ram() -> &'static mut [u8] {
            static ICON: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
            let &(at, len) = ICON.get_or_init(|| {
                let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/icons/", env!("CARGO_PKG_NAME"), ".wp2icon");
                let b = std::boxed::Box::leak(std::fs::read(p).unwrap_or_default().into_boxed_slice());
                (b.as_mut_ptr() as usize, b.len())
            });
            unsafe { core::slice::from_raw_parts_mut(at as *mut u8, len) }
        }
    };
}

/// The app's bitmap assets: includes `src/bitmaps.gen.rs`, generated from `bitmaps/*.png` next to `Cargo.toml`
/// (`scripts/build-app` and `scripts/sim` regenerate it). The file declares `pub mod bitmaps` with one
/// [`Bitmap`] per PNG, named after the file (kebab-case becomes snake_case): `logo.png` is `bitmaps::LOGO`.
/// Call it at module level, next to `entry!`:
///
/// ```ignore
/// cmf_wp2_app::bitmaps!();
/// use bitmaps::LOGO;
/// ```
#[macro_export]
macro_rules! bitmaps {
    () => {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/bitmaps.gen.rs"));
    };
}

/// `app_features!` flag: the app has a widget for the cards left of the watch face (`Api::widget`); the Apps menu
/// offers "Add widget" on a long press.
pub const WIDGET: u8 = 1;
/// `app_features!` flag: the app can run as its own page next to the watch face (`Api::on_page`); the Apps menu
/// offers "Add page".
pub const PAGE: u8 = 2;
/// `app_features!` flag: the app can run as the watch face itself, as a page in its place (`Api::on_page`
/// is `true` there); the Apps menu offers "Set as face".
pub const FACE: u8 = 4;
/// `app_features!` flag, with [`WIDGET`]: the widget is a card of its own, the full size, on a watch that has one
/// (the Watch 3 Pro from stub 35: 374 px, where a `code` record is a round card); elsewhere the wide tile.
pub const WIDGET_FULL: u8 = 8;

/// `app_features!` model: the app runs on the CMF Watch Pro 2.
pub const MODEL_WP2: u8 = 1;
/// `app_features!` model: the app runs on the CMF Watch 3 Pro.
pub const MODEL_WP3: u8 = 2;

/// What a loader answers for a call this watch model does not implement (yet): ENOTSUP. The Watch 3 Pro loader
/// answers it for the music tile, audio, mic, FILE and memory arenas, the Watch Pro 2 one for the gyroscope (docs/abi-1.4.md,
/// "Watch models"). Check for it and leave the feature out of the screen.
pub const E_UNSUPPORTED: i32 = -95;

/// Declares what the app offers beyond its menu row: `app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);`
/// (docs/app-guide.md, "Widget" and "Page"). Placed after the icon. A second argument limits the watch models
/// (`app_features!(0, cmf_wp2_app::MODEL_WP3);`): only for an app that is useless without a model's own calls.
/// Without it the app runs on every model; `wp2apps install` and the loader refuse it on another one.
#[cfg(not(wp2_sim))]
#[macro_export]
macro_rules! app_features {
    ($flags:expr) => {
        $crate::app_features!($flags, 0);
    };
    ($flags:expr, $models:expr) => {
        #[used]
        #[unsafe(link_section = ".wp2info.features")]
        static WP2_FEATURES: [u8; 8] = [b'W', b'P', b'2', b'F', $flags, $models, 0, 0];
    };
}

#[cfg(wp2_sim)]
#[macro_export]
macro_rules! app_features {
    ($flags:expr $(, $models:expr)?) => {};
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    if let Some(api) = api() {
        api.vibrate(0, 0);
        (api.exit)(-1)
    }
    loop {}
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;

    #[test]
    fn widget_record_truncates_at_char_boundary() {
        let r = widget_record("Пульс и ещё длинный заголовок", "72 bpm");
        assert_eq!(&r[..4], &[0x14, 64, 0, 0]);
        let title = &r[4..28];
        let end = title.iter().position(|&b| b == 0).unwrap();
        assert!(end <= 23 && core::str::from_utf8(&title[..end]).is_ok());
        assert_eq!(&r[28..35], b"72 bpm\0");
        assert_eq!(widget_record("", &"x".repeat(80))[28 + 39], 0, "value keeps its NUL");
    }

    #[test]
    fn columns_record_golden() {
        // tests/test_install.py COLUMNS: wp2apps.install.columns_record gives the same bytes
        let c = |caption, icon, value| Column { caption, icon, value };
        let (r, n) = columns_record(&[c("Now", Some(0), "-3°"), c("23:00", Some(1), "4°"), c("00:00", None, "--")]).unwrap();
        let hex: std::string::String = r[..n].iter().map(|b| std::format!("{b:02x}")).collect();
        assert_eq!(hex, "ff01034e6f7700000000000000002d33c2b000000000000032333a303000000000000134c2b00000000000000030303a30300000000000ff2d2d0000000000000000");
        assert!(columns_record(&[]).is_none());
        assert!(columns_record(&[c("a", None, "b"); 5]).is_none());
        assert!(columns_record(&[c("a", Some(16), "b")]).is_none());
        let (r, n) = columns_record(&[c("ééééé", Some(15), "x")]).unwrap();
        assert_eq!((n, &r[3..13]), (24, "éééé\0\0".as_bytes()));
    }

    extern "C" fn rect(_: i16, _: i16, _: u16, _: u16, _: u16) {}
    extern "C" fn text(_: i16, _: i16, _: *const u8, _: usize, _: u16) {}
    extern "C" fn present() {}
    extern "C" fn next(_: *mut Event, _: u32) -> bool {
        false
    }
    extern "C" fn motor(_: u16, _: u16) -> i32 {
        0
    }
    extern "C" fn millis() -> u32 {
        0
    }
    extern "C" fn exit(_: i32) -> ! {
        panic!("exit")
    }
    extern "C" fn bytes(_: *const u8, _: usize) -> i32 {
        0
    }
    extern "C" fn bytes_mut(_: *mut u8, _: usize) -> i32 {
        0
    }
    extern "C" fn time(_: *mut Time) -> i32 {
        0
    }
    extern "C" fn battery() -> i32 {
        0x1_40
    }
    extern "C" fn screen(_: bool) -> i32 {
        0
    }
    extern "C" fn flag(_: bool) {}

    pub(crate) fn table(abi: u16, abi_minor: u16) -> &'static mut Api {
        Box::leak(Box::new(Api {
            abi, abi_minor, width: 466, height: 466, fill_rect: rect, draw_text: text, present,
            next_event: next, motor, millis, exit, send_msg: bytes, recv_msg: bytes_mut, load_data: bytes_mut,
            save_data: bytes, get_time: time, get_battery: battery, screen_on: screen, lv_submit: bytes, own_back: flag,
        }))
    }

    fn app(_: &'static Api) -> i32 {
        7
    }

    #[test]
    fn starts_and_probes_display_on_compatible_abi() {
        assert_eq!(unsafe { __start(table(ABI, ABI_MINOR + 1), app) }, 7);
        display_probes_the_loader_even_with_abi_1_3();
    }

    #[test]
    fn rejects_other_major() {
        assert_eq!(unsafe { __start(table(ABI + 1, ABI_MINOR), app) }, -2);
    }

    #[test]
    fn rejects_older_minor() {
        assert_eq!(unsafe { __start(table(ABI, ABI_MINOR - 1), app) }, -2);
    }

    fn display_probes_the_loader_even_with_abi_1_3() {
        static PROBES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
        extern "C" fn no_display(buf: *const u8, len: usize) -> i32 {
            let record = unsafe { core::slice::from_raw_parts(buf, len) };
            if record == [0x1c, 8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0] {
                PROBES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                -22
            } else {
                -5
            }
        }

        assert!(matches!(table(ABI, 1).display(), Err(DisplayError::Unsupported)));
        assert!(matches!(table(ABI, 3).display(), Err(DisplayError::Unsupported)));
        let api = table(ABI, 3);
        api.lv_submit = no_display;
        let result = unsafe {
            __start(api, |api| {
                // A failed probe must release the SDK's exclusive handle.
                for _ in 0..2 {
                    assert!(matches!(api.display(), Err(DisplayError::Unsupported)));
                }
                0
            })
        };
        assert_eq!(result, 0);
        // both calls reached the loader: an early Unsupported would pass the asserts above without probing
        assert_eq!(PROBES.load(core::sync::atomic::Ordering::Relaxed), 2);
    }

    extern "C" fn sensor(buf: *const u8, len: usize) -> i32 {
        let r = unsafe { core::slice::from_raw_parts(buf, len) };
        r[5] as i32 + 10
    }

    #[test]
    fn heart_rate_records() {
        let api = table(ABI, ABI_MINOR);
        api.lv_submit = sensor;
        assert_eq!((api.heart_rate(true), api.heart_rate(false)), (11, 10));
        api.abi_minor = 1;
        assert_eq!(api.heart_rate(true), -22);
    }

    #[test]
    fn motion_records() {
        let api = table(ABI, ABI_MINOR);
        api.lv_submit = sensor;
        assert_eq!((api.accelerometer(true), api.accelerometer(false), api.gyroscope(true)), (11, 10, 11));
        api.lv_submit = refuse;
        assert_eq!(api.motion(), None, "older loader");
        api.abi_minor = 1;
        assert_eq!((api.accelerometer(true), api.gyroscope(true), api.motion()), (-22, -22, None));
    }

    extern "C" fn echo(buf: *const u8, len: usize) -> i32 {
        let r = unsafe { core::slice::from_raw_parts(buf, len) };
        r.iter().enumerate().map(|(i, &b)| (i as i32 + 1) * b as i32).sum()
    }

    #[test]
    fn media_records() {
        let mut api = table(ABI, ABI_MINOR);
        api.lv_submit = echo;
        // [0x16, 1, 0, 0, 4]
        assert_eq!(api.media_key(MEDIA_NEXT), 0x16 + 2 + 5 * 4);
        assert_eq!(api.media_key(MEDIA_VOLUME_DOWN), 0x16 + 2 + 5 * 6);
        // [0x17, 5, 0, 0, 1, 3, 0, 0x34, 0x12]
        assert_eq!(api.media_bind(Some(lv::Obj(3)), Some(lv::Obj(0x1234))), 0x17 + 10 + 5 + 6 * 3 + 8 * 0x34 + 9 * 0x12);
        assert_eq!(api.media_unbind(), 0x17 + 10);
        api.abi_minor = 1;
        assert_eq!(api.media_key(MEDIA_PLAY), -22);
    }

    #[test]
    fn battery_bits() {
        let b = table(ABI, ABI_MINOR).battery().unwrap();
        assert_eq!((b.percent, b.charging, b.full, b.charger), (0x40, true, false, false));
    }

    static RECTS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    static CAP_LEN: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    static mut CAP: [u8; 16] = [0; 16];

    extern "C" fn count_rect(_: i16, _: i16, _: u16, _: u16, _: u16) {
        RECTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    extern "C" fn refuse(_: *const u8, _: usize) -> i32 {
        -22
    }
    extern "C" fn capture(buf: *const u8, len: usize) -> i32 {
        let r = unsafe { core::slice::from_raw_parts(buf, len) };
        let out = unsafe { &mut *core::ptr::addr_of_mut!(CAP) };
        out.fill(0);
        out[..r.len()].copy_from_slice(r);
        CAP_LEN.store(r.len(), core::sync::atomic::Ordering::Relaxed);
        0
    }

    #[test]
    fn pixels_records_then_falls_back_to_rects() {
        use core::sync::atomic::Ordering;
        let px = [7u16, 7, 9, 9, 1, 2, 3, 4];
        let mut api = table(ABI, ABI_MINOR);
        api.fill_rect = count_rect;
        api.lv_submit = capture;

        let mut want = std::vec![0x1B, 12, 0, 0];
        want.extend_from_slice(&(px.as_ptr() as u32).to_le_bytes());
        want.extend_from_slice(&(-1i16).to_le_bytes());
        want.extend_from_slice(&2i16.to_le_bytes());
        want.extend_from_slice(&4u16.to_le_bytes());
        want.extend_from_slice(&2u16.to_le_bytes());
        RECTS.store(0, Ordering::Relaxed);
        assert_eq!(api.pixels(&px, -1, 2, 4, 2), 0);
        assert_eq!(CAP_LEN.load(Ordering::Relaxed), want.len(), "BLIT record");
        assert_eq!(unsafe { &CAP[..want.len()] }, &want[..]);
        assert_eq!(RECTS.load(Ordering::Relaxed), 0, "the fast path draws no rects");

        // an old loader refuses the record: the same picture, one rect per equal-neighbour span
        api.lv_submit = refuse;
        RECTS.store(0, Ordering::Relaxed);
        assert_eq!(api.pixels(&px, -1, 2, 4, 2), 0);
        assert_eq!(RECTS.load(Ordering::Relaxed), 6, "row 0 has 2 spans, row 1 has 4");

        assert_eq!(api.pixels(&px[..3], 0, 0, 4, 2), -1, "short pixels");
        assert_eq!(api.pixels(&px, 0, 0, 0, 2), -1, "zero width");
        assert_eq!(api.pixels(&px, 0, 0, 467, 1), -1, "wider than the screen");

        api.abi_minor = 1; // no lv_submit in the table: straight to the fallback
        RECTS.store(0, Ordering::Relaxed);
        assert_eq!(api.pixels(&px, 0, 0, 4, 2), 0);
        assert_eq!(RECTS.load(Ordering::Relaxed), 6);
    }
}
