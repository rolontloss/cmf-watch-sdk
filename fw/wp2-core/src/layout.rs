use crate::chan::Ring;

pub const VIEW_ID: u16 = 0xF0;
// App slots (`StubRam::slots`): a stub before 8 takes 0..7, stubs 8..25 take 0..15 (files 0..F), and from its
// model's `slots_stub` a model has its own count (`Model::app_slots`): 24 on the Watch 3 Pro from stub 26 and on the
// Watch Pro 2 from stub 29 (files G..K, N..P for 16..23, `slot_name`). SLOTS_MAX bounds every model: array sizes and the shared package and protocol checks; each
// stub refuses a slot past its own count (`proto::parse`).
pub const SLOTS_OLD: u8 = 8;
pub const SLOTS_STUB8: u8 = 16;
pub const SLOTS_MAX: u8 = 24;
// the first stub whose slot count is a model's (`StubRam::slots`, `Model::slots_stub`: 26 Watch 3 Pro, 29 Watch Pro 2)
pub const STUB_MODEL_SLOTS: u32 = 26;
pub const LOADER_SLOT: u8 = 0xFF;
// StubRam.launch | this: started from a row of the stock app list, the loader pops back there when the app ends
pub const LAUNCH_BACK: u8 = 0x80;
// StubRam.launch | this: a long press on that row: the loader shows the app's action sheet instead of starting it
pub const LAUNCH_SHEET: u8 = 0x40;
// StubRam.launch: start the shell (SHELL_SLOT) instead of a menu row (no LAUNCH_BACK or LAUNCH_SHEET bit, no slot + 1)
pub const LAUNCH_SHELL: u8 = 0x3F;
// StubRam.launch: the "Double press" row in the stock Settings (stub 25): the loader shows its app picker
pub const LAUNCH_PICK: u8 = 0x3E;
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
// 20 was never released
// 21 = Watch 3 Pro: a row per installed app first in the stock app list (firmwares/fmc/wp3-stub applist.rs); the
//      Watch Pro 2 stub is unchanged
// 22..24 are left to open changes (Watch 3 Pro widgets and pages; the code widget)
// 25 = a double press of the crown starts a picked app (DOUBLE_PATH, fw/wp2-stub/src/key.rs), picked in the
//      "Double press" row of the stock Settings (fw/wp2-stub/src/settings.rs); stub header version 12
// 26 = the slot count is the model's (`Model::app_slots`): 24 on the Watch 3 Pro (16..23 in files G..K, N..P), still
//      16 on the Watch Pro 2
// 27 = an app as the watch face: the clock view's presenter is the stub's (view.rs wp2_face_presenter), which runs
//      the loader with the app in /NAND:/wp2apps/face (FACE_PATH) or the stock face; its always-on display
//      (view.rs wp2_aod); stub header version 13
// 28 = alarms for apps (fw/wp2-stub/src/alarm.rs, StubRam.alarm); the Watch 3 Pro stub is unchanged
// 29 = 24 app slots on the Watch Pro 2 too: pages on views 0xF8..0x10F, PUSH for 16..23 (StubRam::push_at_hi)
// 30 = built-in emoji: with no pack installed the reader gets the firmware's own font from flash (emoji_rom,
//      docs/emoji.md); stub header version 14
// 31 = BLE disconnect alert: a buzz and a notification when the phone goes, for the owner who turned it on in the
//      disconn-alert app (its file /NAND:/wp2apps/<slot>_d_on, ble.rs), not under do-not-disturb; stub header version 15
// 32 = Watch 3 Pro widget cards and app pages: the app widget (wgt_reg 0x18 in a relocated table), page views
//      0x151 + slot, PUSH for all 24 slots, long press in the stock app list opens the loader's sheet; the Watch Pro 2
//      stub is unchanged
// 33 = Cinder: page dots at 6 o'clock while the face's pages move and 2 s after (fw/wp2-stub/src/dots.rs), stub header
//      version 16. Every firmware: emoji packs are gone, EMOJI_SLOT answers BadRequest and a pack left on the watch is
//      deleted at boot (emoji.rs)
// 34 = iOS ANCS & stock notification fixes: UTF-8 safe title/body copy, body offset fix, multi-chunk title
//      overwrite guard, ANCS attribute length clamping and multi-packet reassembly (msg.rs); stub header version 17
// 35 = the `code` widget record (widget.rs T_CODE): a card in the app's own two colours with a square code (a QR)
//      and its lines, on both watches; Watch 3 Pro: the full-size app widget (wgt_reg 0x19, 374x374, a card of its
//      own) for apps that declare `F_WIDGET_FULL`, where a `code` record is a round card; stub header version 6
// 36 = iPhone notifications closer to the phone's own (docs/notifications.md, wp2-core notice.rs): the icon pack in
//      ICON_SLOT, the seen list (/NAND:/wp2apps/apps.seen, proto SEEN), the popup's app line, subtitle, whole message
//      and action buttons; Watch 3 Pro only, stub header version 8
// 37 = Watch 3 Pro: one accent for the whole watch (docs/accent-color.md, "One setting"). The stub keeps the accent
//      setting in StubRam (accent_*), draws the stock UI's accent (the 75 uses of orange 0xFA23 the patch repoints)
//      in it, and a color picked in the stock face editor makes the setting follow the face; the loader writes the
//      nearest face color when the user picks an accent. Stub header version 9; the Watch Pro 2 stub is unchanged
pub const STUB_VERSION: u32 = 37;
// this build's stub takes every model's slot count
const _: () = assert!(STUB_VERSION >= crate::model::WP2.slots_stub && STUB_VERSION >= crate::model::WP3.slots_stub);
/// the Watch 3 Pro's first stub with widget cards and app pages (the loader's sheet offers them from this one on)
pub const STUB_WP3_CARDS: u32 = 32;
// INFO for this slot answers the stub's version instead of a package header; an older stub answers BadRequest
pub const STUB_SLOT: u8 = 0xFE;
// the emoji pack of stubs 15..32, /NAND:/wp2apps/M.pkg: refused now, and the file deleted at boot. Not to be reused: an
// old host may still send a pack to it
pub const EMOJI_SLOT: u8 = 0xFD;
// the figOS shell, /NAND:/wp2apps/S.pkg: a KIND_SHELL package the loader starts in place of the face
pub const SHELL_SLOT: u8 = 0xFC;
pub const SHELL_SIZE: u32 = 0x40_0000;
// a figOS app on its way in (KIND_WASM, a figOS firmware only), /NAND:/wp2apps/W.pkg: figOS installs it and deletes it
pub const WASM_SLOT: u8 = 0xFB;
// stub 36: BEGIN/DELETE for this slot install or remove the notification icon pack, /NAND:/wp2apps/T.pkg (notice.rs);
// 0xFA is taken by another change (the volume slot)
pub const ICON_SLOT: u8 = 0xF9;
// stub 36: the ANCS app ids the watch has seen (notice::Seen), read by the phone with proto SEEN
pub const SEEN_PATH: &[u8] = b"/NAND:/wp2apps/apps.seen\0";
/// stub 36: who decides which apps notify. Absent: every app (the stub opens the stock per-app mask for each
/// notification, so no phone app is needed). A first byte `p`: the mask a phone app wrote, as stock.
pub const NOTIFY_PATH: &[u8] = b"/NAND:/wp2apps/notify.cfg\0";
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

// stub 25: the app a double press of the crown starts: its slot, then its shown name (NUL-terminated, up to 24 bytes).
// Written by the loader's picker, read by the stub on the second press (key.rs: the slot) and by the Settings row
// (settings.rs: the name); no file = the stock's two presses
pub const DOUBLE_PATH: &[u8] = b"/NAND:/wp2apps/dbl.cfg\0";

// The one character that names a slot's files: 0..9, A..F for 0..15 (as before stub 26), G..K, N..P for 16..23 (L is
// the loader, M the old emoji pack); `_` for anything else, which no stub installs (`proto::parse`).
pub const SLOT_NAMES: &[u8; SLOTS_MAX as usize] = b"0123456789ABCDEFGHIJKNOP";

pub fn slot_name(slot: u8) -> u8 {
    match slot {
        LOADER_SLOT => b'L',
        EMOJI_SLOT => b'M',
        SHELL_SLOT => b'S',
        WASM_SLOT => b'W',
        ICON_SLOT => b'T',
        _ => SLOT_NAMES.get(usize::from(slot)).copied().unwrap_or(b'_'),
    }
}

/// The app slot a file name character stands for (`slot_name`'s inverse for 0..SLOTS_MAX).
pub fn name_slot(c: u8) -> Option<u8> {
    SLOT_NAMES.iter().position(|&n| n == c).map(|i| i as u8)
}

// the app that is the watch face (`app_features!(FACE)`, "Watch face"): one byte, its slot; no file = the stock face.
// Written by the loader's Apps menu, read by the stub when the face view is laid out
pub const FACE_PATH: &[u8] = b"/NAND:/wp2apps/face\0";

// not inlined: the stub has a fixed 0x3000 bytes and calls it from many places
#[inline(never)]
fn file_path(slot: u8, ext: &[u8; 3]) -> [u8; 24] {
    let mut path = [0u8; 24];
    // hex: 0..7 keep the names of stubs before 8
    let name = slot_name(slot);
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
    // stub 8, PUSH: millis() | 1 of the last write per slot, [widget, blob]; 0 = none since boot. Slots 16..23 are in
    // push_at_hi, at the end, so no field moves
    pub push_at: [[u32; 2]; SLOTS_STUB8 as usize],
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
    // 1 while the screen sleeps into the always-on display figOS (its stub's AOD hook) or the face app (stub 27, the
    // face presenter at SUSPEND, view.rs wp2_aod) draws; the late-resume hook wfproc.rs wp2_wake clears it
    pub aod: u8,
    // stub 25: millis() | 1 of the last crown press the launcher got, 0 = none (fw/wp2-stub/src/key.rs)
    pub press_at: u32,
    // stub 25: the Settings row's subtitle, the picked app's name or "Off" (fw/wp2-stub/src/settings.rs)
    pub pick_name: [u8; 25],
    // stub 27: the app that is the watch face while the clock view (16) lives, from FACE_PATH at its PRELOAD; NO_FACE
    // = the stock face. The loader takes the slot from here when it runs in view 16 (cards.rs face_slot)
    pub face_app: u8,
    // stub 28 (fw/wp2-stub/src/alarm.rs): its `extern "C" fn(slot, delay_ms)`, 0 on the Watch 3 Pro; alarm::due times
    // per slot; when the screen's hold ends
    pub alarm: u32,
    pub alarms: [u32; SLOTS_MAX as usize],
    pub alarm_light: u32,
    // a bit per slot: due and not handed to its app yet; the user was told while another app ran (the loader)
    pub alarm_due: core::sync::atomic::AtomicU32,
    pub alarm_told: core::sync::atomic::AtomicU32,
    // stub 29: push_at for slots 16..23
    pub push_at_hi: [[u32; 2]; (SLOTS_MAX - SLOTS_STUB8) as usize],
    // stub 31: tick (ms | 1) of the last BLE disconnect alert, for 4-second debounce across the 3 hooks (ble.rs)
    pub disconn_tick: u32,
    // stub 32: bumped after every write of a `.wgt` record (the stub's PUSH, the loader's save_widget). The Watch 3
    // Pro keeps a card view alive across swipes to the face and back, so its card redraws on a change (update, 1 s)
    pub widget_generation: u32,
    // stub 33: Cinder's page dots (fw/wp2-stub/src/dots.rs): when they show, their lv_timer, the block
    // with two graphic buffers (drawn into in turn) and the dots::mask for `dots_n` pages, 1 = they are on the panel
    pub dots: crate::dots::Show,
    pub dots_timer: u32,
    pub dots_block: u32,
    pub dots_n: u8,
    pub dots_turn: u8,
    pub dots_drawn: u8,
    // Watch 3 Pro goal buzz (stub header version 5, goal.rs): the type 5 widget states that opted in, the rhythm's
    // lv_timer, the tick clock (ms) at the tap and the strength last sent to the chip. Zeroed at boot like the rest
    pub goal_widgets: [u32; crate::goal::WIDGETS],
    pub goal_timer: u32,
    pub goal_start: u32,
    pub goal_sent: u8,
    // stub 36 (Watch 3 Pro, notice.rs): the notifications' state block in ResFbHeap (0 until the first ANCS request)
    pub notice: u32,
    // stub 37 (Watch 3 Pro): the user's accent setting (/NAND:/wp2apps/accent.cfg) as the stub read it at boot,
    // ACCENT_MAGIC once set. The stub draws the stock UI's accent from it on every use, and the loader reads and
    // writes the setting here instead of keeping its own copy, so both always agree (StubRam::accent)
    pub accent_magic: u32,
    pub accent_choice: u8,
    pub accent_has_custom: u8,
    pub accent_custom: u16,
}

pub const NO_FACE: u8 = 0xFF;

pub const VERSION_MAGIC: u32 = 0x5653_5057; // "WPSV"

impl StubRam {
    // PUSH's [widget, blob] times of `slot` (0..SLOTS_MAX)
    pub fn push_at(&mut self, slot: u8) -> &mut [u32; 2] {
        let s = usize::from(slot);
        if s < SLOTS_STUB8 as usize { &mut self.push_at[s] } else { &mut self.push_at_hi[s - SLOTS_STUB8 as usize] }
    }

    // the stub's release as the loader sees it; 0 for any stub before the field (7 and older, all with 8 slots)
    pub fn version(&self) -> u32 {
        if self.version_magic == VERSION_MAGIC { self.stub_version } else { 0 }
    }

    // app slots the running stub installs and loads on `model`
    pub fn slots(&self, model: &crate::model::Model) -> u8 {
        match self.version() {
            v if v >= model.slots_stub => model.app_slots as u8,
            v if v >= 8 => SLOTS_STUB8,
            _ => SLOTS_OLD,
        }
    }
}

pub const KICK_MAGIC: u32 = 0x4B43_494B; // "KICK"
pub const ACCENT_MAGIC: u32 = 0x4341_5057; // "WPAC"

impl StubRam {
    /// The accent setting the stub keeps (stub 37), `None` from an older stub or before the stub read it.
    pub fn accent(&self) -> Option<crate::accent::Saved> {
        (self.accent_magic == ACCENT_MAGIC).then(|| crate::accent::Saved {
            choice: self.accent_choice,
            custom: (self.accent_has_custom == 1).then_some(self.accent_custom),
        })
    }

    pub fn set_accent(&mut self, s: crate::accent::Saved) {
        self.accent_choice = s.choice;
        self.accent_has_custom = s.custom.is_some() as u8;
        self.accent_custom = s.custom.unwrap_or(0);
        self.accent_magic = ACCENT_MAGIC;
    }
}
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
        // stub 28, read by tests/test_alarm_e2e.py
        assert_eq!(offset_of!(StubRam, alarms), 0xC4C);
        // stub 33, read by tests/test_cinder_dots_e2e.py
        assert_eq!((offset_of!(StubRam, dots), offset_of!(StubRam, dots_block)), (0xD00, 0xD14));
        assert!(size_of::<StubRam>() <= 0xE00);
    }

    #[test]
    fn slots_by_stub_version() {
        use crate::model::{WP2, WP3};
        let mut ram: StubRam = unsafe { core::mem::zeroed() };
        ram.stub_version = 8; // garbage without the magic: an older stub
        assert_eq!((ram.version(), ram.slots(&WP2), ram.slots(&WP3)), (0, 8, 8));
        ram.version_magic = VERSION_MAGIC;
        assert_eq!((ram.version(), ram.slots(&WP2), ram.slots(&WP3)), (8, 16, 16));
        ram.stub_version = 7;
        assert_eq!(ram.slots(&WP3), 8);
        for v in [21, 25] {
            ram.stub_version = v; // the rows stub, the double press stub: still 16
            assert_eq!((ram.slots(&WP2), ram.slots(&WP3)), (16, 16));
        }
        ram.stub_version = STUB_MODEL_SLOTS;
        assert_eq!((ram.slots(&WP2), ram.slots(&WP3)), (16, 24));
        ram.stub_version = 29;
        assert_eq!((ram.slots(&WP2), ram.slots(&WP3)), (24, 24));
        assert!(WP2.app_slots <= SLOTS_MAX as u32 && WP3.app_slots <= SLOTS_MAX as u32);
    }

    #[test]
    fn slot_names() {
        // 0..15 keep the names of stubs 8..25; 16..23 never take L (loader), M (emoji), S (shell) or W (a figOS app)
        assert_eq!(&slot_path(15, false)[..21], b"/NAND:/wp2apps/F.pkg\0");
        assert_eq!(&slot_path(16, false)[..21], b"/NAND:/wp2apps/G.pkg\0");
        assert_eq!(&slot_path(20, false)[..21], b"/NAND:/wp2apps/K.pkg\0");
        assert_eq!(&slot_path(21, false)[..21], b"/NAND:/wp2apps/N.pkg\0");
        assert_eq!(&slot_path(23, true)[..21], b"/NAND:/wp2apps/P.tmp\0");
        assert_eq!(slot_name(24), b'_');
        let mut seen = std::collections::HashSet::new();
        for s in (0..SLOTS_MAX).chain([LOADER_SLOT, EMOJI_SLOT, SHELL_SLOT, WASM_SLOT]) {
            assert!(seen.insert(slot_name(s)), "slot {s} shares a name");
        }
        for s in 0..SLOTS_MAX {
            assert_eq!(name_slot(slot_name(s)), Some(s));
        }
        assert_eq!((name_slot(b'L'), name_slot(b'M'), name_slot(b'S'), name_slot(b'W'), name_slot(b'_')), (None, None, None, None, None));
    }

    #[test]
    fn slot_paths() {
        assert_eq!(&slot_path(LOADER_SLOT, false)[..21], b"/NAND:/wp2apps/L.pkg\0");
        assert_eq!(&slot_path(EMOJI_SLOT, false)[..21], b"/NAND:/wp2apps/M.pkg\0");
        assert_eq!(&slot_path(SHELL_SLOT, false)[..21], b"/NAND:/wp2apps/S.pkg\0");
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
