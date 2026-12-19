#![no_std]
//! The WP2 stub's hooks and modules. A firmware (`firmwares/<name>/wp2-stub`) is a thin binary that puts a
//! `StubHeader` in `.header`: `HEADER` as is, or with some hooks replaced by its own.

pub mod applist;
pub mod ble;
pub mod card;
pub mod emoji;
pub mod open;
pub mod swipe;
pub mod view;
pub mod wfguard;
pub mod wfimg;
pub mod wfproc;
pub mod wfsrc;

use core::ffi::c_void;
use wp2_core::layout::{stub_ram, StubRam};

/// this model's app slots (16; the Watch 3 Pro has 24 from stub 22, `Model::app_slots`)
pub const SLOTS: u8 = wp2_core::model::WP2.app_slots as u8;

#[repr(C)]
pub struct StubHeader {
    pub magic: [u8; 4],
    pub version: u32,
    pub boot: unsafe extern "C" fn(),
    pub ble: unsafe extern "C" fn(),
    pub view_proc: extern "C" fn(u32, u32, *mut c_void) -> i32,
    pub view_name: *const u8,
    pub applist_layout: extern "C" fn(*mut u8) -> i32,
    /// wgt_reg entry for the free widget id 0x40 (card.rs); was reserved (0) before
    pub widget: &'static card::WgtReg,
    /// version 2: the watch face guard's five hooks (wfguard.rs)
    pub wf_boot: extern "C" fn(*mut u8) -> i32,
    pub wf_saved: extern "C" fn() -> i32,
    pub power_down: extern "C" fn(),
    pub forced_reboot: extern "C" fn(),
    pub wf_parse: extern "C" fn(*mut u8, *mut u8) -> i32,
    /// version 3: replaces the procedural widget type table (wfproc.rs)
    pub proc_types: &'static [wfproc::Type; 9],
    /// version 3: replaces `bl` of the image list lookup in the parser of tag 0x82 (wfproc.rs)
    pub proc_list: unsafe extern "C" fn(),
    /// version 3: replace the format mapping and the LZ4 call in the face's image loader (wfimg.rs)
    pub image_cf: extern "C" fn(u32) -> u32,
    pub image_unpack: unsafe extern "C" fn(),
    /// version 3: the data source dispatcher's branch for a source past its table (wfsrc.rs)
    pub source: unsafe extern "C" fn(),
    /// version 4: replaces `bl 0x100C286C` in the launcher's late-resume (wfproc.rs)
    pub wake: extern "C" fn() -> u32,
    /// version 5: the Grid View style's layout (applist.rs)
    pub applist_grid_layout: extern "C" fn(*mut u8) -> i32,
    /// version 6: replaces `bl fs_open` in the stock emoji font open (emoji.rs)
    pub emoji_open: extern "C" fn(*mut u8, *const u8, u32) -> i32,
    /// version 7: replaces the card list's property read `bl 0x100E096C` in CardList at 0x1009B7F8 (card.rs); None
    /// keeps the stock read
    pub cards_read: Option<extern "C" fn(u32, *mut u8, u32) -> i32>,
    /// version 7: the proc `wp2apps firmware` gives the views it drops (view.rs); None = drop none
    pub gone_view: Option<extern "C" fn(u32, u32, *mut c_void) -> i32>,
    /// version 8: the gesture callbacks the stock registers instead of its own table 0x101FD85C (swipe.rs); None keeps
    /// the stock's
    pub gesture: Option<&'static swipe::Gesture>,
    /// version 9: replaces the view stack push's `bl` of the jump (0x101893EC, open.rs); None keeps the stock's
    pub push: Option<unsafe extern "C" fn()>,
    /// version 10: the face's view (id 16) gets this proc in place of the stock presenter; None keeps the stock face
    pub face_proc: Option<extern "C" fn(u32, u32, *mut c_void) -> i32>,
    /// version 10: the views in `refused` (0 ends the list) get this proc, which refuses PRELOAD
    pub refuse_proc: extern "C" fn(u32, u32, *mut c_void) -> i32,
    pub refused: &'static [u16; 8],
    /// version 11: replaces early-suspend's `bl` of the stock AOD enter (0x100677C0 at 0x1005E13C, only when the AOD
    /// setting is on); None keeps the stock AOD
    pub aod: Option<extern "C" fn()>,
}

unsafe impl Sync for StubHeader {}

/// The stock set of hooks; `wp2apps firmware` reads the header back (src/wp2apps/firmware.py, add_stub).
pub const HEADER: StubHeader = StubHeader {
    magic: *b"WP2S",
    version: 11,
    boot: wp2_boot,
    ble: ble::wp2_ble_default,
    view_proc: view::wp2_view_proc,
    view_name: b"wp2_view\0".as_ptr(),
    applist_layout: applist::wp2_applist_layout,
    widget: &card::WIDGET,
    wf_boot: wfguard::wp2_wf_boot,
    wf_saved: wfguard::wp2_wf_saved,
    power_down: wfguard::wp2_power_down,
    forced_reboot: wfguard::wp2_forced_reboot,
    wf_parse: wfguard::wp2_wf_parse,
    proc_types: &wfproc::TYPES,
    proc_list: wfproc::wp2_proc_list,
    image_cf: wfimg::wp2_image_cf,
    image_unpack: wfimg::wp2_image_unpack,
    source: wfsrc::wp2_source,
    wake: wfproc::wp2_wake,
    applist_grid_layout: applist::wp2_applist_grid,
    emoji_open: emoji::wp2_emoji_open,
    cards_read: None,
    gone_view: None,
    gesture: None,
    push: None,
    face_proc: None,
    refuse_proc: view::wp2_refuse,
    refused: &[0; 8],
    aod: None,
};

// Replaces `bl 0x10146AA4` (ResFbHeap init, 4 of its 8 arguments on the stack) at 0x101884FA.
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wp2_boot() {
    core::arch::naked_asm!(
        "push {{r0-r4, lr}}",
        "bl {init}",
        "pop {{r0-r4, lr}}",
        "b.w stock_heap_init",
        init = sym wp2_boot_c,
    )
}

extern "C" fn wp2_boot_c() {
    let ram = stub_ram();
    unsafe { core::ptr::write_bytes(ram as *mut StubRam, 0, 1) };
    ram.magic = 0x5750_3253;
    ram.running_slot = 0xFF;
    ram.api = 1;
    ram.kick = ble::wp2_kick as usize as u32;
    ram.kick_magic = wp2_core::layout::KICK_MAGIC;
    ram.stub_version = wp2_core::layout::STUB_VERSION;
    ram.version_magic = wp2_core::layout::VERSION_MAGIC;
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // a fault goes through the Zephyr fatal handler and reboots the watch instead of hanging a stock thread
    unsafe { core::arch::asm!("udf #0", options(noreturn)) }
}
