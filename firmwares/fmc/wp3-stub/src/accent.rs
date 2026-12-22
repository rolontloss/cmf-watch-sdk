// One accent for the whole watch (docs/accent-color.md, "One setting"), the stub's half (header version 9):
// - the user's setting (/NAND:/wp2apps/accent.cfg) lives in StubRam from boot (`load`); the loader reads and writes it
//   there, so there is one copy in RAM and one file;
// - the stock UI draws its accent, orange 0xFA23, from `movw rN, #0xFA23` at 75 sites (firmware.py
//   WP3_ACCENT_SITES): the patch puts a `bl` to `THUNKS[N]` in place of each, which loads the effective accent into
//   rN instead, so Settings titles, pickers, toggles and the rest follow the user's color (or the face's, when the
//   setting follows the face);
// - a color picked in the stock face editor makes the setting follow the face (`wp3_editor_color`).
use wp2_core::accent::{self, Effective, Face, FOLLOW_FACE};
use wp2_core::layout::StubRam;
use wp2_core::model::WP3 as M;
use wp2_core::wfguard::WP3;

use crate::ble;

fn para() -> &'static [u8] {
    unsafe { core::slice::from_raw_parts(WP3.para as *const u8, WP3.para_size) }
}

/// Reads the setting into StubRam, once per boot: from the face guard's boot hook (wp3_wf_boot), when NAND is mounted
/// and the face list is final, before any view draws an accent.
pub fn load() {
    let ram: &mut StubRam = ble::ram();
    if ram.accent().is_none() {
        ram.set_accent(accent::nand::load(&M));
    }
}

/// The accent the stock UI draws now: the user's color, or the active face's when the setting follows the face (the
/// stock orange for a face without a color). Before `load`, the setting reads as following the face.
pub extern "C" fn rgb() -> u32 {
    let saved = ble::ram().accent().unwrap_or_default();
    u32::from(Effective::new(saved, 1, Face::parse(para()).as_ref()).rgb)
}

// `bl` targets in place of `movw rN, #0xFA23`: rN = rgb(), every other register and the flags as they were. The
// stock functions pushed lr in their prologue (firmware.py checks each site's function), so the `bl` may take it.
// 6 + 2 words keep the stack's 8-byte alignment for the call.
macro_rules! low {
    ($name:ident, $slot:literal) => {
        #[unsafe(naked)]
        unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                "push {{r0-r3, r12, lr}}",
                "mrs r12, apsr",
                "push {{r12}}",
                "sub sp, #4",
                "bl {rgb}",
                "add sp, #4",
                "pop {{r12}}",
                "msr apsr_nzcvqg, r12",
                concat!("str r0, [sp, #", $slot, "]"),
                "pop {{r0-r3, r12, pc}}",
                rgb = sym rgb,
            )
        }
    };
}

macro_rules! high {
    ($name:ident, $reg:literal) => {
        #[unsafe(naked)]
        unsafe extern "C" fn $name() {
            core::arch::naked_asm!(
                "push {{r0-r3, r12, lr}}",
                "mrs r12, apsr",
                "push {{r12}}",
                "sub sp, #4",
                "bl {rgb}",
                "add sp, #4",
                "pop {{r12}}",
                "msr apsr_nzcvqg, r12",
                concat!("mov ", $reg, ", r0"),
                "pop {{r0-r3, r12, pc}}",
                rgb = sym rgb,
            )
        }
    };
}

low!(to_r0, "0");
low!(to_r1, "4");
low!(to_r2, "8");
low!(to_r3, "12");
high!(to_r4, "r4");
high!(to_r5, "r5");
high!(to_r6, "r6");
high!(to_r7, "r7");
high!(to_r8, "r8");
high!(to_r9, "r9");
high!(to_r10, "r10");
high!(to_r11, "r11");

/// The thunk per destination register r0..r11 (firmware.py picks `THUNKS[N]` from each site's `movw`); r12 and up
/// have none (no site uses them).
pub static THUNKS: [unsafe extern "C" fn(); 12] =
    [to_r0, to_r1, to_r2, to_r3, to_r4, to_r5, to_r6, to_r7, to_r8, to_r9, to_r10, to_r11];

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
    let ram: &mut StubRam = ble::ram();
    let picked = rc == 0 && before != 0 && after != before;
    if let Some(s) = ram.accent().filter(|s| picked && s.choice != FOLLOW_FACE) {
        let follow = accent::Saved { choice: FOLLOW_FACE, ..s };
        accent::nand::save(&M, follow);
        ram.set_accent(follow);
    }
    rc
}
