//! ACCENT service: the active watch face and its accent color for apps (docs/abi-1.4.md, "Accent color").
//! UI thread, like storage:: the app thread waits in `lv::submit` while this runs.
use wp2_core::accent::{self, Face};
use wp2_core::wfguard::Device;

/// WfmPara, the stock's face list in RAM (docs/recon.md, "Watch face boot guard"), per model.
const DEVICE: Device = if cfg!(feature = "wp3") { wp2_core::wfguard::WP3 } else { wp2_core::wfguard::WP2 };

/// UI thread; `buf` is the whole ACCENT record in the app block, already range-checked by lv::submit.
pub fn execute(buf: &mut [u8]) -> i32 {
    let Some((op, index)) = accent::request(buf) else { return -22 };
    if op != accent::OP_FACE || index != 0 {
        return -22;
    }
    let raw = unsafe { core::slice::from_raw_parts(DEVICE.para as *const u8, DEVICE.para_size) };
    let out = &mut buf[8..];
    match Face::parse(raw) {
        Some(f) => {
            f.response(out);
            out[accent::MODEL] = cfg!(feature = "wp3").into();
            0
        }
        // not initialised yet: no face list to report
        None => {
            out.fill(0);
            1
        }
    }
}
