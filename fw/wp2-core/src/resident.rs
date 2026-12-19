//! Background motion: the fall watch that runs with no app open (stub 20, docs/recon.md "Background motion").
//!
//! The stub replaces the `bl` in sensor_service's batch loop (`Model::motion_call`) with its motion hook, which hands
//! every batch descriptor to the resident (`layout::RESIDENT_SLOT`, `R.pkg`, fw/wp2-resident) before the stock's own
//! consumer gets it. The resident turns the batch into samples (`motion::payload`, the stock's own axes and scale),
//! feeds them to the hard-fall detector (`fall.rs`) and, on a fall, posts a message to ui_service whose callback runs
//! on the UI thread: it marks the fall in StubRam, wakes a dark panel and opens the loader's view, which starts the app
//! that turned the watch on and hands it a `FALL` event.
//!
//! This module is the host-tested part: what a batch does to the watch, and the message ui_service gets.
use crate::fall::Detector;
use crate::motion::{self, Desc, LEN};

/// The accelerometer's batches come with descriptor index 0 (`motion_call`'s first argument).
pub const ACCEL_INDEX: u32 = 0;
/// A message type ui_service's loop does not handle (it switches on 3..9): it only runs the callback.
pub const UI_MSG_TYPE: u8 = 0x7E;
pub const UI_MSG_LEN: usize = 0x14;
/// The raise-to-wake key the stock posts to "main" (`Model::key_to_main`): on a dark panel the key wakes it and is
/// dropped.
pub const WAKE_KEY: u32 = 0x2000_0036;
/// A batch every 0.2 s; more than this between two batches is a gap (a fall in progress is dropped).
pub const GAP_MS: u32 = 1000;
/// After a fall, no other one for this long: the app is asking already.
pub const QUIET_MS: u32 = 60_000;

/// The resident's own copy of the slot of the app that turned the watch on: `SLOT_MARK` in its image, the byte after it
/// = slot + 1 (0 = none). The loader sets it in the package it writes to `R.pkg` (`set_slot`), so the stub's load at
/// boot gives the resident its app without reading another file.
pub const SLOT_MARK: [u8; 7] = *b"WP2RSLT";

/// The image with the app's slot set after `SLOT_MARK`: `None` without exactly one mark.
pub fn set_slot(image: &mut [u8], slot: u8) -> Option<()> {
    let at = find(image, &SLOT_MARK)?;
    if find(&image[at + 1..], &SLOT_MARK).is_some() || at + SLOT_MARK.len() >= image.len() {
        return None;
    }
    image[at + SLOT_MARK.len()] = slot + 1;
    Some(())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The resident's state between batches.
pub struct Watch {
    det: Detector,
    last_ms: u32,
    seen: bool,
    quiet_until: Option<u32>,
}

impl Default for Watch {
    fn default() -> Self {
        Watch::new()
    }
}

impl Watch {
    pub const fn new() -> Watch {
        Watch { det: Detector::new(), last_ms: 0, seen: false, quiet_until: None }
    }

    /// One batch, as `motion::payload` made it; `true` when it completes a hard fall.
    pub fn batch(&mut self, p: &[u8; LEN]) -> bool {
        let ms = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        if self.seen && ms == self.last_ms {
            return false; // the same batch again
        }
        if self.seen && ms.wrapping_sub(self.last_ms) > GAP_MS {
            self.det.gap();
        }
        (self.seen, self.last_ms) = (true, ms);
        let mut fell = false;
        for i in 0..usize::from(p[4]).min(motion::SAMPLES) {
            let o = 8 + 12 * i;
            let v = |k: usize| i16::from_le_bytes([p[o + 2 * k], p[o + 2 * k + 1]]);
            fell |= self.det.feed([v(0), v(1), v(2)]);
        }
        if !fell {
            return false;
        }
        if let Some(until) = self.quiet_until
            && (until.wrapping_sub(ms) as i32) > 0
        {
            return false;
        }
        self.quiet_until = Some(ms.wrapping_add(QUIET_MS));
        true
    }
}

/// The descriptor the motion hook got, if it is an accelerometer batch: the copy sensor_service made of the driver's
/// descriptor (`motion::desc` checks it).
pub fn accel_desc(index: u32, raw: &[u8; motion::DESC_LEN]) -> Option<Desc> {
    if index != ACCEL_INDEX {
        return None;
    }
    motion::desc(raw)
}

/// The message for send_async_msg("ui_service", ..): type `UI_MSG_TYPE`, `callback` at +0xC (Thumb bit set).
pub fn ui_msg(callback: u32) -> [u8; UI_MSG_LEN] {
    let mut m = [0u8; UI_MSG_LEN];
    m[2] = UI_MSG_TYPE;
    m[0xC..0x10].copy_from_slice(&callback.to_le_bytes());
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(ms: u32, samples: &[[i16; 3]]) -> [u8; LEN] {
        let mut p = [0u8; LEN];
        p[..4].copy_from_slice(&ms.to_le_bytes());
        p[4] = samples.len() as u8;
        for (i, s) in samples.iter().enumerate() {
            for (k, v) in s.iter().enumerate() {
                p[8 + 12 * i + 2 * k..][..2].copy_from_slice(&v.to_le_bytes());
            }
        }
        p
    }

    /// Feeds `samples` 5 to a batch, 200 ms apart from `ms`; how many falls.
    fn run(w: &mut Watch, ms: &mut u32, samples: &[[i16; 3]]) -> usize {
        let mut n = 0;
        for chunk in samples.chunks(5) {
            n += usize::from(w.batch(&batch(*ms, chunk)));
            *ms += 200;
        }
        n
    }

    fn hold(v: [i16; 3], n: usize) -> Vec<[i16; 3]> {
        vec![v; n]
    }

    /// Standing still, a 0.4 s free fall, an impact, lying on the side.
    fn fall() -> Vec<[i16; 3]> {
        let mut s = hold([60, -980, 150], 50);
        s.extend(hold([0, -150, 100], 10));
        s.push([2800, 1500, 3200]);
        s.extend(hold([-950, 100, -250], 100));
        s
    }

    #[test]
    fn a_fall_in_batches() {
        let (mut w, mut ms) = (Watch::new(), 1000);
        assert_eq!(run(&mut w, &mut ms, &fall()), 1);
    }

    #[test]
    fn standing_and_walking_do_not() {
        let (mut w, mut ms) = (Watch::new(), 1000);
        let mut s = hold([60, -980, 150], 100);
        for i in 0..250 {
            let swing = [0, 250, 400, 250, 0, -250, -400, -250][i % 8];
            s.push([60 + swing / 2, -980 + swing, 150]);
        }
        assert_eq!(run(&mut w, &mut ms, &s), 0);
    }

    #[test]
    fn a_repeated_batch_counts_once() {
        let (mut w, mut ms) = (Watch::new(), 1000);
        let s = fall();
        let mut n = 0;
        for chunk in s.chunks(5) {
            let b = batch(ms, chunk);
            n += usize::from(w.batch(&b));
            n += usize::from(w.batch(&b));
            ms += 200;
        }
        assert_eq!(n, 1);
    }

    #[test]
    fn a_gap_drops_a_fall_in_progress() {
        let (mut w, mut ms) = (Watch::new(), 1000);
        let s = fall();
        // the free fall, then the batches stop for 5 s (no samples), then the impact and lying still
        assert_eq!(run(&mut w, &mut ms, &s[..60]), 0);
        ms += 5000;
        assert_eq!(run(&mut w, &mut ms, &s[60..]), 0);
    }

    #[test]
    fn quiet_after_a_fall() {
        let (mut w, mut ms) = (Watch::new(), 1000);
        assert_eq!(run(&mut w, &mut ms, &fall()), 1);
        assert_eq!(run(&mut w, &mut ms, &fall()), 0, "a second fall within a minute: the app is asking");
        ms += QUIET_MS;
        assert_eq!(run(&mut w, &mut ms, &fall()), 1);
    }

    #[test]
    fn quiet_across_the_clock_wrap() {
        let (mut w, mut ms) = (Watch::new(), u32::MAX - 30_000);
        assert_eq!(run(&mut w, &mut ms, &fall()), 1);
        assert_eq!(run(&mut w, &mut ms, &fall()), 0);
    }

    #[test]
    fn only_accelerometer_batches() {
        let mut raw = [0u8; motion::DESC_LEN];
        raw[..4].copy_from_slice(&0x0028_0100u32.to_le_bytes());
        raw[4..8].copy_from_slice(&(6u32 | 5 << 16).to_le_bytes());
        raw[8..12].copy_from_slice(&0x2FF1_87CAu32.to_le_bytes());
        assert!(accel_desc(0, &raw).is_some());
        assert!(accel_desc(2, &raw).is_none());
        assert!(accel_desc(0, &[0; motion::DESC_LEN]).is_none());
    }

    #[test]
    fn slot_mark() {
        let mut image = [0u8; 32];
        image[8..15].copy_from_slice(&SLOT_MARK);
        assert_eq!(set_slot(&mut image, 3), Some(()));
        assert_eq!(image[15], 4);
        assert_eq!(set_slot(&mut [0u8; 32], 3), None, "no mark");
        image[20..27].copy_from_slice(&SLOT_MARK);
        assert_eq!(set_slot(&mut image, 3), None, "two marks");
        let mut end = [0u8; 7];
        end.copy_from_slice(&SLOT_MARK);
        assert_eq!(set_slot(&mut end, 0), None, "no byte after the mark");
    }

    #[test]
    fn the_ui_message() {
        let m = ui_msg(0x3871_0001);
        assert_eq!(m.len(), 0x14);
        assert_eq!(m[2], 0x7E);
        assert!(!(3..=9).contains(&m[2]), "ui_service would handle it");
        assert_eq!(&m[0xC..0x10], &0x3871_0001u32.to_le_bytes());
    }
}
