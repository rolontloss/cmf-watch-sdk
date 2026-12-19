use crate::chan::Ring;

pub const VIEW_ID: u16 = 0xF0;
// stub 8: 16 slots, 0..F. A stub before 8 takes slots 0..7 only (`slots`).
pub const SLOTS: u8 = 16;
pub const SLOTS_OLD: u8 = 8;
pub const LOADER_SLOT: u8 = 0xFF;
// StubRam.launch | this: started from a row of the stock app list, the loader pops back there when the app ends
pub const LAUNCH_BACK: u8 = 0x80;
// StubRam.launch | this: a long press on that row: the loader shows the app's action sheet instead of starting it
pub const LAUNCH_SHEET: u8 = 0x40;
pub const LOADER_ABI_MINOR: u16 = 3;
// the stub's own release, bumped with every stub change that goes out by OTA. A host reads it with INFO for
// STUB_SLOT (docs/abi-1.4.md, "Stub version"): the watch reports 1.0.0.73 whatever app.bin it runs, so this is the
// only way to tell one patched firmware from another. 1 = every stub before the field was readable. Not the stub
// header's `version`: that one is the header format, which `wp2apps firmware` checks is 1..4 (2 adds
// the watch face guard's hooks, 3 the procedural widget, image and data source hooks, 4 the wake hook).
// 3 = the Apps widget in wgt_reg slot 0x40 (docs/recon.md, "Widget cards")
// 4 = app widgets: 0x40 with param_id slot + 1 shows the app's record and launches it on a tap
// 5 = app pages: views 0xF8 + slot run the loader too, which starts that app (cards.rs)
// 6 = installs into the loader or a page's app while the page is behind the face
// 7 = DELETE of a page's app behind the face takes its page and widgets off the cards
// 8 = 16 app slots (8..15 in files 8.pkg, 9.pkg, A.pkg..F.pkg, pages 0x100..0x107); StubRam.stub_version
// 9 = watch face guard: a face that takes the watch down, booted or picked, gives way to a built-in (wfguard.rs)
// 10 = widget templates: v2 `.wgt` records (`text`, `columns`), widget icons from the package trailer, PUSH kind 00
//     takes v2 records (wp2_core::widget, docs/widget-push.md)
// 11 = LOADER_SIZE 64 -> 128 KiB (docs/abi-1.4.md, "Stub version")
// 12 = Watch 3 Pro faces: widget types 4..7 are drawn, an unknown one is skipped (wfproc.rs), ETC2 images (wfimg.rs),
//      the theme source 0x99 (wfsrc.rs)
// 13 = a type 5 face widget (Briqbot) plays clip 1 again from its first frame on every screen wake (wfproc.rs,
//      StubRam::wakes); stub header version 4
// 14 = Grid View: the Custom Apps icon first in the stock app list's grid style (applist.rs); stub header version 5
// 15 = emoji pack: BEGIN/DELETE of EMOJI_SLOT, the stock text font draws its emoji from M.pkg (docs/emoji.md);
//      stub header version 6
// 16 = a firmware can delete stock apps (Cinder): their views close themselves (view.rs gone_view), the card list
//      drops their widgets and pages (card.rs cards_read); stub header version 7
// 17 = Cinder's interactive back swipe: a right drag from the left edge moves the stock view with the finger
//      (swipe.rs); stub header version 8
// 18 = the previous screen under the back swipe, the page cut to its circle (underlay.rs)
// 19 = Cinder: a new screen opened by a tap slides in from the right over the old one (open.rs); stub header
//      version 9
// 20 = background motion (fall watch): the stub's hook on sensor_service's batch call hands every motion batch to the
//      resident (RESIDENT_SLOT, R.pkg), which the stub loads at boot (resident.rs; WP2 header version 10, Watch 3 Pro
//      header version 4)
pub const STUB_VERSION: u32 = 20;
// INFO for this slot answers the stub's version instead of a package header; an older stub answers BadRequest
pub const STUB_SLOT: u8 = 0xFE;
// stub 15: BEGIN/DELETE for this slot install or remove the emoji pack, /NAND:/wp2apps/M.pkg (docs/emoji.md)
pub const EMOJI_SLOT: u8 = 0xFD;
// stub 20: the resident, /NAND:/wp2apps/R.pkg: a small package of kind KIND_RESIDENT the stub loads into a RES block at
// boot and calls with every motion batch (fall watch, wp2_core::resident). The loader writes it (and R.own, the
// package name of the app that turned it on) when an app turns the watch on, and deletes both when it turns it off
pub const RESIDENT_SLOT: u8 = 0xFC;
// a resident's image budget (it stays loaded from boot on)
pub const RESIDENT_SIZE: u32 = 0x2000;
pub const STUB_RAM: u32 = 0x3871_EEC0;
pub const STUB_RAM_SIZE: u32 = 0x1000;
// stub 11: 128 KiB. A budget, not a reserve: the stub allocates exactly the image from ResFbHeap, and only while the
// loader's view is open. Stubs up to 10 take 64 KiB and refuse a bigger loader (END Invalid).
pub const LOADER_SIZE: u32 = 0x2_0000;
pub const APP_SIZE: u32 = 0x2_0000;
pub const E_BAD: i32 = -2;
pub const E_IO: i32 = -5;
pub const E_NOMEM: i32 = -12;

// /NAND:A..K are read-only mounts; /NAND: is the writable FAT (docs/recon.md)
pub const DIR: &[u8] = b"/NAND:/wp2apps\0";

pub fn slot_path(slot: u8, tmp: bool) -> [u8; 24] {
    file_path(slot, if tmp { b"tmp" } else { b"pkg" })
}

// which app the slot's named files (FILE: N_<name>) belong to: its package name (the loader's owner.rs)
pub fn owner_path(slot: u8) -> [u8; 24] {
    file_path(slot, b"own")
}

// the app's data file (docs/abi-1.1.md, Storage): N.dat, and N.new while a save is in flight
pub fn data_path(slot: u8, new: bool) -> [u8; 24] {
    file_path(slot, if new { b"new" } else { b"dat" })
}

// the app's widget record (docs/app-guide.md, "Widget"): v1 is WIDGET_REC bytes, title at 0, value at WIDGET_TITLE,
// each NUL-terminated; stub 10 also draws v2 records of up to widget::REC_MAX bytes (wp2_core::widget); written by the loader for the app, read by the stub when a card with widget 0x40/(slot + 1) is laid out
pub fn widget_path(slot: u8) -> [u8; 24] {
    file_path(slot, b"wgt")
}
pub const WIDGET_REC: usize = 64;

// stub 8: the blob the phone pushed for the app (PUSH, docs/widget-push.md), raw bytes, at most MSG_MAX; the loader
// hands it to the app as its first host message when it starts
pub fn blob_path(slot: u8) -> [u8; 24] {
    file_path(slot, b"psh")
}
pub const WIDGET_TITLE: usize = 24;

// not inlined: the stub has a fixed 0x3000 bytes and calls it from many places
#[inline(never)]
fn file_path(slot: u8, ext: &[u8; 3]) -> [u8; 24] {
    let mut path = [0u8; 24];
    // hex: 0..7 keep the names of stubs before 8
    let name = match slot {
        LOADER_SLOT => b'L',
        EMOJI_SLOT => b'M',
        RESIDENT_SLOT => b'R',
        _ => b"0123456789ABCDEF"[usize::from(slot & 15)],
    };
    let dir = &DIR[..DIR.len() - 1];
    path[..dir.len()].copy_from_slice(dir);
    path[dir.len()] = b'/';
    path[dir.len() + 1] = name;
    path[dir.len() + 2] = b'.';
    path[dir.len() + 3..dir.len() + 6].copy_from_slice(ext);
    path
}

// loader_state: 0 none, 1 loaded, 2 missing or corrupt, 3 out of memory
#[repr(C)]
pub struct StubRam {
    pub magic: u32,
    pub loader_state: u8,
    pub loader_active: u8,
    pub running_slot: u8,
    pub xfer_state: u8,
    pub xfer_slot: u8,
    // 1: this stub fills the ABI 1.1 fields below (an older stub leaves 0 and never touches them)
    pub api: u8,
    // written by the loader: APP_V11, APP_PAUSED
    pub app_flags: u8,
    // tap on an app widget: slot + 1 to launch when the loader view opens, 0 = just the menu (docs/recon.md,
    // "Widget cards"); set by the stub, taken by the loader at LAYOUT. Was padding: an older loader ignores it
    pub launch: u8,
    pub xfer_size: u32,
    pub xfer_crc: u32,
    pub xfer_written: u32,
    pub file: [u8; 0x2C],
    pub trace_head: u32,
    pub trace: [u32; 32],
    pub scratch: [u8; 0x200],
    pub reply: [u8; 0x220],
    pub loader_block: u32,
    pub loader_size: u32,
    pub app_block: u32,
    pub app_size: u32,
    pub alloc_limit: u32,
    pub loader_entry: u32,
    // the loader load in view 0xF0 has its own file and scratch: `file`/`scratch` belong to the BLE transfer
    pub load_file: [u8; 0x2C],
    pub load_scratch: [u8; 0x200],
    // ABI 1.1 channel: first word of the session key at the last authenticated wp2 frame, 0 = none
    pub host_key: u32,
    pub out_seq: u8,
    pub inbox: Ring,
    pub outbox: Ring,
    // own channel (docs/abi-1.4.md): 1 = the host on this link uses K
    pub chan_mode: u8,
    // 1 = chan_key holds K, read once from NVRAM APP_SECRET
    pub chan_ready: u8,
    pub chan_key: [u8; 16],
    // KICK_MAGIC when `kick` is set: the stub's `extern "C" fn()` that sends queued app messages to a K host now;
    // the loader calls it after the app's send (docs/abi-1.4.md). Not `api`: loader 1.3 needs api == 1, and an
    // older stub leaves these bytes unset, so the magic guards against garbage.
    pub kick_magic: u32,
    pub kick: u32,
    // 1 while a thread runs the stub's frame path (reply buffer, outbox consumer)
    pub busy: core::sync::atomic::AtomicU8,
    // the view the loaded loader belongs to: 0xF0 (menu) or 0xF8 + slot (an app's page, cards.rs). Messages of another
    // view while it is loaded are ignored, so a page left behind cannot delete the instance a later view took over
    pub loader_view: u16,
    // stub 6: 1 while loader_view has focus (msg 7 until 8). A page without it is only behind the face, so an install
    // into the loader or the page's app is taken (ble.rs `busy`)
    pub loader_focus: u8,
    // stub 6: such an install landed; the page's next FOCUS loads the loader again from NAND (view.rs)
    pub reload: u8,
    // stub 8: VERSION_MAGIC when stub_version is set. An older stub zeroes only its shorter StubRam and leaves these
    // bytes unset, so the loader trusts stub_version only behind the magic (as kick_magic)
    pub version_magic: u32,
    pub stub_version: u32,
    // stub 8, PUSH: millis() | 1 of the last write per slot, [widget, blob]; 0 = none since boot
    pub push_at: [[u32; 2]; SLOTS as usize],
    // stub 13: late-resumes since boot (the screen woke up, with AOD or without), counted on the UI thread by the
    // stub's hook on `bl 0x100C286C` (wfproc.rs wp2_wake); a type 5 face widget plays its first clip again on a change
    pub wakes: u32,
    // stub 17: Cinder's interactive back swipe (swipe.rs; fw/wp2-stub/src/swipe.rs): its lv_timer, the dragged view,
    // swipe::State, the finger's start and the view's offset; `backs` counts the back keys it sent (e2e)
    pub swipe_timer: u32,
    pub swipe_view: u16,
    pub swipe_state: u8,
    pub swipe_wait: u8,
    pub swipe_start: i16,
    pub swipe_x: i16,
    pub swipe_backs: u32,
    // stub 18: the stack's previous view, created under the dragged one (underlay.rs)
    pub swipe_under: crate::underlay::Under,
    // stub 19: Cinder's open animation (fw/wp2-stub/src/open.rs): its lv_timer, when the phase started (ms), the
    // phase, `ready` = the loader's app drew its first frame (the loader sets it), the new view, the old one under it
    // (`under.view`) and the opens it finished (e2e)
    pub open_timer: u32,
    pub open_at: u32,
    pub open_state: u8,
    pub open_ready: u8,
    pub open_new: u16,
    pub open_under: crate::underlay::Under,
    pub opens: u32,
    // e2e: the slide's length in ms instead of open.rs SLIDE_MS (0), to catch frames in the middle of it
    pub open_ms: u16,
    // stub 20: the resident (wp2_core::resident): its entry (Thumb bit set) while the background watch is on, 0 off. Set
    // by the stub at boot or by the loader when an app turns the watch on; the stub's motion hook calls it when not 0
    // (this stub zeroes StubRam at boot, so no magic is needed). `resident_block` is its RES block, never freed: a
    // turned-off watch only clears `resident`, so a batch the sensor thread is handing over never runs in freed memory
    pub resident: u32,
    pub resident_block: u32,
    // stub 20: a fall the resident saw, for the loader (UI thread): 1 = pending; `fall_slot` = the app's slot + 1 that
    // turned the watch on (resident.rs SLOT_MARK); `falls` counts them since boot (e2e)
    pub fall: u8,
    pub fall_slot: u8,
    pub _fall_pad: [u8; 2],
    pub falls: u32,
}

pub const VERSION_MAGIC: u32 = 0x5653_5057; // "WPSV"

impl StubRam {
    // the stub's release as the loader sees it; 0 for any stub before the field (7 and older, all with 8 slots)
    pub fn version(&self) -> u32 {
        if self.version_magic == VERSION_MAGIC { self.stub_version } else { 0 }
    }

    // app slots the running stub installs and loads
    pub fn slots(&self) -> u8 {
        if self.version() >= 8 { SLOTS } else { SLOTS_OLD }
    }
}

pub const KICK_MAGIC: u32 = 0x4B43_494B; // "KICK"
pub const APP_V11: u8 = 1;
pub const APP_PAUSED: u8 = 2;

const _: () = assert!(core::mem::size_of::<StubRam>() <= 0xE00);

#[cfg(target_os = "none")]
pub fn stub_ram() -> &'static mut StubRam {
    unsafe { &mut *(STUB_RAM as *mut StubRam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn stub_ram_offsets() {
        assert_eq!(offset_of!(StubRam, trace_head), 0x44);
        assert_eq!(offset_of!(StubRam, loader_block), 0x4E8);
        assert_eq!(offset_of!(StubRam, app_block), 0x4F0);
        assert_eq!(offset_of!(StubRam, alloc_limit), 0x4F8);
        assert_eq!(offset_of!(StubRam, loader_entry), 0x4FC);
        assert_eq!(offset_of!(StubRam, load_file), 0x500);
        assert_eq!(offset_of!(StubRam, load_scratch), 0x52C);
        assert_eq!(offset_of!(StubRam, api), 9);
        assert_eq!(offset_of!(StubRam, launch), 0xB);
        assert_eq!(offset_of!(StubRam, host_key), 0x72C);
        // stub 6, read by tests/test_page_install_e2e.py
        assert_eq!(offset_of!(StubRam, loader_view), 0xB62);
        assert_eq!(offset_of!(StubRam, loader_focus), 0xB64);
        assert_eq!(offset_of!(StubRam, reload), 0xB65);
        // stub 13, read by tests/test_wakeclip_e2e.py
        assert_eq!(offset_of!(StubRam, wakes), 0xBF0);
        // stub 17, read by tests/test_cinder_swipe_e2e.py
        assert_eq!(offset_of!(StubRam, swipe_state), 0xBFA);
        assert_eq!(offset_of!(StubRam, swipe_backs), 0xC00);
        // stub 18, read by tests/test_cinder_swipe_e2e.py
        assert_eq!(offset_of!(StubRam, swipe_under), 0xC04);
        // stub 19, read by tests/test_cinder_open_e2e.py; open_ready is written by the loader
        assert_eq!(offset_of!(StubRam, open_state), 0xC14);
        assert_eq!(offset_of!(StubRam, open_ready), 0xC15);
        assert_eq!(offset_of!(StubRam, opens), 0xC20);
        assert_eq!(offset_of!(StubRam, open_ms), 0xC24);
        // stub 20, read by tests/test_fall_e2e.py
        assert_eq!(offset_of!(StubRam, resident), 0xC28);
        assert_eq!(offset_of!(StubRam, resident_block), 0xC2C);
        assert_eq!(offset_of!(StubRam, fall), 0xC30);
        assert_eq!(offset_of!(StubRam, fall_slot), 0xC31);
        assert_eq!(offset_of!(StubRam, falls), 0xC34);
        assert!(size_of::<StubRam>() <= 0xE00);
    }

    #[test]
    fn slots_by_stub_version() {
        let mut ram: StubRam = unsafe { core::mem::zeroed() };
        ram.stub_version = 8; // garbage without the magic: an older stub
        assert_eq!((ram.version(), ram.slots()), (0, 8));
        ram.version_magic = VERSION_MAGIC;
        assert_eq!((ram.version(), ram.slots()), (8, 16));
        ram.stub_version = 7;
        assert_eq!(ram.slots(), 8);
    }

    #[test]
    fn slot_paths() {
        assert_eq!(&slot_path(LOADER_SLOT, false)[..21], b"/NAND:/wp2apps/L.pkg\0");
        assert_eq!(&slot_path(EMOJI_SLOT, false)[..21], b"/NAND:/wp2apps/M.pkg\0");
        assert_eq!(&slot_path(RESIDENT_SLOT, false)[..21], b"/NAND:/wp2apps/R.pkg\0");
        assert_eq!(&owner_path(RESIDENT_SLOT)[..21], b"/NAND:/wp2apps/R.own\0");
        assert_eq!(&slot_path(3, true)[..21], b"/NAND:/wp2apps/3.tmp\0");
        assert!(slot_path(3, true)[21..].iter().all(|&b| b == 0));
        assert_eq!(&DIR[..], b"/NAND:/wp2apps\0");
        assert_eq!(&data_path(2, false)[..21], b"/NAND:/wp2apps/2.dat\0");
        assert_eq!(&data_path(2, true)[..21], b"/NAND:/wp2apps/2.new\0");
        assert_eq!(&widget_path(7)[..21], b"/NAND:/wp2apps/7.wgt\0");
        assert_eq!(&slot_path(9, false)[..21], b"/NAND:/wp2apps/9.pkg\0");
        assert_eq!(&slot_path(10, false)[..21], b"/NAND:/wp2apps/A.pkg\0");
        assert_eq!(&data_path(15, true)[..21], b"/NAND:/wp2apps/F.new\0");
    }
}
