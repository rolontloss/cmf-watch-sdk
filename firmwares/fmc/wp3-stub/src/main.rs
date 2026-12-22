#![no_std]
#![no_main]
// Watch 3 Pro (jx402_08 1.0.1.77): the watch face guard (wp2-core wfguard.rs), a row per installed app and an "Apps"
// entry in the stock app list (applist.rs), and the stub's view `model::WP3.menu_view` (menu.rs). `wp2apps firmware
// --model wp3` appends this at 0x102BD280, points the stock's calls and app-list update slots at the header's hooks
// and adds a view-table record for the view (src/wp2apps/firmware.py, GUARD_WP3, WP3_APPLIST, add_stub_wp3). Version 3 adds the boot hook
// (StubRam in the top 4 KiB of the ResFbHeap, which the patch shrinks by that much) and the install channel (ble.rs).
// Version 4 (stub 32) adds the app widget (card.rs): the patch puts it into a copy of the widget registry and adds the
// app page views `page_view_base + slot` with the same view proc as the menu view. Version 7 clears the crown's
// leftover vertical scroll sum, so a crown click back after a finger scroll is not lost (crown.rs).
// Version 8 (stub 36) adds the notification hooks (notice.rs): the ANCS Notification Source and Data Source calls,
// the attribute request and the message popup's proc word, then the message list's card builder and detail page
// ends, its delete calls and Clear All.
// Version 9 (stub 37) makes the accent one setting: the stock UI's orange draws in it, and the face editor's color
// pick makes it follow the face (accent.rs).
mod accent;
mod applist;
mod ble;
mod card;
mod crown;
mod fs;
mod goal;
mod menu;
mod notice;

use core::ffi::c_void;
use wp2_core::model;
use wp2_core::wfguard::{self, Timers, WP3};

/// this model's app slots: 24 from stub 26 (`Model::app_slots`; files G..K, N..P for 16..23, layout::slot_name)
pub const SLOTS: u8 = model::WP3.app_slots as u8;

#[repr(C)]
pub struct Header {
    magic: [u8; 4],
    version: u32,
    wf_boot: extern "C" fn(*mut u8) -> i32,
    wf_saved: extern "C" fn() -> i32,
    power_down: extern "C" fn(),
    forced_reboot: extern "C" fn(),
    wf_parse: extern "C" fn(*mut u8, *mut u8) -> i32,
    /// version 2: the update handlers of the app list's List and Grid style (applist.rs)
    applist_list: extern "C" fn(*mut u8),
    applist_grid: extern "C" fn(*mut u8),
    /// version 2: the view proc and the name of the view-table record for `model::WP3.menu_view` (menu.rs)
    view_proc: extern "C" fn(u32, u32, *mut u8) -> i32,
    view_name: &'static [u8; 13],
    /// version 3: replaces `bl stock_heap_init` at `boot_call`, then the stock call (StubRam init)
    boot: unsafe extern "C" fn(),
    /// version 3: replaces `bl read_payload` at `ble_call` (ble.rs)
    ble: unsafe extern "C" fn(),
    /// version 4: the app widget's registry entry, id `model::WP3.wgt_free_id` (card.rs)
    widget: &'static card::WgtReg,
    /// version 5: goal buzz (goal.rs): type 5's create and destroy in the widget type table, and its tap handler
    goal_create: extern "C" fn(*mut u8) -> i32,
    goal_destroy: extern "C" fn(*mut u8) -> i32,
    goal_click: extern "C" fn(*mut u8),
    /// version 6: the full-size app widget's registry entry, the id after `widget`'s (card.rs)
    widget_full: &'static card::WgtReg,
    /// version 7: replaces `strd r2, r1, [r4, #0x34]` in the indev proc's vertical crown branch (crown.rs)
    crown: unsafe extern "C" fn(),
    /// version 8 (stub 36, notice.rs): the Notification Source and Data Source calls, the attribute request and the
    /// message popup's proc
    notice_ns: extern "C" fn(u32, *const u8) -> u32,
    notice_request: extern "C" fn(u32, u32),
    notice_ds: extern "C" fn(u32, *const u8, u32) -> u32,
    notice_proc: extern "C" fn(u32, u32, u32, *mut u8) -> i32,
    /// the message list's cards and detail page, delete and Clear All (stage 2)
    notice_list: extern "C" fn(*mut u8),
    notice_detail: extern "C" fn(*mut u8),
    notice_delete: extern "C" fn(u32),
    notice_clear: extern "C" fn(),
    notice_list_close: extern "C" fn(*mut u8),
    /// version 9 (stub 37): the accent thunk per destination register (accent.rs THUNKS), each in place of `movw rN, #0xFA23`
    accent_thunks: &'static [unsafe extern "C" fn(); 12],
    /// version 9: replaces `bl set_color` in the face editor's color scroller (accent.rs)
    editor_color: extern "C" fn(u32, u32) -> i32,
}

unsafe impl Sync for Header {}

#[used]
#[unsafe(link_section = ".header")]
pub static HEADER: Header = Header {
    magic: *b"WP3S",
    version: 9,
    wf_boot: wp3_wf_boot,
    wf_saved: wp3_wf_saved,
    power_down: wp3_power_down,
    forced_reboot: wp3_forced_reboot,
    wf_parse: wp3_wf_parse,
    applist_list: applist::wp3_applist_list,
    applist_grid: applist::wp3_applist_grid,
    view_proc: menu::wp3_view_proc,
    view_name: &menu::NAME,
    boot: wp3_boot,
    ble: ble::wp3_ble_default,
    widget: &card::WIDGET,
    goal_create: goal::wp3_goal_create,
    goal_destroy: goal::wp3_goal_destroy,
    goal_click: goal::wp3_goal_click,
    widget_full: &card::WIDGET_FULL,
    crown: crown::wp3_crown_vertical,
    notice_ns: notice::wp3_notice_ns,
    notice_request: notice::wp3_notice_request,
    notice_ds: notice::wp3_notice_ds,
    notice_proc: notice::wp3_notice_proc,
    notice_list: notice::wp3_notice_list,
    notice_detail: notice::wp3_notice_detail,
    notice_delete: notice::wp3_notice_delete,
    notice_clear: notice::wp3_notice_clear_all,
    notice_list_close: notice::wp3_notice_list_close,
    accent_thunks: &accent::THUNKS,
    editor_color: accent::wp3_editor_color,
};

const HEAP_INIT_LO: u32 = model::WP3.stock_heap_init & 0xFFFF;
const HEAP_INIT_HI: u32 = model::WP3.stock_heap_init >> 16;

// Replaces `bl stock_heap_init` (ResFbHeap init; its stack arguments stay untouched): init StubRam, then the stock
// call with r0-r3 as they came (the address keeps its Thumb bit for `bx`).
#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn wp3_boot() {
    core::arch::naked_asm!(
        "push {{r0-r4, lr}}",
        "bl {init}",
        "pop {{r0-r4, lr}}",
        "movw r12, #{lo}",
        "movt r12, #{hi}",
        "bx r12",
        init = sym wp3_boot_c,
        lo = const HEAP_INIT_LO,
        hi = const HEAP_INIT_HI,
    )
}

extern "C" fn wp3_boot_c() {
    use wp2_core::layout::{StubRam, STUB_VERSION, VERSION_MAGIC};
    let ram = ble::ram();
    unsafe { core::ptr::write_bytes(ram as *mut StubRam, 0, 1) };
    ram.magic = 0x5750_3353; // "WP3S"
    ram.running_slot = 0xFF;
    ram.api = 1;
    ram.stub_version = STUB_VERSION;
    ram.version_magic = VERSION_MAGIC;
    ram.kick = ble::wp3_kick as *const () as usize as u32;
    ram.kick_magic = wp2_core::layout::KICK_MAGIC;
}

// ResFbHeap blocks through the stock UI allocator (type 2), as the stock app list allocates its icons. Never the
// allocator directly: it does not return NULL but spins in its failure hook until the watchdog resets the watch
// (docs/recon.md, "JHeap never returns NULL"). `port::alloc` checks the free list first (under BASEPRI) and returns
// NULL when the block would not fit, so a caller just skips what it wanted to draw.
const RES: u32 = wp2_core::heap::RES;

pub(crate) fn alloc(size: u32) -> *mut u8 {
    wp2_core::port::alloc(&model::WP3, RES, size, 0x40)
}

pub(crate) fn free(block: *mut u8) {
    unsafe { wp2_core::port::free(&model::WP3, RES, block) }
}

#[unsafe(no_mangle)]
pub extern "C" fn wp3_wf_boot(para: *mut u8) -> i32 {
    let rc = unsafe { wfguard::boot(&WP3, para, TIMERS) };
    accent::load();
    rc
}

pub extern "C" fn wp3_wf_saved() -> i32 {
    unsafe { wfguard::list_saved(&WP3) }
}

pub extern "C" fn wp3_wf_parse(file: *mut u8, out: *mut u8) -> i32 {
    unsafe { wfguard::parse(&WP3, file, out, TIMERS) }
}

pub extern "C" fn wp3_power_down() {
    unsafe { wfguard::power_down(&WP3) }
}

pub extern "C" fn wp3_forced_reboot() {
    unsafe { wfguard::forced_reboot(&WP3) }
}

const TIMERS: Timers = Timers { loaded, survived };

extern "C" fn loaded(timer: *mut c_void) {
    unsafe { wfguard::loaded(&WP3, timer) }
}

extern "C" fn survived(timer: *mut c_void) {
    unsafe { wfguard::survived(&WP3, timer) }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { core::arch::asm!("udf #0", options(noreturn)) }
}
