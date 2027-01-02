//! Alarms for apps (stub 28, docs/abi-1.4.md "Alarms"): one per slot, in RAM and, for a reboot, in FILE. The loader
//! sets one through `StubRam.alarm`, the stub keeps it: the loader block and the app are gone when it is due. One entry in the stock's
//! period_task table (docs/recon.md, "Period tasks") sets the hardware alarm that wakes the watch from deep sleep, as
//! the stock alarm clock's does. Due: the screen goes on for LIGHT_MS and the slot's bit in `alarm_due` is set; the
//! loader hands the app an ALARM event (fw/wp2-loader/src/alarm.rs). An app that does not run is opened first.

use core::ffi::c_void;
use core::mem::transmute;
use core::sync::atomic::Ordering;
use wp2_core::alarm::{due, next_ms, restore, TAKEN};
use wp2_core::fs::{self, File};
use wp2_core::layout::{stub_ram, SLOTS_24, VIEW_ID};
use wp2_core::stock::{CLOCK_MS, UTC_NOW, WAKE_LOCK, WAKE_UNLOCK};

const OPEN_VIEW: usize = 0x1018_98BD;
const REGISTER: usize = 0x101B_9F09;
const LIGHT_ID: u32 = 0xF3; // ids 0xF0..0xF2 are the loader's
const LIGHT_MS: u32 = 5000;
const NONE: u8 = 0xFF;
/// stub 45: when each slot's alarm is due, u32 UTC seconds, 0 = none
const FILE: &[u8] = b"/NAND:/wp2apps/alarm.cfg\0";
type Kept = [u8; 4 * SLOTS_24 as usize];
/// a slot whose app was busy elsewhere: its alarm comes again this long after the loader's view went away
const AGAIN_MS: u32 = 1500;

#[repr(C)]
struct Ops {
    process: extern "C" fn(u32, u32, *mut c_void),
    check: extern "C" fn(u32, u32, *mut c_void) -> bool,
    timeout: extern "C" fn(u32, u32, *mut c_void) -> i32,
}

static OPS: Ops = Ops { process, check, timeout };

/// `StubRam.alarm`, any thread with the stack for a file: the slot's alarm in `delay_ms`, 0 = none.
/// TAKEN: its app has the last one's ALARM, so a reboot must not bring that back.
pub extern "C" fn wp2_alarm(slot: u8, delay_ms: u32) {
    if slot >= crate::SLOTS {
        return;
    }
    let ram = stub_ram();
    let set = delay_ms != 0 && delay_ms != TAKEN;
    if delay_ms != TAKEN {
        let bit = !(1 << slot);
        ram.alarm_due.fetch_and(bit, Ordering::AcqRel);
        ram.alarm_told.fetch_and(bit, Ordering::AcqRel);
        ram.alarm_again &= bit;
        ram.alarms[usize::from(slot)] = if set { clock().wrapping_add(delay_ms) | 1 } else { 0 };
        arm();
    } else if ram.alarms[usize::from(slot)] != 0 {
        return; // the app has set the next one already
    }
    let mut kept = read_kept();
    let old = kept;
    let at = if set { utc().saturating_add(delay_ms.div_ceil(1000)) } else { 0 };
    put(&mut kept, slot, at);
    if kept != old {
        write_kept(&kept);
    }
}

/// Once per boot, UI thread, after the mounts: the alarms from before it. One that was missed rings now, and once
/// only: it leaves the file first, so an app that takes the watch down with it does not do it at every boot.
pub fn boot() {
    let mut kept = read_kept();
    let (old, now, ram) = (kept, utc(), stub_ram());
    let mut any = false;
    for slot in 0..crate::SLOTS {
        let i = 4 * usize::from(slot);
        let at = u32::from_le_bytes([kept[i], kept[i + 1], kept[i + 2], kept[i + 3]]);
        let Some((ms, missed)) = restore(at, now) else { continue };
        if missed {
            put(&mut kept, slot, 0);
        }
        ram.alarms[usize::from(slot)] = clock().wrapping_add(ms) | 1;
        any = true;
    }
    if kept != old {
        write_kept(&kept);
    }
    if any {
        arm();
    }
}

/// The loader's view went away (view.rs): an app whose alarm came while another one ran is opened now.
/// Once per alarm: an app that ends before it takes its ALARM would be opened for ever.
pub fn view_gone() {
    let ram = stub_ram();
    let due = ram.alarm_due.load(Ordering::Acquire) & !ram.alarm_again;
    if due == 0 {
        return;
    }
    ram.alarm_again |= due;
    for slot in (0..crate::SLOTS).filter(|s| due & 1 << s != 0) {
        // a due one has no time of its own, at most the loader's next buzz over the app that is gone
        ram.alarms[usize::from(slot)] = clock().wrapping_add(AGAIN_MS) | 1;
    }
    arm();
}

fn put(kept: &mut Kept, slot: u8, at: u32) {
    let i = 4 * usize::from(slot);
    kept[i..i + 4].copy_from_slice(&at.to_le_bytes());
}

fn read_kept() -> Kept {
    let mut f: File = [0; 0x2C];
    let mut kept: Kept = [0; 4 * SLOTS_24 as usize];
    if fs::open(&mut f, FILE, fs::READ) >= 0 {
        if !fs::read_exact(&mut f, &mut kept) {
            kept.fill(0);
        }
        fs::close(&mut f);
    }
    kept
}

fn write_kept(kept: &Kept) {
    let mut f: File = [0; 0x2C];
    if fs::open(&mut f, FILE, fs::WRITE | fs::CREATE) >= 0 {
        fs::write(&mut f, kept);
        fs::close(&mut f);
    }
}

fn utc() -> u32 {
    let now: extern "C" fn() -> u32 = unsafe { transmute(UTC_NOW as usize) };
    now()
}

// the stock finds the entry by its process fn and starts it anew, which also plans the next wake
fn arm() {
    let register: extern "C" fn(*const Ops, u32, u32) -> i32 = unsafe { transmute(REGISTER) };
    register(&OPS, 0, 0);
}

/// ms of the stock's 8 Hz clock
pub fn clock() -> u32 {
    let ms: extern "C" fn() -> u64 = unsafe { transmute(CLOCK_MS as usize) };
    ms() as u32
}

extern "C" fn check(now: u32, _: u32, _: *mut c_void) -> bool {
    let ram = stub_ram();
    due(ram.alarm_light, now) || ram.alarms.iter().any(|&at| due(at, now))
}

extern "C" fn timeout(now: u32, _: u32, _: *mut c_void) -> i32 {
    let ram = stub_ram();
    next_ms(ram.alarms.iter().copied().chain([ram.alarm_light]), now)
}

// the stock's work queue, not the UI thread: no file I/O here
extern "C" fn process(now: u32, _: u32, _: *mut c_void) {
    let ram = stub_ram();
    if due(ram.alarm_light, now) {
        ram.alarm_light = 0;
        lock(WAKE_UNLOCK);
    }
    for slot in 0..crate::SLOTS {
        let at = &mut ram.alarms[usize::from(slot)];
        if due(*at, now) {
            *at = 0;
            ring(slot, now);
        }
    }
}

fn ring(slot: u8, now: u32) {
    let ram = stub_ram();
    if ram.loader_state == 1 && ram.running_slot != slot && ram.running_slot != NONE {
        // still due: nobody closed its notification over another app, so it is told once more (loader 7)
        ram.alarm_told.fetch_and(!(1 << slot), Ordering::AcqRel);
    }
    ram.alarm_due.fetch_or(1 << slot, Ordering::AcqRel);
    if ram.alarm_light == 0 {
        lock(WAKE_LOCK);
    }
    ram.alarm_light = now.wrapping_add(LIGHT_MS) | 1;
    // the loader's tick takes it from here: its menu or an app is open, or the app is the face or the page shown
    let up = ram.loader_state == 1;
    if up && (ram.loader_view == VIEW_ID || (ram.running_slot == slot && ram.running_slot != NONE && ram.loader_focus != 0)) {
        return;
    }
    ram.launch = slot + 1;
    let open: extern "C" fn(u32, u32) -> i32 = unsafe { transmute(OPEN_VIEW) };
    open(VIEW_ID.into(), 0);
}

fn lock(f: u32) {
    let f: extern "C" fn(u32) = unsafe { transmute(f as usize) };
    f(LIGHT_ID);
}
