//! Bench app for a real Watch 3 Pro (1.0.1.77): shows that the GPS receiver answers and hears satellites, with no
//! fix needed. Reads the stock parser's own cells. Never reads, shows or sends a position. Not for release.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use cmf_wp2_app::lv::{Align, Batch, Class, LvError, Obj, Prop, ROOT};
    use cmf_wp2_app::stock::{self, ACCENT, GREY};
    use cmf_wp2_app::{Api, BUTTON};

    cmf_wp2_app::entry!(main);

    /// Nonzero while the receiver is on.
    const STATE: usize = 0x3808_4D49;
    /// Flags of the delayed work each GGA starts (500 ms); bit 3 = waiting to run.
    const WORK_FLAGS: usize = 0x3802_0D10 + 0xC;
    /// The block the stock publishes after each GGA: signal strengths in the first 100 bytes (two lists of 50).
    const BLOCK: usize = 0x3801_13D0;
    const SIGNALS: usize = 100;
    const QUALITY: usize = BLOCK + 0x7C;
    /// 7 once a GGA went through the stock's whole path, 0 after the receiver is turned off.
    const PUBLISHED: usize = BLOCK + 0x90;

    const STEP_MS: u32 = 50;
    const NO_ANSWER_MS: u32 = 60_000;
    const QUIET_MS: u32 = 5_000;

    fn byte(at: usize) -> u8 {
        unsafe { (at as *const u8).read_volatile() }
    }

    fn word(at: usize) -> u32 {
        unsafe { (at as *const u32).read_volatile() }
    }

    fn label(b: &mut Batch, y: i16, color: i32, text: &str) -> Result<Obj, LvError> {
        let l = b.create(Class::Label, ROOT)?;
        b.size(l, 380, 40)?;
        b.style(l, Prop::TextAlign, 0, 2)?;
        b.style(l, Prop::TextColor, 0, color)?;
        b.align(l, Align::TopMid, 0, y)?;
        b.text(l, text)?;
        Ok(l)
    }

    /// Writes `name` and then `n` into `buf`.
    fn text<'a>(buf: &'a mut [u8; 40], name: &str, n: u32) -> &'a str {
        let mut at = name.len();
        buf[..at].copy_from_slice(name.as_bytes());
        let mut scale = 1;
        while n / scale >= 10 {
            scale *= 10;
        }
        while scale > 0 {
            buf[at] = b'0' + (n / scale % 10) as u8;
            at += 1;
            scale /= 10;
        }
        core::str::from_utf8(&buf[..at]).unwrap_or("")
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Seen {
        verdict: &'static str,
        on: bool,
        messages: u32,
        satellites: u32,
        strongest: u32,
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if stock::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let already_on = byte(STATE) != 0;
        let mut build = || -> Result<[Obj; 5], LvError> {
            stock::theme(&mut b)?;
            Ok([
                label(&mut b, 112, ACCENT, "Waiting for GPS")?,
                label(&mut b, 186, 0xFFFF, "Receiver off")?,
                label(&mut b, 232, 0xFFFF, "Messages 0")?,
                label(&mut b, 278, 0xFFFF, "Satellites heard 0")?,
                label(&mut b, 324, GREY, if already_on { "GPS was already on" } else { "" })?,
            ])
        };
        let Ok([verdict, receiver, messages, satellites, signal]) = build() else { return 2 };
        if b.submit(&lv).is_err() {
            return 3;
        }
        api.keep_screen_on(true);
        let mut buf = [0u8; 40];
        let rc = api.gps(true);
        if rc != 0 {
            let _ = b.text(verdict, text(&mut buf, "GPS error ", rc.unsigned_abs())).and_then(|_| b.submit(&lv));
        }
        let (mut now, mut last_message, mut held, mut count) = (0u32, 0u32, 0u32, 0u32);
        let mut waiting = word(WORK_FLAGS) & 8 != 0;
        let mut shown = None;
        loop {
            if let Some(e) = api.event(STEP_MS) {
                if e.kind == BUTTON {
                    return 0;
                }
                // an event cuts the wait short: the next round counts the time
                continue;
            }
            now = now.wrapping_add(STEP_MS);
            let w = word(WORK_FLAGS) & 8 != 0;
            held = if w { held + STEP_MS } else { 0 };
            // a message restarts the wait, so one held past its 500 ms had another message inside it
            if (w && !waiting) || held > 700 {
                count += 1;
                last_message = now;
                held = 0;
            }
            waiting = w;
            if rc != 0 {
                continue;
            }
            let (mut heard, mut strongest) = (0, 0);
            for i in 0..SIGNALS {
                let s = byte(BLOCK + i);
                if s != 0 {
                    heard += 1;
                    strongest = strongest.max(s);
                }
            }
            let answered = count > 0 && word(PUBLISHED) & 0xFFFF == 7;
            let seen = Seen {
                verdict: if count > 0 && now - last_message > QUIET_MS {
                    "GPS went quiet"
                } else if answered && word(QUALITY) != 0 {
                    "Location found"
                } else if answered && heard > 0 {
                    "Hears satellites"
                } else if answered {
                    "GPS chip answers"
                } else if now > NO_ANSWER_MS {
                    "No answer from GPS"
                } else {
                    "Waiting for GPS"
                },
                on: byte(STATE) != 0,
                messages: count,
                satellites: heard,
                strongest: strongest.into(),
            };
            if shown == Some(seen) {
                continue;
            }
            shown = Some(seen);
            let _ = b
                .text(verdict, seen.verdict)
                .and_then(|_| b.text(receiver, if seen.on { "Receiver on" } else { "Receiver off" }))
                .and_then(|_| b.text(messages, text(&mut buf, "Messages ", seen.messages)))
                .and_then(|_| b.text(satellites, text(&mut buf, "Satellites heard ", seen.satellites)))
                .and_then(|_| {
                    if seen.strongest > 0 {
                        b.text(signal, text(&mut buf, "Strongest signal ", seen.strongest))
                    } else {
                        b.text(signal, if already_on { "GPS was already on" } else { "" })
                    }
                })
                .and_then(|_| b.submit(&lv));
        }
    }
}
