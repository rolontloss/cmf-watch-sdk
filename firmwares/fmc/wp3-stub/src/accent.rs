// Face and accent together (docs/accent-color.md, "Face and accent together"), the stub's half (header version 8):
// a color picked in the stock face editor makes the user's accent setting follow the face. The loader's half sets
// the face's color when the user picks an accent (fw/wp2-loader accent.rs `sync_face`).
use wp2_core::accent::{self, FOLLOW_FACE};
use wp2_core::model::WP3 as M;
use wp2_core::wfguard::WP3;

fn para() -> &'static [u8] {
    unsafe { core::slice::from_raw_parts(WP3.para as *const u8, WP3.para_size) }
}

/// Replaces `bl set_color` in the face editor's color scroller 0x101CF0EC (firmware.py WP3_EDITOR_CALL), which runs
/// when the editor opens (with the face's color, or index 3 when none is set) and at every swipe. When the user picks
/// another color (the entry had one and it changed), the setting follows the face from now on, saved at once: one
/// write at the first pick, none after (the setting already follows the face). The loader's own writes call the stock
/// function directly, so nothing loops.
pub extern "C" fn wp3_editor_color(index: u32, color: u32) -> i32 {
    let at = accent::ENTRIES + index as usize * accent::ENTRY + accent::COLOR;
    let before = para().get(at).copied().unwrap_or(0);
    let set = WP3.set_color;
    let rc = unsafe { core::mem::transmute::<usize, extern "C" fn(u32, u32) -> i32>(set as usize) }(index, color);
    let after = para().get(at).copied().unwrap_or(0);
    if rc == 0 && before != 0 && after != before {
        let saved = accent::nand::load(&M);
        if saved.choice != FOLLOW_FACE {
            accent::nand::save(&M, accent::Saved { choice: FOLLOW_FACE, ..saved });
        }
    }
    rc
}
