//! ACCENT service: the active watch face and its accent color for apps, and the user's watch-wide accent
//! (docs/accent-color.md). UI thread, like storage:: the app thread waits in `lv::submit` while this runs.
//! On the Watch 3 Pro a pick here also sets the active face's color, and the FMC stub's face editor hook makes a color
//! picked there the setting's (docs/accent-color.md, "Face and accent together").
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering};
use wp2_core::accent::{self, Effective, Face, Saved};
use wp2_core::stock::{LV_STYLE_ARC_COLOR, LV_STYLE_BG_COLOR, LV_STYLE_BORDER_COLOR, LV_STYLE_OUTLINE_COLOR,
                       LV_STYLE_TEXT_COLOR};
use wp2_core::wfguard::Device;

use crate::plat::HEAP_MODEL;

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
    let s = accent::nand::load(HEAP_MODEL);
    remember(s);
    s
}

/// Saves the setting (`accent::nand::save`: a new file renamed over the old one; Follow face with no custom color saved
/// deletes the file).
fn save(s: Saved) -> i32 {
    let rc = accent::nand::save(HEAP_MODEL, s);
    if rc == 0 {
        remember(s);
    }
    rc
}

/// Ember draws the face's color in a soft tone (`accent::soft`): its build points the stock at its own face colors.
fn ember() -> bool {
    const TABLE: (usize, u32) = accent::FACE_TABLE[MODEL as usize];
    (unsafe { (TABLE.0 as *const u32).read_volatile() }) != TABLE.1
}

/// The accent to draw now (the loader's own menu title uses it too).
pub fn effective() -> Effective {
    let e = Effective::new(saved(), MODEL, face().as_ref());
    if ember() { e.softened() } else { e }
}

/// An app's style value as Ember draws it: the stock orange most apps have written into them is the system's accent
/// there too, in texts, lines, arcs, borders and the filled part of a slider. The fill of an object itself stays: its
/// text is the app's, often white, and would be lost on a soft tone.
pub fn app_color(prop: u32, sel: u32, value: u32) -> u32 {
    const PART: u32 = 0xFF_0000;
    let ink = matches!(prop, LV_STYLE_BORDER_COLOR | LV_STYLE_OUTLINE_COLOR | LV_STYLE_ARC_COLOR | LV_STYLE_TEXT_COLOR);
    if value == accent::STOCK.into() && (ink || prop == LV_STYLE_BG_COLOR && sel & PART != 0) && ember() {
        effective().rgb.into()
    } else {
        value
    }
}

/// A pick of a color (not Follow face) also sets the active face to the nearest of its colors, the way the stock face
/// editor sets it, so face and accent agree. Watch 3 Pro only (`DEVICE.set_color`); a face without a Colour page, or
/// one already showing that color, is left alone, so a repeat pick writes nothing.
fn sync_face(e: &Effective) {
    if e.source == accent::SOURCE_USER && DEVICE.set_color != 0 {
        unsafe { wp2_core::wfguard::set_face_color(&DEVICE, accent::nearest_face_wp3(e.rgb)) };
    }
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
            sync_face(&Effective::new(new, MODEL, face().as_ref()));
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
