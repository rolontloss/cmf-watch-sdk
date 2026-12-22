// A crown click on a list right after a finger scroll (docs/recon.md, "Crown reversal after a finger scroll").
// The stock indev proc 0x101375B8 turns each crown detent on a knob object into a 2 px scroll: vect = (0, step) on
// a vertical object, scroll_sum.x = 0, but scroll_sum.y keeps what the last detents left in it. The scroll object
// picker 0x101E3D90 adds vect to scroll_sum and needs |sum| >= 2, so after a finger scroll the first detent back the
// other way only cancels the leftover 2 px and does nothing. The horizontal branch clears the other axis the same
// way; this hook also clears scroll_sum.y, so each detent is judged on its own step.
//
// Replaces `strd r2, r1, [r4, #0x34]` at 0x101378A6 (firmware.py WP3_CROWN_CALL): r4 is the indev, r2 the step,
// r1 is 0 and stays 0 for the stock `str r1, [r4, #0x30]` after the call. lr is free there (the proc pushed it).
#[unsafe(naked)]
pub unsafe extern "C" fn wp3_crown_vertical() {
    core::arch::naked_asm!(
        "strd r2, r1, [r4, #0x34]", // the stock store: vect.y = step, scroll_sum.x = 0
        "str r1, [r4, #0x3c]",      // scroll_sum.y = 0
        "bx lr",
    )
}
