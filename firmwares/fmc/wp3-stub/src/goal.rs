// Goal buzz on the Watch 3 Pro (jx402_08 1.0.1.77), stub header version 5: a type 5 face widget (Briqbot's
// tap-through clips) that sets wp2_core::goal::GOAL_BUZZ vibrates in a horn rhythm when a tap starts clip 1 or 2.
// Rules and the rhythm: wp2_core::goal. Found in the stock (docs/recon.md, "Goal buzz"):
//
// - type 5's create `0x100D7F25` and destroy `0x101D5C4D`, entry 5 of the widget type table `0x1022082C` (words at
//   `0x102208A8`, `0x102208AC`): create allocates the widget's state (0x1C B, kept at record +0x24) and registers
//   the tap handler with that state as user data;
// - the tap handler `0x101D5C1F` (the create's literal at `0x100D7FAC`, its only reference): on LV_EVENT_CLICKED (7)
//   it steps the state's clip byte +0x14 through 0, 1, 2 and restarts the frame counter.
//
// `wp2apps firmware --model wp3` points those three words at the hooks below. Each calls the stock first, so the face
// behaves as before; the hooks only add the vibration. Everything runs on the UI thread (face layout, LVGL events,
// lv_timer), where the stock calls its vibrate too. No writable statics: the state is in StubRam.
use core::mem::transmute;
use core::ptr::null_mut;
use wp2_core::goal::{self, RECORD_FLAG, STATE_CLIP, TICK_MS};
use wp2_core::model::WP3 as M;
use wp2_core::pwm::{HAPTIC_CONTINUOUS, HAPTIC_STRONG};

use crate::ble::wp3_ram as ram;

const STOCK_CREATE: u32 = 0x100D_7F25;
const STOCK_DESTROY: u32 = 0x101D_5C4D;
const STOCK_CLICK: u32 = 0x101D_5C1F;
const LV_EVENT_CLICKED: u32 = 7;
const RECORD_STATE: usize = 0x24;

const fn some(v: Option<u32>) -> u32 {
    match v {
        Some(v) => v,
        None => panic!("WP3 model value missing"),
    }
}

const VIBRATE: u32 = some(M.stock_vibrate);

macro_rules! stock {
    ($addr:expr, fn($($t:ty),*) -> $r:ty) => {
        unsafe { transmute::<usize, extern "C" fn($($t),*) -> $r>($addr as usize) }
    };
}

unsafe fn record_state(record: *mut u8) -> u32 {
    unsafe { (record.add(RECORD_STATE) as *const u32).read_unaligned() }
}

/// type 5 create: the stock's, then note the state of a widget that opted in
pub extern "C" fn wp3_goal_create(record: *mut u8) -> i32 {
    let r = stock!(STOCK_CREATE, fn(*mut u8) -> i32)(record);
    if r != 0 || record.is_null() {
        return r;
    }
    let flag = unsafe { *record.add(RECORD_FLAG) };
    if goal::wants_buzz(flag) {
        let state = unsafe { record_state(record) };
        let list = &mut ram().goal_widgets;
        // only one face is on screen: a full list holds states of faces gone without a destroy
        if !goal::mark(list, state) {
            *list = [0; goal::WIDGETS];
            goal::mark(list, state);
        }
    }
    r
}

/// type 5 destroy: forget the state (its block is freed and may come back for another widget), then the stock's
pub extern "C" fn wp3_goal_destroy(record: *mut u8) -> i32 {
    if !record.is_null() {
        let state = unsafe { record_state(record) };
        goal::unmark(&mut ram().goal_widgets, state);
    }
    stock!(STOCK_DESTROY, fn(*mut u8) -> i32)(record)
}

/// the tap handler: the stock steps the clip, then a goal clip of a widget that opted in starts the rhythm
pub extern "C" fn wp3_goal_click(event: *mut u8) {
    stock!(STOCK_CLICK, fn(*mut u8) -> ())(event);
    if stock!(M.lv_event_get_code, fn(*mut u8) -> u32)(event) != LV_EVENT_CLICKED {
        return;
    }
    let state = stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(event);
    if state.is_null() || !goal::marked(&ram().goal_widgets, state as u32) {
        return;
    }
    if goal::buzz_clip(unsafe { *state.add(STATE_CLIP) }) {
        start();
    }
}

fn now() -> u32 {
    stock!(M.sys_clock_tick_get, fn() -> u64)() as u32 // ms (stock.rs: 1000 ticks a second)
}

fn start() {
    let ram = ram();
    ram.goal_start = now();
    if ram.goal_timer == 0 {
        let timer = stock!(M.lv_timer_create, fn(extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(
            tick,
            TICK_MS.into(),
            null_mut(),
        );
        ram.goal_timer = timer as u32;
        if timer.is_null() {
            return;
        }
    }
    set(true);
}

/// the chip on (the stock "strong" level, continuous effect) or off, only on a change
fn set(on: bool) {
    let ram = ram();
    let want = if on { HAPTIC_STRONG } else { 0 };
    if want != u16::from(ram.goal_sent) {
        let effect = if on { HAPTIC_CONTINUOUS } else { 0 };
        stock!(VIBRATE, fn(u32, u32) -> i32)(want.into(), effect.into());
        ram.goal_sent = want as u8;
    }
}

extern "C" fn tick(timer: *mut u8) {
    let ram = ram();
    match goal::on_at(now().wrapping_sub(ram.goal_start)) {
        Some(on) => set(on),
        None => {
            stock!(VIBRATE, fn(u32, u32) -> i32)(0, 0);
            ram.goal_sent = 0;
            ram.goal_timer = 0;
            stock!(M.lv_timer_del, fn(*mut u8) -> ())(timer);
        }
    }
}
