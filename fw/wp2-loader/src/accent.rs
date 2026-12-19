//! ACCENT service: the active watch face and its accent color for apps, and the user's watch-wide accent
//! (docs/accent-color.md). UI thread, like storage:: the app thread waits in `lv::submit` while this runs.
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering};
use wp2_core::accent::{self, Effective, Face, Saved};
use wp2_core::wfguard::Device;

use crate::plat::fs;

/// WfmPara, the stock's face list in RAM (docs/recon.md, "Watch face boot guard"), per model.
const DEVICE: Device = if cfg!(feature = "wp3") { wp2_core::wfguard::WP3 } else { wp2_core::wfguard::WP2 };
const MODEL: u8 = cfg!(feature = "wp3") as u8;

/// The user's setting, read from NAND once; `UNREAD` until then.
const UNREAD: u8 = 0xFF;
static CHOICE: AtomicU8 = AtomicU8::new(UNREAD);
static HAS_CUSTOM: AtomicBool = AtomicBool::new(false);
static CUSTOM: AtomicU16 = AtomicU16::new(0);

fn remember(s: Saved) {
    CUSTOM.store(s.custom.unwrap_or(0), Ordering::Relaxed);
    HAS_CUSTOM.store(s.custom.is_some(), Ordering::Relaxed);
    CHOICE.store(s.choice, Ordering::Relaxed);
}

fn face() -> Option<Face> {
    let raw = unsafe { core::slice::from_raw_parts(DEVICE.para as *const u8, DEVICE.para_size) };
    Face::parse(raw)
}

/// The saved setting: follow the face, nothing custom, when there is no file or it is damaged.
pub fn saved() -> Saved {
    let c = CHOICE.load(Ordering::Relaxed);
    if c != UNREAD {
        let custom = HAS_CUSTOM.load(Ordering::Relaxed).then(|| CUSTOM.load(Ordering::Relaxed));
        return Saved { choice: c, custom };
    }
    let mut f: fs::File = [0; 0x2C];
    // one byte more than a version 2 file, so a longer (foreign) file reads as damaged
    let mut raw = [0u8; accent::SETTING_BYTES + 1];
    let mut s = Saved::default();
    if fs::open(&mut f, accent::SETTING_PATH, fs::READ) >= 0 {
        let n = fs::read(&mut f, &mut raw);
        if n > 0 {
            s = accent::decode_setting(&raw[..n as usize]);
        }
        fs::close(&mut f);
    }
    remember(s);
    s
}

/// Saves the setting: a new file, then renamed over the old one, as `svc::save`. Following the face with no custom
/// color saved deletes the file.
fn save(s: Saved) -> i32 {
    fs::unlink(accent::SETTING_NEW);
    if s == Saved::default() {
        fs::unlink(accent::SETTING_PATH);
        remember(s);
        return 0;
    }
    let mut f: fs::File = [0; 0x2C];
    if fs::open(&mut f, accent::SETTING_NEW, fs::WRITE | fs::CREATE) < 0 {
        return -5;
    }
    let ok = fs::write(&mut f, &accent::encode_setting(s)) == accent::SETTING_BYTES as i32;
    if fs::close(&mut f) < 0 || !ok {
        fs::unlink(accent::SETTING_NEW);
        return -5;
    }
    fs::unlink(accent::SETTING_PATH);
    if fs::rename(accent::SETTING_NEW, accent::SETTING_PATH) < 0 {
        return -5;
    }
    remember(s);
    0
}

/// The accent to draw now (the loader's own menu title uses it too).
pub fn effective() -> Effective {
    Effective::new(saved(), MODEL, face().as_ref())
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
        accent::OP_SET | accent::OP_CUSTOM => {
            let old = saved();
            let new = if op == accent::OP_CUSTOM {
                Saved { choice: accent::CUSTOM, custom: Some(index) }
            } else {
                // Custom goes back to the saved color; with none saved there is nothing to choose
                if index as u8 == accent::CUSTOM && old.custom.is_none() {
                    return -2;
                }
                Saved { choice: index as u8, ..old }
            };
            if new != old {
                let rc = save(new);
                if rc < 0 {
                    return rc;
                }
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
