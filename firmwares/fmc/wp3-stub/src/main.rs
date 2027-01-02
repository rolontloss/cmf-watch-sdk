#![no_std]
#![no_main]
//! The Watch 3 Pro's FMC stub: the library's hooks, then FMC's own (header versions 5 to 0xF; 0x10 on is Ember's,
//! firmwares/ember/wp3-stub, which adds its own hooks to the library's instead).
//!
//! Version 5 adds goal buzz (goal.rs): type 5's create and destroy in the widget type table, and its tap handler.
//! Version 6 clears the crown's leftover vertical scroll sum, so a crown click back after a finger scroll is not lost
//! (crown.rs).
//! Version 7 (stub 67) adds the notification hooks (notice.rs): the ANCS Notification Source and Data Source calls,
//! the attribute request and the message popup's proc word, then the message list's card builder and detail page
//! ends, its delete calls and Clear All.
//! Version 8 (stub 68) adds the face editor's color hook: a color picked there makes the accent setting follow the
//! face (accent.rs).
//! Version 9 (stub 70) keeps the app pages apart from the stock card list, so every page fits next to the six stock
//! cards: both pager builders' `bl CardList` come to the stub, which adds the pages after the stock cards (pager.rs).

use fmc_wp3_stub::{accent, crown, goal, notice, pager, Header};

/// In the order src/wp2apps/firmware.py reads them (WP3_HEADERS 5 on).
#[repr(C)]
struct Fmc {
    header: Header,
    /// version 5: goal buzz (goal.rs): type 5's create and destroy in the widget type table, and its tap handler
    goal_create: extern "C" fn(*mut u8) -> i32,
    goal_destroy: extern "C" fn(*mut u8) -> i32,
    goal_click: extern "C" fn(*mut u8),
    /// version 6: replaces `strd r2, r1, [r4, #0x34]` in the indev proc's vertical crown branch (crown.rs)
    crown: unsafe extern "C" fn(),
    /// version 7 (stub 67, notice.rs): the Notification Source and Data Source calls, the attribute request and the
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
    /// version 8 (stub 68): replaces `bl set_color` in the face editor's color scroller (accent.rs)
    editor_color: extern "C" fn(u32, u32) -> i32,
    /// version 9 (stub 70): replaces `bl CardList` in both pager builders (pager.rs)
    card_ids: extern "C" fn(*mut u16, u32) -> u32,
}
unsafe impl Sync for Fmc {}

#[used]
#[unsafe(link_section = ".header")]
static HEADER: Fmc = Fmc {
    header: Header { version: 9, ..fmc_wp3_stub::HEADER },
    goal_create: goal::wp3_goal_create,
    goal_destroy: goal::wp3_goal_destroy,
    goal_click: goal::wp3_goal_click,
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
    editor_color: accent::wp3_editor_color,
    card_ids: pager::wp3_card_ids,
};
