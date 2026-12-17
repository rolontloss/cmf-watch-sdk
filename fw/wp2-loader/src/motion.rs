// Motion for apps (docs/abi-1.4.md, "Motion"). The accelerometer always runs (the stock counts steps and watches for a
// raised wrist), so the loader only reads its batches. The Watch 3 Pro's gyroscope is off until someone asks: the
// heart rate's pattern (hr.rs), ux2sys 0x6E to 1 while an app in the foreground wants it and back to 0 after. The stock
// keeps one flag and no request count, so a gyroscope its wrist gestures run is only read. The app thread reads the
// batches and hands out MOTION events.
use crate::app::millis;
use crate::plat::stock::{GYRO_ON, GYRO_WRIST, MOTION_DESC, MOTION_ZERO, PROP_GYRO, UX2SYS_SET};
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use wp2_core::events::Event;
use wp2_core::motion::{self, Hold, DESC_LEN, LEN, SAMPLES, SENSOR_GYRO};

const E_PERM: i32 = -1;
const E_AGAIN: i32 = -11;
const E_NODEV: i32 = -19;

static ACCEL: AtomicBool = AtomicBool::new(false);
static GYRO: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);
// stock time of the last batch handed out as an event
static SEEN: AtomicU32 = AtomicU32::new(0);
// when the gyroscope last switched: the sensor changes its ranges, and the batch around it reads as a jolt
static SWITCHED: AtomicU32 = AtomicU32::new(0);
const SETTLE_MS: u32 = 500;
static mut HOLD: Hold = Hold::new();

fn byte(addr: u32) -> u8 {
    unsafe { (addr as *const u8).read_volatile() }
}

fn copy(addr: u32, out: &mut [u8]) {
    for (i, b) in out.iter_mut().enumerate() {
        *b = byte(addr + i as u32);
    }
}

// app thread (lv_submit)
pub fn request(sensor: u8, on: bool) -> i32 {
    if sensor != SENSOR_GYRO {
        ACCEL.store(on, Ordering::Release);
    } else if PROP_GYRO == 0 {
        return E_NODEV;
    } else {
        GYRO.store(on, Ordering::Release);
    }
    0
}

fn ready() -> bool {
    ON.load(Ordering::Acquire) && (PROP_GYRO == 0 || millis().wrapping_sub(SWITCHED.load(Ordering::Acquire)) >= SETTLE_MS)
}

fn gyro_on() -> bool {
    GYRO_ON != 0 && byte(GYRO_ON) != 0
}

// UI thread
pub fn tick(running: bool, paused: bool) {
    let front = running && !paused;
    let gyro = GYRO.load(Ordering::Acquire);
    let want = front && (gyro || ACCEL.load(Ordering::Acquire));
    if PROP_GYRO != 0 {
        switch(front && gyro);
    }
    ON.store(want, Ordering::Release);
}

fn switch(want: bool) {
    let s = unsafe { (*addr_of_mut!(HOLD)).tick(millis(), want, gyro_on()) };
    // the wrist gestures switched on while an app held it found it running: it is theirs now
    if s.start || (s.stop && byte(GYRO_WRIST) == 0) {
        let on = u32::from(s.start);
        SWITCHED.store(millis(), Ordering::Release);
        stock!(UX2SYS_SET, fn(u32, *const u32) -> i32)(PROP_GYRO, &on);
    }
}

// The driver fills the ring's other half while this one is read (0.2 s); a descriptor that changed meanwhile is read
// again.
fn read() -> Option<[u8; LEN]> {
    for _ in 0..3 {
        let mut a = [0u8; DESC_LEN];
        copy(MOTION_DESC, &mut a);
        let d = motion::desc(&a)?;
        let mut raw = [0u8; SAMPLES * 12];
        copy(d.ptr, &mut raw[..d.size * d.count]);
        let mut zero = [0i16; 6];
        if MOTION_ZERO != 0 {
            for (i, z) in zero.iter_mut().enumerate() {
                *z = unsafe { ((MOTION_ZERO as usize + 2 * i) as *const i16).read_volatile() };
            }
        }
        let mut b = [0u8; DESC_LEN];
        copy(MOTION_DESC, &mut b);
        if a == b {
            return Some(motion::payload(&d, &raw[..d.size * d.count], &zero, gyro_on()));
        }
    }
    None
}

// app thread (lv_submit, MOTION record in the app block): overwrites the payload with the latest batch
pub fn batch(out: *mut u8) -> i32 {
    if !ON.load(Ordering::Acquire) {
        return E_PERM;
    }
    let Some(p) = ready().then(read).flatten() else { return E_AGAIN };
    unsafe { core::ptr::copy_nonoverlapping(p.as_ptr(), out, LEN) };
    0
}

// app thread (next_event): one MOTION event per stock batch, lit or dark
pub fn due() -> Option<Event> {
    if !ready() {
        return None;
    }
    let ms = unsafe { ((MOTION_DESC + 0x10) as *const u32).read_volatile() };
    if ms == SEEN.load(Ordering::Relaxed) {
        return None;
    }
    let p = read()?;
    SEEN.store(u32::from_le_bytes([p[0], p[1], p[2], p[3]]), Ordering::Relaxed);
    Some(motion::event(&p))
}

// UI thread, app thread aborted
pub fn stop() {
    ACCEL.store(false, Ordering::Release);
    GYRO.store(false, Ordering::Release);
    tick(false, false);
}
