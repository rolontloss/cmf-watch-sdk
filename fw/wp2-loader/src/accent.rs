//! ACCENT service: the active watch face and its accent color for apps, and the user's watch-wide accent
//! (docs/accent-color.md). UI thread, like storage:: the app thread waits in `lv::submit` while this runs.
use core::sync::atomic::{AtomicU8, Ordering};
use wp2_core::accent::{self, Effective, Face};
use wp2_core::wfguard::Device;

use crate::plat::fs;

/// WfmPara, the stock's face list in RAM (docs/recon.md, "Watch face boot guard"), per model.
const DEVICE: Device = if cfg!(feature = "wp3") { wp2_core::wfguard::WP3 } else { wp2_core::wfguard::WP2 };
const MODEL: u8 = cfg!(feature = "wp3") as u8;

/// The user's choice, read from NAND once; `UNREAD` until then.
const UNREAD: u8 = 0xFF;
static CHOICE: AtomicU8 = AtomicU8::new(UNREAD);

fn face() -> Option<Face> {
    let raw = unsafe { core::slice::from_raw_parts(DEVICE.para as *const u8, DEVICE.para_size) };
    Face::parse(raw)
}

/// The saved choice: follow the face (0) when there is no file or it is damaged.
pub fn choice() -> u8 {
    let c = CHOICE.load(Ordering::Relaxed);
    if c != UNREAD {
        return c;
    }
    let mut f: fs::File = [0; 0x2C];
    let mut raw = [0u8; accent::SETTING_BYTES];
    let mut c = accent::FOLLOW_FACE;
    if fs::open(&mut f, accent::SETTING_PATH, fs::READ) >= 0 {
        if fs::read_exact(&mut f, &mut raw) {
            c = accent::decode_setting(&raw).unwrap_or(accent::FOLLOW_FACE);
        }
        fs::close(&mut f);
    }
    CHOICE.store(c, Ordering::Relaxed);
    c
}

/// Saves the choice: a new file, then renamed over the old one, as `svc::save`. Follow the face deletes the file.
fn save(c: u8) -> i32 {
    fs::unlink(accent::SETTING_NEW);
    if c == accent::FOLLOW_FACE {
        fs::unlink(accent::SETTING_PATH);
        CHOICE.store(c, Ordering::Relaxed);
        return 0;
    }
    let mut f: fs::File = [0; 0x2C];
    if fs::open(&mut f, accent::SETTING_NEW, fs::WRITE | fs::CREATE) < 0 {
        return -5;
    }
    let ok = fs::write(&mut f, &accent::encode_setting(c)) == accent::SETTING_BYTES as i32;
    if fs::close(&mut f) < 0 || !ok {
        fs::unlink(accent::SETTING_NEW);
        return -5;
    }
    fs::unlink(accent::SETTING_PATH);
    if fs::rename(accent::SETTING_NEW, accent::SETTING_PATH) < 0 {
        return -5;
    }
    CHOICE.store(c, Ordering::Relaxed);
    0
}

/// The accent to draw now (the loader's own menu title uses it too).
pub fn effective() -> Effective {
    Effective::new(choice(), MODEL, face().as_ref())
}

/// UI thread; `buf` is the whole ACCENT record in the app block, already range-checked by lv::submit.
pub fn execute(buf: &mut [u8]) -> i32 {
    let Some((op, index)) = accent::request(buf) else { return -22 };
    if !accent::valid(op, index) {
        return -22;
    }
    let out = &mut buf[8..];
    match op {
        accent::OP_FACE => match face() {
            Some(f) => {
                f.response(out);
                out[accent::MODEL] = MODEL;
                0
            }
            // not initialised yet: no face list to report
            None => {
                out.fill(0);
                1
            }
        },
        accent::OP_GET => {
            effective().response(out);
            0
        }
        accent::OP_SET => {
            let rc = save(index as u8);
            if rc < 0 {
                return rc;
            }
            effective().response(out);
            0
        }
        // OP_COLOR, index range-checked by `valid`
        _ => {
            accent::color_response(index, out);
            0
        }
    }
}
