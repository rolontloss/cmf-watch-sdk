// Goal buzz (Watch 3 Pro stub, header version 4): a type 5 face widget (Briqbot's tap-through clips) that opts in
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

/// Where the rhythm is: `step` into PATTERN and the ticks left in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rhythm {
    pub step: u8,
    pub left: u16,
}

impl Rhythm {
    pub const fn start() -> Self {
        Rhythm { step: 0, left: ticks(PATTERN[0].1) }
    }

    /// the strength wanted now: on = `strength`, off = 0
    pub fn want(&self, strength: u16) -> u16 {
        match PATTERN.get(self.step as usize) {
            Some(&(true, _)) => strength,
            _ => 0,
        }
    }

    /// one tick; None when the rhythm is over (the caller stops the chip and deletes its timer)
    pub fn tick(self) -> Option<Self> {
        if self.left > 1 {
            return Some(Rhythm { left: self.left - 1, ..self });
        }
        let next = self.step as usize + 1;
        match PATTERN.get(next) {
            Some(&(_, ms)) if ms > 0 => Some(Rhythm { step: next as u8, left: ticks(ms) }),
            _ => None,
        }
    }
}

const fn ticks(ms: u16) -> u16 {
    let t = ms / TICK_MS;
    if t == 0 { 1 } else { t }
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
    fn rhythm_runs_the_pattern_then_ends() {
        let mut r = Rhythm::start();
        let mut on = 0u32;
        let mut total = 0u32;
        let mut edges = 0;
        let mut last = r.want(100);
        loop {
            let w = r.want(100);
            if w != last {
                edges += 1;
                last = w;
            }
            total += TICK_MS as u32;
            if w != 0 {
                on += TICK_MS as u32;
            }
            match r.tick() {
                Some(n) => r = n,
                None => break,
            }
        }
        assert_eq!(on, 260 + 260 + 680);
        assert_eq!(total, 1440);
        assert_eq!(edges, 4); // on, off, on, off, on
        assert!(total < crate::pwm::CAP_MS);
    }

    #[test]
    fn rhythm_starts_on() {
        assert_eq!(Rhythm::start().want(0x7F), 0x7F);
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
