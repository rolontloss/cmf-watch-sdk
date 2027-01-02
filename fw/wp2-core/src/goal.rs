// Goal buzz (Watch 3 Pro stub, header version 5): a type 5 face widget (Briqbot's tap-through clips) that opts in
// vibrates when a tap starts one of its clips 1 or 2, so a face can pair a "goal" animation with a horn-like rhythm.
// Clip 0 (the idle clip a third tap returns to) stays silent.
//
// Opt-in per face: bit GOAL_BUZZ of byte +0x14 of the widget's 0x5C payload. The stock parser copies that byte to
// the widget record's +0x18 (docs/recon.md, "Watch 3 Pro faces"); the stock type 5 handlers never read it, so stock
// firmware draws the face exactly as before. On the Watch Pro 2 the same byte equal to 1 is REPLAY_ON_WAKE (stub 13,
// wfproc.rs), so 2 never asks for a replay there.
//
// The rhythm runs on the UI thread from an lv_timer every TICK_MS: the stub calls the stock vibrate (strength,
// effect) only when the wanted strength changes, as the loader's haptic tick does.

pub const GOAL_BUZZ: u8 = 2;

/// widget record offset of the payload's +0x14 byte
pub const RECORD_FLAG: usize = 0x18;

/// clip index byte in the type 5 widget's state (the block at record +0x24); the stock tap handler steps it 0, 1, 2, 0
pub const STATE_CLIP: usize = 0x14;

/// type 5 widgets of the face on screen that opted in (a face has a handful of widgets at most)
pub const WIDGETS: usize = 4;

/// how often the stub's lv_timer looks at the clock
pub const TICK_MS: u16 = 20;

/// (on, milliseconds): three horn blasts, the last one long. 1440 ms in all, under the loader's 2000 ms motor cap.
pub const PATTERN: [(bool, u16); 6] = [
    (true, 260),
    (false, 120),
    (true, 260),
    (false, 120),
    (true, 680),
    (false, 0),
];

pub fn wants_buzz(record_flag: u8) -> bool {
    record_flag & GOAL_BUZZ != 0
}

/// after a tap: buzz when the clip the stock just stepped to is a goal clip
pub fn buzz_clip(clip: u8) -> bool {
    clip == 1 || clip == 2
}

/// Whether the chip is on `elapsed` ms after the tap; None once the rhythm is over (the caller stops the chip and
/// deletes its timer). Clock time, not timer ticks: LVGL runs a 20 ms timer only as often as its handler loop does
/// (about every 33 ms in the emulator), so counting ticks stretched every blast by about 1.66x.
pub fn on_at(elapsed: u32) -> Option<bool> {
    let mut at = 0u32;
    for &(on, ms) in PATTERN.iter() {
        if ms == 0 {
            break;
        }
        at += u32::from(ms);
        if elapsed < at {
            return Some(on);
        }
    }
    None
}

/// total length of the rhythm in ms
pub fn length() -> u32 {
    PATTERN.iter().map(|&(_, ms)| u32::from(ms)).sum()
}

/// add `state` to the list (a free entry, or nothing when full); false when it did not fit
pub fn mark(list: &mut [u32; WIDGETS], state: u32) -> bool {
    if state == 0 || list.contains(&state) {
        return state != 0;
    }
    match list.iter_mut().find(|e| **e == 0) {
        Some(e) => {
            *e = state;
            true
        }
        None => false,
    }
}

pub fn unmark(list: &mut [u32; WIDGETS], state: u32) {
    for e in list.iter_mut().filter(|e| **e == state) {
        *e = 0;
    }
}

pub fn marked(list: &[u32; WIDGETS], state: u32) -> bool {
    state != 0 && list.contains(&state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_bit_and_pro2_replay_do_not_overlap() {
        assert!(wants_buzz(2));
        assert!(wants_buzz(3));
        assert!(!wants_buzz(0));
        assert!(!wants_buzz(crate::wfproc::REPLAY_ON_WAKE));
    }

    #[test]
    fn only_goal_clips_buzz() {
        assert!(!buzz_clip(0));
        assert!(buzz_clip(1));
        assert!(buzz_clip(2));
        assert!(!buzz_clip(3));
    }

    #[test]
    fn rhythm_by_clock() {
        assert_eq!(on_at(0), Some(true));
        assert_eq!(on_at(259), Some(true));
        assert_eq!(on_at(260), Some(false));
        assert_eq!(on_at(379), Some(false));
        assert_eq!(on_at(380), Some(true));
        assert_eq!(on_at(640), Some(false));
        assert_eq!(on_at(760), Some(true));
        assert_eq!(on_at(1439), Some(true));
        assert_eq!(on_at(1440), None);
        assert_eq!(on_at(u32::MAX), None);
        assert_eq!(length(), 1440);
        assert!(length() < crate::pwm::CAP_MS);
    }

    #[test]
    fn rhythm_on_time_whatever_the_tick() {
        // sampled every 33 ms (the emulator's LVGL loop): on for the pattern's on time, give or take one sample
        for step in [1u32, 20, 33, 50] {
            let on: u32 = (0..2000).step_by(step as usize).filter(|&t| on_at(t) == Some(true)).count() as u32 * step;
            assert!((1200 - step..=1200 + step).contains(&on), "step {step}: on {on} ms");
        }
    }

    #[test]
    fn no_blast_reaches_the_chips_one_second_continuous_limit() {
        // the chip re-arms its continuous effect after about 1 s (seen in the emulator's motor log)
        assert!(PATTERN.iter().all(|&(on, ms)| !on || ms < 1000));
    }

    #[test]
    fn widget_list() {
        let mut l = [0u32; WIDGETS];
        assert!(mark(&mut l, 0x100));
        assert!(mark(&mut l, 0x100));
        assert_eq!(l.iter().filter(|e| **e == 0x100).count(), 1);
        assert!(marked(&l, 0x100));
        assert!(!marked(&l, 0x200));
        assert!(!marked(&l, 0));
        assert!(!mark(&mut l, 0));
        for s in [0x200, 0x300, 0x400] {
            assert!(mark(&mut l, s));
        }
        assert!(!mark(&mut l, 0x500));
        unmark(&mut l, 0x100);
        assert!(!marked(&l, 0x100));
        assert!(mark(&mut l, 0x500));
    }
}
