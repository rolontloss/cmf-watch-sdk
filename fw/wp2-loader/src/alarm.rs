//! Alarms and notifications for apps (docs/abi-1.4.md, "Alarms"). The stub keeps the times and lights the screen
//! (fw/wp2-stub/src/alarm.rs); here the app sets one and gets its ALARM event.

use crate::app;
use crate::plat::stock::*;
use crate::plat::stub_ram;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use wp2_core::events::{Event, ALARM};
use wp2_core::layout::SLOTS_24;
use wp2_core::lvcmd::{self, NOTE_MAX, NOTE_TITLE};

const E_NOTSUP: i32 = -95;
/// between two notifications of the app: each one is a popup over everything
const NOTIFY_EVERY_MS: u32 = 5000;
static NOTIFIED_AT: AtomicU32 = AtomicU32::new(0);

/// An alarm over another app buzzes on under its notification until that is closed: the popup's own single buzz does
/// not wake anybody. RING_MS, ROUNDS times, AGAIN_MS apart: the stub's timer brings the slot back and lights the screen. OVER = millis() | 1 at the popup, 0 = none.
static OVER: AtomicU32 = AtomicU32::new(0);
static RINGING: AtomicBool = AtomicBool::new(false);
/// how often each slot's alarm buzzed over another app; set() starts anew
static RANG: [AtomicU8; SLOTS_24 as usize] = [const { AtomicU8::new(0) }; SLOTS_24 as usize];
const ROUNDS: u8 = 3;
const AGAIN_MS: u32 = 300_000;
const RING_MS: u16 = 60_000;
const RING_UNSEEN_MS: u16 = 10_000;
/// the popup is up by then, and its own buzz began
const RING_AFTER_MS: u32 = 800;

/// Slots started for their alarm: an app that ends before it gets the event is not started over and over.
static STARTED: AtomicU32 = AtomicU32::new(0);

/// App thread: an ALARM or NOTIFY record.
pub fn request(buf: &[u8]) -> Option<i32> {
    if let Some(ms) = lvcmd::alarm(buf) {
        return Some(if ms > wp2_core::alarm::DELAY_MAX { -1 } else { set(stub_ram().running_slot, ms) });
    }
    if buf.first() != Some(&0x24) {
        return None;
    }
    let mut note = [0; NOTE_MAX];
    let Some(n) = lvcmd::notify(buf, now(), &mut note) else { return Some(-22) };
    let (at, ms) = (NOTIFIED_AT.load(Ordering::Relaxed), app::millis() | 1);
    if at != 0 && ms.wrapping_sub(at) < NOTIFY_EVERY_MS {
        return Some(-11);
    }
    NOTIFIED_AT.store(ms, Ordering::Relaxed);
    show(&note[..n]);
    Some(0)
}

/// App thread: the running app has its ALARM (a stub before 45 keeps no file).
pub fn taken() {
    let ram = stub_ram();
    if ram.version() >= 45 {
        set(ram.running_slot, wp2_core::alarm::TAKEN);
    }
}

pub fn set(slot: u8, ms: u32) -> i32 {
    let ram = stub_ram();
    if ram.version() < 28 || ram.alarm == 0 {
        return E_NOTSUP;
    }
    if let Some(n) = RANG.get(usize::from(slot)) {
        n.store(0, Ordering::Relaxed);
    }
    let f: extern "C" fn(u8, u32) = unsafe { core::mem::transmute(ram.alarm as usize) };
    f(slot, ms);
    0
}

fn now() -> u32 {
    stock!(MESSAGE_TIME, fn() -> u32)()
}

// any thread: the stock puts the popup up on its UI thread, buzzes (not under do-not-disturb) and lists the message
fn show(note: &[u8]) {
    stock!(MESSAGE_STORE, fn(*const u8, u32))(note.as_ptr(), note.len() as u32);
    stock!(MSGBOX_POPUP, fn(u32, u32) -> i32)(MESSAGE_BOX, 0);
    stock!(MESSAGE_EVENT, fn(u32, u32, u32))(0x16, 0, 0);
}

fn ring_over() {
    use wp2_core::stock::{MOTOR_OURS, MOTOR_PATTERNS, MOTOR_STOP, PROP_MOTOR};
    let at = OVER.load(Ordering::Relaxed);
    if at == 0 {
        return;
    }
    let motor = |v: u32| stock!(UX2SYS_SET_LEN, fn(u32, *const u32, u32) -> i32)(PROP_MOTOR, &v, 4);
    let covered = app::overlay();
    if !RINGING.load(Ordering::Relaxed) {
        if app::millis().wrapping_sub(at) < if covered { RING_AFTER_MS } else { 4 * RING_AFTER_MS } {
            return;
        }
        motor(MOTOR_STOP);
        let ours = (MOTOR_PATTERNS + 12 * MOTOR_OURS) as *mut [u16; 6];
        unsafe { ours.write_volatile([500, 500, 5, 500, if covered { RING_MS } else { RING_UNSEEN_MS }, 0]) };
        motor(MOTOR_OURS);
        RINGING.store(true, Ordering::Relaxed);
    } else if !covered {
        motor(MOTOR_STOP);
    }
    if !covered {
        OVER.store(0, Ordering::Relaxed);
        // The stock closes the popup itself after 71 s: only one that goes while it buzzes was closed by the user, or
        // kept away by do-not-disturb. ponytail: a hand in the 10 s between means one buzz more
        if app::millis().wrapping_sub(at) < u32::from(RING_MS) {
            // every one the user was told of; a due alarm has no time but that of its next buzz
            let ram = stub_ram();
            let told = ram.alarm_due.load(Ordering::Acquire) & ram.alarm_told.load(Ordering::Acquire);
            for (_, at) in ram.alarms.iter_mut().enumerate().filter(|(slot, _)| told & 1 << slot != 0) {
                *at = 0;
            }
        }
    }
}

/// The popup of `slot` is up. The stub's light is on for 5 s, and its timer looks at all times when that ends.
fn over(slot: u8) {
    let i = usize::from(slot);
    if RANG[i].fetch_add(1, Ordering::Relaxed) + 1 < ROUNDS {
        stub_ram().alarms[i] = (stock!(CLOCK_MS, fn() -> u64)() as u32).wrapping_add(AGAIN_MS) | 1;
    }
    RINGING.store(false, Ordering::Relaxed);
    OVER.store(app::millis() | 1, Ordering::Relaxed);
}

/// UI tick. The running app's alarm goes to it as an event (x = 1: the user was told already, over another app);
/// another app's is told in a notification, the running app stays; with no app running, the slot to start.
pub fn tick(name: impl Fn(u8) -> Option<([u8; 24], u8)>) -> Option<u8> {
    let ram = stub_ram();
    if ram.version() < 28 {
        return None;
    }
    let due = ram.alarm_due.load(Ordering::Acquire);
    let new = due & !ram.alarm_told.load(Ordering::Acquire);
    if new == 0 {
        ring_over(); // else the popup that went with the dark screen looks closed, just before it comes again
    }
    if due == 0 {
        return None;
    }
    let slot = ram.running_slot;
    if app::running() && due & (1 << slot) != 0 {
        // a paused app's queue is cleared: it gets the event when it is back
        let told = (ram.alarm_told.load(Ordering::Acquire) >> slot & 1) as i16;
        if !app::event_paused() && app::QUEUE.push(Event { kind: ALARM, x: told, ..Event::default() }) {
            ram.alarm_due.fetch_and(!(1 << slot), Ordering::AcqRel);
            STARTED.fetch_and(!(1 << slot), Ordering::Relaxed);
        }
        return None;
    }
    if !app::running() {
        // told or not: the app that was in the way is gone, and only its own app can set the next alarm
        let next = due & !STARTED.load(Ordering::Relaxed);
        STARTED.fetch_or(next & next.wrapping_neg(), Ordering::Relaxed);
        return (next != 0).then(|| next.trailing_zeros() as u8);
    }
    if new == 0 {
        return None;
    }
    let slot = new.trailing_zeros() as u8;
    ram.alarm_told.fetch_or(1 << slot, Ordering::AcqRel);
    if let Some((name, len)) = name(slot) {
        let mut rec = [0u8; 5 + 24 + 5];
        let n = usize::from(len).min(name.len()).min(NOTE_TITLE);
        rec[..5].copy_from_slice(&[0x24, (1 + n + 5) as u8, 0, 0, n as u8]);
        rec[5..5 + n].copy_from_slice(&name[..n]);
        rec[5 + n..10 + n].copy_from_slice(b"Alarm");
        let mut note = [0; NOTE_MAX];
        if let Some(n) = lvcmd::notify(&rec[..10 + n], now(), &mut note) {
            show(&note[..n]);
            over(slot);
        }
    }
    None
}
