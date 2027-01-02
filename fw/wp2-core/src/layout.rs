use crate::chan::Ring;

pub const VIEW_ID: u16 = 0xF0;
// App slots (`StubRam::slots`): a stub before 8 takes 0..7, stubs 8..25 take 0..15 (files 0..F), and from its
// model's `slots24_stub` 24 (files G..K, N..P for 16..23, `slot_name`): the Watch 3 Pro from stub 26, the Watch Pro 2
// from stub 29. From `slots_stub` a model has its own count (`Model::app_slots`): SLOTS_MAX on the Watch 3 Pro from
// stub 71 (files `24`..`127`, decimal, `slot_name`), still 24 on the Watch Pro 2. SLOTS_MAX bounds every model:
// array sizes and the shared package and protocol checks; each stub refuses a slot past its own count
// (`proto::parse`). Past slot 30 an app's launch goes through Wp3Ram::launch_app (LAUNCH_WIDE); slot masks are u128 in
// the loader, so 128 is the most; the two app lists keep a few pooled rows, so the LVGL heap has room there too
// (docs/recon.md "Watch 3 Pro (1.0.1.77): 128 app slots").
pub const SLOTS_OLD: u8 = 8;
pub const SLOTS_STUB8: u8 = 16;
pub const SLOTS_24: u8 = 24;
pub const SLOTS_MAX: u8 = 128;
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
// StubRam.launch: the "Hidden apps" row in the stock Settings (stub 43): the loader lists the hidden apps
pub const LAUNCH_HIDDEN: u8 = 0x3D;
// StubRam.launch: "Custom" in the stock's Haptic (stub 54): the loader shows its screen
pub const LAUNCH_VIBRATION: u8 = 0x3C;
// StubRam.launch (stub 43): LAUNCH_STOCK + i stands for stock app i (0..24) where an app has its slot + 1; only with
// LAUNCH_BACK | LAUNCH_SHEET, a long press on its row. Past every slot + 1 the byte holds, before the codes above
pub const LAUNCH_STOCK: u8 = 0x20;
// StubRam.launch (stub 71, Watch 3 Pro): the app is the one in Wp3Ram::launch_app (its slot + 1), for slots past
// LAUNCH_STOCK - 2 (`StubRam::launch_app`). With LAUNCH_BACK / LAUNCH_SHEET as for a slot + 1
pub const LAUNCH_WIDE: u8 = 0x3B;
const _: () = assert!(LAUNCH_STOCK > SLOTS_24 && LAUNCH_STOCK + crate::hidden::ROWS <= LAUNCH_WIDE);
const _: () = assert!(LAUNCH_WIDE < LAUNCH_VIBRATION && SLOTS_MAX as u32 <= 128 && SLOTS_MAX < ICON_SLOT, "u128 masks");
const _: () = assert!(LAUNCH_STOCK + crate::hidden::ROWS <= LAUNCH_VIBRATION);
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
// 35 = a face app and an app page side by side: of the two the view in focus has the loader (cards.rs turn); before,
//      the page took it for good and the face stayed black
// 36 = notifications: an archive and a vibration per app for the app that asks (fw/wp2-stub/src/notes.rs); a double
//      press also does an action (DOUBLE_ACTIONS, key.rs) and tells the app it starts (StubRam.shortcut); stub header
//      version 18; the Watch 3 Pro stub is unchanged
// 37 = Ember's /NAND2: (res_e past its SDFS, fw/wp2-stub/src/nand2.rs), made at the first boot: the app slots' files move
//      to /NAND2:/wp2apps (StubRam::volume, apps_dir), the App Loader comes with the firmware; INFO of VOLUME_SLOT
// 38 = BEGIN into the loader or the app of a face or page in view is no longer BUSY: the stock's upgrade screen covers
//      it until the install ends (fw/wp2-stub/src/update.rs); the Watch 3 Pro stub is unchanged
// 39 = both: 37 was Ember's alone, 38 every other firmware's without `volume`
// 40 = Cinder and Ember: Blood Oxygen, Active Score, Sleep and Stress are back
// 41 = Ember on the Watch 3 Pro (firmwares/ember/wp3-stub, header version 0x10); the other stubs are as in 40
// 42 was a draft of 44 that ran the heap out: its screens' copies did not go when the stock needed the memory
// 43 = Cinder and Ember: a long press on a stock app hides it from the app list (hidden.rs), "Hidden apps" in the stock
//      Settings brings it back; no new hook
// 44 = Cinder, Ember: screens slide in and out on the composer (fw/wp2-stub/src/fx.rs, StubRam::fx), with a copy of the
//      screen they leave; stub header version 22
// 45 = Watch Pro 2: the phone sees the watch's real battery and that it charges (bat.rs, header version 23), and a
//      pushed widget record shows on a card that is already laid out (card.rs `update`), an app's alarm outlives a
//      reboot and opens its app once another one that ran is gone (alarm.rs). Both watches: a restart later
//      than SURVIVED_MS after the face came up does not count against it (wfguard.rs). Cinder, Ember: the stock
//      Stopwatch, Timers and Alarms are back in the list
// 46 = Watch Pro 2: ongoing activities, a chip on the watch face for what an app left running (fw/wp2-stub/src/ongoing.rs,
//      StubRam.ongoing); no new hook
// 47 = Ember: our player in place of the stock music screen (music.rs, header version 24; 0x11 on the Watch 3 Pro)
// 48 = Cinder and Ember: installed apps hide from the app list as the stock ones do (hidden.rs); the loader offers it
//      from STUB_HIDE_APPS on. Ember: the stock Phone Call is back, on the Watch Pro 2 Exercise and its records too
// 49 = Ember: the activity rings in the Apple Watch's colors (accent.rs, RINGS in src/wp2apps/firmware.py); no new hook
// 50 = Ember on the Watch Pro 2: the Watch 3 Pro's Activity rings in place of the stock screen (activity.rs, header
//      version 25)
// 51 = Ember on the Watch Pro 2: the icons of the app list and Settings after figOS's (fw/icons, accent.rs); no new hook
// 52 = Ember, both watches: the clock of the quick settings follows the watch's 12-hour setting (shade.rs); no new hook
// 53 = Ember, both watches: the battery icon of the quick settings follows the charge (shade.rs); no new hook
// 54 = Watch Pro 2: "Custom" in the stock's Haptic (vibration.rs, StubRam.vibration, header version 26). Ember on
//      it: the charging screen by @krtkygpta (charge.rs). Ember, both watches: a color picked in the face editor puts
//      the accent back to the face's (accent.rs; header version 0x12 on the Watch 3 Pro)
// 55 = Cinder, Ember: the slides and zooms run on springs, a slide goes on at the finger's speed (wp2_core::fx); no new
//      hook
// 56 = Ember, both watches: a color chosen in the Accent app is drawn as it is, only the face's is soft (accent.rs); no
//      new hook
// 57 = Cinder, Ember: a screen under the finger is cut to its circle band by band, right before the panel reads it (fx.rs
//      wp2_de), and follows evenly; the stock's sheets and pages go on from the finger's speed on a spring (swipe.rs, header
//      version 27)
// 58 = every firmware brings its App Loader: FMC on both watches and Ember on the Watch 3 Pro have it at the end of
//      app.bin and put it over an older one at boot (bundled.rs); no new hook. A host reads "the firmware has its own
//      loader" from this number on
// 59 = Watch Pro 2: an app, the stock Heart Rate and every sport measure the heart rate in a sport's mode of the stock's
//      algorithm, not in the one for rest (heart.rs, header version 28)
// 60 = Ember on the Watch Pro 2: the app list and Grid icons picked in Settings > Icon type (fw/icons/mine
//      after Hugeicons, fw/icons/apps after figOS's, or the stock's; StubRam.icon_type), read with the accent
//      in accent.rs `load`; no file = figOS's, as before. No new hook
// 61 is not used
// 62 = Ember and Cinder on the Watch Pro 2: Settings > Continuous tracking keeps the heart rate sensor on and records
//      its raw samples (ppg.rs, TRACK_PATH, INFO of PPG_SLOT, header version 29)
// 63 = Ember and Cinder on the Watch Pro 2: many pieces of the recording per request, and the stock's own sleep and stress
//      records (ppg.rs `read`, proto::DAY). No new hook
// 64 = Ember and Cinder on the Watch Pro 2: Continuous tracking brings the stock's background checks of the heart rate,
//      SpO2 and stress with it (ppg.rs `checks`). No new hook
// 65 = Ember and Cinder on the Watch Pro 2: today's activity, its goals and SpO2 after the sleep and stress (ppg.rs
//      RECORDS), and a host sets the goals (proto::PpgOp::Goals). No new hook
// 66 = Watch 3 Pro: a crown click back the other way right after a finger scroll is no longer lost (crown.rs);
//      stub header version 6
// 67 = iPhone notifications closer to the phone's own (docs/notifications.md, wp2-core notice.rs): the icon pack in
//      ICON_SLOT, the seen list (/NAND:/wp2apps/apps.seen, proto SEEN), the popup's app line, subtitle, whole message
//      and action buttons; Watch 3 Pro only, stub header version 7
// 68 = Watch 3 Pro: face and accent together (docs/accent-color.md, "Face and accent together"): a color picked in the
//      stock face editor makes the accent setting follow the face (firmwares/fmc/wp3-stub accent.rs); stub header
//      version 8. The loader sets the face's color when the user picks an accent. The Watch Pro 2 stub is unchanged
// 69 = Watch 3 Pro: several app pages next to the face, one app at a time (docs/app-guide.md "Page"). The page in view
//      takes the loader at its FOCUS (firmwares/fmc/wp3-stub menu.rs), the others show the app's name until then;
//      the loader's "Add page" keeps the pages already there (cards::toggle_page `several`). No stub header change;
//      the Watch Pro 2 stub is unchanged
// 70 = Watch 3 Pro: the app pages apart from the stock card list (wp2-core pagelist.rs, /NAND:/wp2apps/pages), one per
//      app slot at most, so six stock cards, a widget card and every page fit. The stub's card-list hook adds them
//      after the stock entries at the pager's layout (firmwares/fmc/wp3-stub pager.rs); proto PAGES gets and sets them.
//      Stub header version 9; the Watch Pro 2 stub is unchanged
// 71 = Watch 3 Pro: 128 app slots (`Model::app_slots`, files `24`..`127`, pages 0x169..0x1D0, PUSH clocks of 24..127 in
//      a RES block at Wp3Ram.push_top, launches past slot 30 as LAUNCH_WIDE + Wp3Ram.launch_app); the order table has 128 fields and
//      ORDEREND (wp2-core order.rs), and a 24-field table still reads. No stub header change; the Watch Pro 2 stub is
//      unchanged (24)
// 72 = the `code` widget record (widget.rs T_CODE): a card in the app's own two colors with a square code (a QR)
//      and its lines, on both watches
pub const STUB_VERSION: u32 = 72;
pub const STUB_HIDE_APPS: u32 = 48;

/// This stub has StubRam::volume (in 38 the byte is not cleared).
pub fn has_volume(version: u32) -> bool {
    version == 37 || version >= 39
}
// this build's stub takes every model's slot count
const _: () = assert!(STUB_VERSION >= crate::model::WP2.slots_stub && STUB_VERSION >= crate::model::WP3.slots_stub);
/// the Watch 3 Pro's first stub with widget cards and app pages (the loader's sheet offers them from this one on)
pub const STUB_WP3_CARDS: u32 = 32;
/// the Watch 3 Pro's first stub with several app pages (the loader's "Add page" keeps the others from this one on)
pub const STUB_WP3_PAGES: u32 = 69;
/// the Watch 3 Pro's first stub that keeps the pages apart from the stock card list (`pagelist`, proto PAGES)
pub const STUB_WP3_PAGE_LIST: u32 = 70;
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
// /NAND2:, a FAT volume in res_e (stub nand2.rs): INFO of this slot answers its state (StubRam::volume)
pub const VOLUME_SLOT: u8 = 0xFA;
// stub 67: BEGIN/DELETE for this slot install or remove the notification icon pack, /NAND:/wp2apps/T.pkg (notice.rs)
pub const ICON_SLOT: u8 = 0xF8;
// stub 67: the ANCS app ids the watch has seen (notice::Seen), read by the phone with proto SEEN
pub const SEEN_PATH: &[u8] = b"/NAND:/wp2apps/apps.seen\0";
/// stub 67: who decides which apps notify. Absent: every app (the stub opens the stock per-app mask for each
/// notification, so no phone app is needed). A first byte `p`: the mask a phone app wrote, as stock.
pub const NOTIFY_PATH: &[u8] = b"/NAND:/wp2apps/notify.cfg\0";
// the pulse recorder (stub ppg.rs): INFO of this slot with an op (proto::PpgOp); BadRequest without it
pub const PPG_SLOT: u8 = 0xF9;
pub const STUB_RAM: u32 = 0x3871_EEC0;
pub const STUB_RAM_SIZE: u32 = 0x1000;
/// StubRam.magic, "S2PW"
pub const STUB_MAGIC: u32 = 0x5750_3253;
/// The Watch Pro 2's last words of it, past StubRam (up to 0xE00) and msg.rs's buffer: the subscription to the battery's
/// power state, the stack's struct _bt_gatt_ccc (bat.rs; zeroed at boot)
pub const BAS_CCC_SIZE: u32 = 0x38;
pub const BAS_CCC: u32 = STUB_RAM + STUB_RAM_SIZE - BAS_CCC_SIZE;
/// stub 62: continuous tracking's block (fw/wp2-stub/src/ppg.rs), 0 = off; zeroed at boot
pub const PPG_REC: u32 = BAS_CCC - 4;
// stub 11: 128 KiB. A budget, not a reserve: the stub allocates exactly the image from ResFbHeap, and only while the
// loader's view is open. Stubs up to 10 take 64 KiB and refuse a bigger loader (END Invalid).
pub const LOADER_SIZE: u32 = 0x2_0000;
pub const APP_SIZE: u32 = 0x2_0000;
pub const E_BAD: i32 = -2;
pub const E_IO: i32 = -5;
pub const E_NOMEM: i32 = -12;

// /NAND:A..K are read-only mounts; /NAND: is the writable FAT (docs/recon.md)
pub const DIR: &[u8] = b"/NAND:/wp2apps\0";
// the app slots' files on Ember and Cinder once /NAND2: is mounted; the loader, shell and settings stay in DIR
pub const DIR2: &[u8] = b"/NAND2:/wp2apps\0";
/// StubRam::volume: /NAND2: is mounted and no app slot's file is left on /NAND:
pub const VOLUME_MOUNTED: u8 = 2;

// Each binary says whether this boot keeps the app slots on /NAND2: (the stub's StubRam::volume, read with its
// own model's StubRam; a Watch 3 Pro binary says no)
#[cfg(target_os = "none")]
unsafe extern "Rust" {
    safe fn wp2_apps_nand2() -> bool;
}

/// The directory of a slot's files: DIR2 for an app slot while /NAND2: holds them, else DIR.
pub fn apps_dir(slot: u8) -> &'static [u8] {
    #[cfg(target_os = "none")]
    let nand2 = wp2_apps_nand2();
    #[cfg(not(target_os = "none"))]
    let nand2 = false;
    dir_for(slot, nand2)
}

pub fn dir_for(slot: u8, nand2: bool) -> &'static [u8] {
    if nand2 && slot < SLOTS_MAX { DIR2 } else { DIR }
}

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
// stub 36: DOUBLE_ACTION + i in place of the slot: what the double press does itself (key.rs), by its shown name
pub const DOUBLE_ACTION: u8 = 0x80;
pub const DOUBLE_ACTIONS: [&[u8]; 4] = [b"Flashlight", b"Play / Pause", b"Do not disturb", b"Find my phone"];

// stub 50: the settings of Ember's Activity, one byte of the bits below, no file = 0: the rings in the Apple Watch's
// colors. Written by their screen (fw/wp2-stub/src/activity_menu.rs), read with the accent (accent.rs `load`)
pub const ACTIVITY_ARCS: u32 = 1;
pub const ACTIVITY_ACCENT: u32 = 2;
pub const ACTIVITY_SETTINGS: u32 = ACTIVITY_ARCS | ACTIVITY_ACCENT;
pub const ACTIVITY_PATH: &[u8] = b"/NAND:/wp2apps/rings.cfg\0";

// stub 60: Ember's app-list icons, one byte in StubRam.icon_type and in this file, no file = ICONS_FMC: figOS's Material
// glyphs on dark discs (fw/icons/apps, before stub 60 the only set); ICONS_ACCENT = the Hugeicons glyphs tinted by the
// system accent, its dull dark disc and its saturated light stroke (fw/icons/mine, accent.rs `paint_accent`);
// ICONS_STOCK = the stock's own pictures (the accent repaint still recolors them like any other picture).
// Written by Settings > Icon type (fw/wp2-stub/src/icon_menu.rs), read with the accent (accent.rs `load`). The
// Settings rows' glyphs and our own rows' icons change only with ICONS_STOCK, as with the stock's restored
pub const ICONS_FMC: u8 = 0;
pub const ICONS_ACCENT: u8 = 1;
pub const ICONS_STOCK: u8 = 2;
pub const ICONS_PATH: &[u8] = b"/NAND:/wp2apps/icons.cfg\0";

// stub 62: continuous tracking (fw/wp2-stub/src/ppg.rs), one byte, 1 = on, no file = off
pub const TRACK_PATH: &[u8] = b"/NAND:/wp2apps/track.cfg\0";

/// The name Settings shows for an icon type; anything past ICONS_STOCK reads as the default (ICONS_FMC).
pub fn icon_type_name(t: u8) -> &'static [u8] {
    match t {
        ICONS_ACCENT => b"Accent\0",
        ICONS_STOCK => b"Stock\0",
        _ => b"FMC\0",
    }
}

// The one character that names a slot's files: 0..9, A..F for 0..15 (as before stub 26), G..K, N..P for 16..23 (L is
// the loader, M the old emoji pack, S the shell, T the icon pack, W a figOS app); decimal for 24..127 (stub 71, the
// Watch 3 Pro: `24.pkg`, `127_d_on`); `_` for anything else, which no stub installs (`proto::parse`).
pub const SLOT_NAMES: &[u8; SLOTS_24 as usize] = b"0123456789ABCDEFGHIJKNOP";

// the decimal names of 24..SLOTS_MAX, three bytes each: two digits and a NUL below 100, else three digits
const WIDE_NAMES: [[u8; 3]; (SLOTS_MAX - SLOTS_24) as usize] = {
    let mut t = [[0u8; 3]; (SLOTS_MAX - SLOTS_24) as usize];
    let mut s = SLOTS_24;
    while s < SLOTS_MAX {
        let i = (s - SLOTS_24) as usize;
        t[i] = if s < 100 { [b'0' + s / 10, b'0' + s % 10, 0] } else { [b'0' + s / 100, b'0' + s / 10 % 10, b'0' + s % 10] };
        s += 1;
    }
    t
};

pub fn slot_name(slot: u8) -> &'static [u8] {
    let s = usize::from(slot);
    match slot {
        LOADER_SLOT => b"L",
        EMOJI_SLOT => b"M",
        SHELL_SLOT => b"S",
        WASM_SLOT => b"W",
        ICON_SLOT => b"T",
        _ if slot < SLOTS_24 => &SLOT_NAMES[s..s + 1],
        _ if slot < SLOTS_MAX => &WIDE_NAMES[s - SLOTS_24 as usize][..if slot < 100 { 2 } else { 3 }],
        _ => b"_",
    }
}

/// The app slot a one-character file name stands for (`slot_name`'s inverse for 0..23, the slots of the Watch Pro 2,
/// whose stub and loader parse names); a two-digit name is never taken for one (its second byte is no `.` or `_`).
pub fn name_slot(c: u8) -> Option<u8> {
    SLOT_NAMES.iter().position(|&n| n == c).map(|i| i as u8)
}

// the app that is the watch face (`app_features!(FACE)`, "Watch face"): one byte, its slot; no file = the stock face.
// Written by the loader's Apps menu, read by the stub when the face view is laid out
pub const FACE_PATH: &[u8] = b"/NAND:/wp2apps/face\0";

// not inlined: the stub has a fixed 0x3000 bytes and calls it from many places
#[inline(never)]
fn file_path(slot: u8, ext: &[u8; 3]) -> [u8; 24] {
    file_path_in(apps_dir(slot), slot, ext)
}

/// `<slot>_<name>`, an app's own named file the stub reads (the disconnect alert's `d_on`, the notes' `ncfg`)
pub fn named_path(slot: u8, name: &[u8; 4]) -> [u8; 24] {
    let mut path = file_path(slot, b"   ");
    let at = path.iter().position(|&b| b == b'.').unwrap_or(0);
    path[at] = b'_';
    path[at + 1..at + 5].copy_from_slice(name);
    path
}

pub fn file_path_in(dir: &[u8], slot: u8, ext: &[u8; 3]) -> [u8; 24] {
    let mut path = [0u8; 24];
    // hex: 0..7 keep the names of stubs before 8
    let name = slot_name(slot);
    let dir = &dir[..dir.len() - 1];
    path[..dir.len()].copy_from_slice(dir);
    let at = dir.len() + 1 + name.len();
    path[dir.len()] = b'/';
    path[dir.len() + 1..at].copy_from_slice(name);
    path[at] = b'.';
    path[at + 1..at + 4].copy_from_slice(ext);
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
    // push_at_hi, at the end, and 24.. (the Watch 3 Pro, stub 71) in the RES block at Wp3Ram::push_top, so no field moves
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
    // since stub 50, in the unused lv_timer's place: Ember's Activity (fw/wp2-stub/src/activity.rs), its LVGL root while
    // view 0x79 is laid out, and in its low bits the settings (ACTIVITY_*); then the root of their screen (activity_menu.rs)
    pub activity: u32,
    pub activity_menu: u32,
    pub open_state: u8,
    pub open_ready: u8,
    pub open_new: u16,
    // since stub 54, in open_under's place (stub 19): "Custom" of Haptic, read at boot (fw/wp2-stub/src/vibration.rs),
    // written by the loader's screen
    pub vibration: crate::vibration::Vibration,
    pub opens: u32,
    // e2e: how long a slide may take, ms, instead of fx.rs MAX_MS (0), to catch frames in the middle of it
    pub open_ms: u16,
    // 1 while the screen sleeps into the always-on display figOS (its stub's AOD hook) or the face app (stub 27, the
    // face presenter at SUSPEND, view.rs wp2_aod) draws; the late-resume hook wfproc.rs wp2_wake clears it
    pub aod: u8,
    // stub 25: millis() | 1 of the last crown press the launcher got, 0 = none (fw/wp2-stub/src/key.rs)
    pub press_at: u32,
    // stub 25: the Settings row's subtitle, the picked app's name or "Off" (fw/wp2-stub/src/settings.rs). It had 25 bytes
    // before stub 60, which took the last 5 for the two fields below: what comes after them must not move, the loader
    // and the stub may be of different builds
    pub pick_name: [u8; 20],
    // stub 60 (fw/wp2-stub/src/icon_menu.rs): the Icon type screen's LVGL root while it is laid out; Ember's icons (ICONS_*)
    pub icon_menu: u32,
    pub icon_type: u8,
    // stub 27: the app that is the watch face while the clock view (16) lives, from FACE_PATH at its PRELOAD; NO_FACE
    // = the stock face. The loader takes the slot from here when it runs in view 16 (cards.rs face_slot)
    pub face_app: u8,
    // stub 28 (fw/wp2-stub/src/alarm.rs): its `extern "C" fn(slot, delay_ms)`, 0 on the Watch 3 Pro; alarm::due times
    // per slot; when the screen's hold ends
    pub alarm: u32,
    // SLOTS_24: the Watch Pro 2's slots (the Watch 3 Pro has no alarms); fixed, so the fields after it stay put
    pub alarms: [u32; SLOTS_24 as usize],
    pub alarm_light: u32,
    // a bit per slot: due and not handed to its app yet; the user was told while another app ran (the loader)
    pub alarm_due: core::sync::atomic::AtomicU32,
    pub alarm_told: core::sync::atomic::AtomicU32,
    // stub 29: push_at for slots 16..23
    pub push_at_hi: [[u32; 2]; (SLOTS_24 - SLOTS_STUB8) as usize],
    // stub 31: tick (ms | 1) of the last BLE disconnect alert, for 4-second debounce across the 3 hooks (ble.rs)
    pub disconn_tick: u32,
    // stub 32: bumped after every write of a `.wgt` record (the stub's PUSH, the loader's save_widget). Both watches
    // keep a card view alive across swipes to the face and back, so the card redraws on a change (update, 1 s)
    pub widget_generation: u32,
    // stub 33: Cinder's page dots (fw/wp2-stub/src/dots.rs): when they show, their lv_timer, the block
    // with two graphic buffers (drawn into in turn) and the dots::mask for `dots_n` pages, 1 = they are on the panel
    pub dots: crate::dots::Show,
    pub dots_timer: u32,
    pub dots_block: u32,
    pub dots_n: u8,
    pub dots_turn: u8,
    pub dots_drawn: u8,
    // stub 36 (fw/wp2-stub/src/notes.rs): digests of the stock's ten messages that are in the archive; slot + 1 of the
    // app with the `ncfg` file, 0 = not looked for, 0xFF = none has it
    pub note_seen: [u32; crate::notes::ENTRIES],
    pub note_slot: u8,
    // stub 36: 1 = `launch` comes from a double press; the loader takes it and sends the app SHORTCUT
    pub shortcut: u8,
    // Ember's quick settings (fw/wp2-stub/src/shade.rs): the root object while view 1 is laid out, 0 = it is not
    pub shade: u32,
    // Ember's accent (fw/wp2-stub/src/accent.rs): the saved setting; accent_read 1 = it was read (Ember only)
    pub accent_read: u8,
    pub accent_choice: u8,
    pub accent_custom: u16,
    // stub 37: nand2.rs State. VOLUME_MOUNTED: /NAND2: holds every app slot's files (DIR2); the loader reads it only
    // from a stub that has it (has_volume), here since 37
    pub volume: u8,
    // stub 38 (fw/wp2-stub/src/update.rs): the upgrade screen is up; millis() | 1 of the host's last frame, 0 = closed
    pub update_at: u32,
    // stub 44: screen transitions (fw/wp2-stub/src/fx.rs, Cinder and Ember); the loader reads fx.api. They replaced
    // stub 17's and 19's: of the swipe_* and open_* fields only swipe_*, open_ready, opens and open_ms are still used
    pub fx: crate::fx::Fx,
    // the finger of swipe.rs: px/s, when it was read, the stock's input_dev_t it is read from
    pub swipe_speed: i16,
    pub swipe_at: u32,
    pub swipe_dev: u32,
    // stub 45 (fw/wp2-stub/src/bat.rs): the last power state sent and the last percent + 1 sent over HFP, 0 = none
    // since the connect
    pub last_bas_ps: u16,
    pub last_hfp_bat: u8,
    // stub 45 (alarm.rs view_gone): a bit per slot whose due alarm opened its app a second time already
    pub alarm_again: u32,
    // stub 46 (fw/wp2-stub/src/ongoing.rs): its `extern "C" fn(slot, total, left, kind) -> i32`, ui_service only, 0 on
    // the Watch 3 Pro; its State in ResFbHeap, 0 = nothing is going on; the watch face's LVGL screen, 0 = it is not laid
    // out; a bit per slot whose app was deleted
    pub ongoing: u32,
    pub ongoing_state: u32,
    pub ongoing_screen: u32,
    pub ongoing_gone: core::sync::atomic::AtomicU32,
    // Ember's player (fw/wp2-stub/src/music.rs): its state while view 0x90 is laid out, 0 = it is not
    pub music: u32,
}

/// Where `Wp3Ram` starts in the model's 4 KiB, right after StubRam's ceiling.
pub const WP3_RAM_AT: u32 = 0xE00;

/// The Watch 3 Pro FMC stub's own state (firmwares/fmc/wp3-stub), past StubRam's 0xE00 ceiling in the rest of the
/// model's STUB_RAM_SIZE. The Watch Pro 2 keeps msg.rs's buffer and bat.rs's subscription there; the Watch 3 Pro uses
/// neither, so StubRam stays as it is for every firmware. The stub zeroes it at boot with StubRam; read it only on a
/// Watch 3 Pro, from a stub whose version has the field.
#[repr(C)]
pub struct Wp3Ram {
    // goal buzz (stub header version 5, goal.rs): the type 5 widget states that opted in, the rhythm's lv_timer, the
    // tick clock (ms) at the tap and the strength last sent to the chip
    pub goal_widgets: [u32; crate::goal::WIDGETS],
    pub goal_timer: u32,
    pub goal_start: u32,
    pub goal_sent: u8,
    // notifications (stub 67, notice.rs): their state block in ResFbHeap, 0 until the first ANCS request
    pub notice: u32,
    // several app pages (stub 69, menu.rs). `page_focus_at` is the tick (ms) of the last FOCUS of a page
    // view, `page_frame_at` that of the loader's first app frame on a page after it, 0 until then: the time from
    // a swipe to the app's screen, kept for measuring it on a watch (RAM reads in the emulator)
    pub page_focus_at: u32,
    pub page_frame_at: u32,
    // loader 13 on stub 69: the framebuffer of the page app the loader runs (0 = none) and 1 once that app drew into it.
    // The stub copies that frame into `page_snap` when another page takes the loader and writes it into that page
    // view's surface buffer, so the page slides in showing it; the loader puts it back in its framebuffer when the page
    // takes the loader again. `page_snap`: RES blocks of one 466 x 466 RGB565 frame, newest first, 0 = none;
    // `page_snap_slot[i]` is the app slot of `page_snap[i]`.
    pub page_fb: u32,
    pub page_drawn: u32,
    pub page_snap: [u32; PAGE_SNAPS],
    pub page_snap_slot: [u8; 4],
    // the page list (stub 70, pagelist.rs): the app pages, read from /NAND:/wp2apps/pages once `pages_loaded` is 1, and
    // `pager_ids` the RES block the card-list hook fills for the pager (two id arrays, one per stock pager record;
    // pager.rs), 0 until the first layout
    pub pages: crate::pagelist::List,
    pub pages_loaded: u8,
    pub pager_ids: u32,
    // stub 71: StubRam::push_at for slots 24.. (StubRam is full): a RES block of PUSH_TOP_BYTES the stub takes at the
    // first PUSH of such a slot (`StubRam::push_top`), 0 until then
    pub push_top: u32,
    // stub 71: the app of a LAUNCH_WIDE launch, slot + 1 (`StubRam::launch_app`, `launch_want`)
    pub launch_app: u8,
}

/// Wp3Ram::push_top's block: [widget, blob] clocks of slots 24..SLOTS_MAX.
pub const PUSH_TOP_BYTES: u32 = 8 * (SLOTS_MAX - SLOTS_24) as u32;

/// How many page frames the stub keeps (each `SNAP_BYTES` of ResFbHeap).
pub const PAGE_SNAPS: usize = 3;
/// A snapshot block: one 466 x 466 RGB565 frame.
pub const SNAP_BYTES: u32 = 466 * 466 * 2;

impl Wp3Ram {
    /// The snapshot of `slot`'s page: its index in `page_snap`.
    pub fn snap_of(&self, slot: u8) -> Option<usize> {
        (0..PAGE_SNAPS).find(|&i| self.page_snap[i] != 0 && self.page_snap_slot[i] == slot)
    }

    /// Takes snapshot `i` out of the table (the later ones move up) and returns its block, which the caller frees.
    pub fn snap_remove(&mut self, i: usize) -> u32 {
        let block = self.page_snap[i];
        for j in i..PAGE_SNAPS - 1 {
            self.page_snap[j] = self.page_snap[j + 1];
            self.page_snap_slot[j] = self.page_snap_slot[j + 1];
        }
        self.page_snap[PAGE_SNAPS - 1] = 0;
        self.page_snap_slot[PAGE_SNAPS - 1] = 0;
        block
    }

    /// The oldest snapshot, the first to go when memory is short or the table is full.
    pub fn snap_oldest(&self) -> Option<usize> {
        (0..PAGE_SNAPS).rev().find(|&i| self.page_snap[i] != 0)
    }

    /// Puts `block` first as `slot`'s snapshot. The caller has made room (`snap_oldest` + `snap_remove`).
    pub fn snap_insert(&mut self, slot: u8, block: u32) {
        for j in (1..PAGE_SNAPS).rev() {
            self.page_snap[j] = self.page_snap[j - 1];
            self.page_snap_slot[j] = self.page_snap_slot[j - 1];
        }
        self.page_snap[0] = block;
        self.page_snap_slot[0] = slot;
    }
}

const _: () = assert!(WP3_RAM_AT as usize + core::mem::size_of::<Wp3Ram>() <= STUB_RAM_SIZE as usize);

pub const NO_FACE: u8 = 0xFF;

pub const VERSION_MAGIC: u32 = 0x5653_5057; // "WPSV"

impl StubRam {
    // Slots past 23 exist only on the Watch 3 Pro, whose Wp3Ram follows this StubRam in the same 4 KiB block
    fn wp3(&mut self) -> &mut Wp3Ram {
        unsafe { &mut *((self as *mut Self as *mut u8).add(WP3_RAM_AT as usize) as *mut Wp3Ram) }
    }

    /// PUSH's [widget, blob] times of `slot` (0..SLOTS_MAX). None for a slot past 23 before the stub gave Wp3Ram::push_top
    /// its block (`set_push_top`)
    pub fn push_at(&mut self, slot: u8) -> Option<&mut [u32; 2]> {
        let s = usize::from(slot);
        match s {
            _ if s < SLOTS_STUB8 as usize => Some(&mut self.push_at[s]),
            _ if s < SLOTS_24 as usize => Some(&mut self.push_at_hi[s - SLOTS_STUB8 as usize]),
            _ if s < SLOTS_MAX as usize => {
                let block = self.wp3().push_top as usize as *mut [u32; 2];
                (!block.is_null()).then(|| unsafe { &mut *block.add(s - SLOTS_24 as usize) })
            }
            _ => None,
        }
    }

    /// Gives slots 24.. their PUSH clocks: `block`, PUSH_TOP_BYTES of zeros (kept for the boot).
    pub fn set_push_top(&mut self, block: u32) {
        self.wp3().push_top = block;
    }

    /// `launch` for the app in `slot` with LAUNCH_BACK / LAUNCH_SHEET in `flags`: slot + 1 in the byte, or past what it
    /// holds (slots from LAUNCH_STOCK - 1 on, the Watch 3 Pro) LAUNCH_WIDE and slot + 1 in Wp3Ram::launch_app
    pub fn launch_app(&mut self, slot: u8, flags: u8) {
        let code = slot + 1;
        self.launch = if code < LAUNCH_STOCK {
            code | flags
        } else {
            self.wp3().launch_app = code;
            LAUNCH_WIDE | flags
        };
    }

    /// The slot + 1 or code a launch byte without its flags stands for: LAUNCH_WIDE is Wp3Ram::launch_app's app
    pub fn launch_want(&mut self, want: u8) -> u8 {
        if want == LAUNCH_WIDE { core::mem::take(&mut self.wp3().launch_app) } else { want }
    }

    // the stub's release as the loader sees it; 0 for any stub before the field (7 and older, all with 8 slots)
    pub fn version(&self) -> u32 {
        if self.version_magic == VERSION_MAGIC { self.stub_version } else { 0 }
    }

    // app slots the running stub installs and loads on `model`
    pub fn slots(&self, model: &crate::model::Model) -> u8 {
        match self.version() {
            v if v >= model.slots_stub => model.app_slots as u8,
            v if v >= model.slots24_stub => SLOTS_24,
            v if v >= 8 => SLOTS_STUB8,
            _ => SLOTS_OLD,
        }
    }
}

pub const KICK_MAGIC: u32 = 0x4B43_494B; // "KICK"
pub const APP_V11: u8 = 1;
pub const APP_PAUSED: u8 = 2;

const _: () = assert!(core::mem::size_of::<StubRam>() <= 0xE00);

/// The Watch 3 Pro's Wp3Ram (`stub_ram` is the model's StubRam address).
pub fn wp3_ram(stub_ram: u32) -> &'static mut Wp3Ram {
    unsafe { &mut *((stub_ram + WP3_RAM_AT) as *mut Wp3Ram) }
}

#[cfg(target_os = "none")]
pub fn stub_ram() -> &'static mut StubRam {
    unsafe { &mut *(STUB_RAM as *mut StubRam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn page_snaps_newest_first() {
        let mut ram: Wp3Ram = unsafe { core::mem::zeroed() };
        assert_eq!(ram.snap_of(0), None, "slot 0 is a real slot: an empty entry is a 0 block");
        assert_eq!(ram.snap_oldest(), None);
        ram.snap_insert(4, 0x100);
        ram.snap_insert(1, 0x200);
        ram.snap_insert(7, 0x300);
        assert_eq!((ram.page_snap, &ram.page_snap_slot[..3]), ([0x300, 0x200, 0x100], &[7, 1, 4][..]));
        assert_eq!((ram.snap_of(4), ram.snap_of(1), ram.snap_of(2)), (Some(2), Some(1), None));
        // full: the oldest goes before a new one
        let old = ram.snap_oldest().unwrap();
        assert_eq!(ram.snap_remove(old), 0x100);
        ram.snap_insert(2, 0x400);
        assert_eq!(ram.page_snap, [0x400, 0x300, 0x200]);
        // the middle one taken back by its page
        assert_eq!(ram.snap_remove(ram.snap_of(7).unwrap()), 0x300);
        assert_eq!((ram.page_snap, &ram.page_snap_slot[..2]), ([0x400, 0x200, 0], &[2, 1][..]));
        assert_eq!(ram.snap_oldest(), Some(1));
    }

    #[test]
    fn wp3_ram_offsets() {
        // docs/abi-1.4.md, "Several pages and declarations over INFO": the pages' fields as RAM reads see them
        assert_eq!(offset_of!(Wp3Ram, notice), 0x1C);
        assert_eq!(offset_of!(Wp3Ram, page_focus_at), 0x20);
        assert_eq!(offset_of!(Wp3Ram, page_fb), 0x28);
        assert_eq!(offset_of!(Wp3Ram, page_snap), 0x30);
        assert_eq!(offset_of!(Wp3Ram, page_snap_slot), 0x3C);
        assert_eq!(offset_of!(Wp3Ram, pages), 0x40);
        assert_eq!(offset_of!(Wp3Ram, pages_loaded), 0x59);
        assert_eq!(offset_of!(Wp3Ram, pager_ids), 0x5C);
        assert_eq!(offset_of!(Wp3Ram, push_top), 0x60);
        assert_eq!(offset_of!(Wp3Ram, launch_app), 0x64);
        assert_eq!(size_of::<Wp3Ram>(), 0x68);
    }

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
        // stub 54, read by tests/test_vibration_e2e.py
        assert_eq!(offset_of!(StubRam, vibration), 0xC18);
        assert_eq!(offset_of!(StubRam, opens), 0xC20);
        assert_eq!(offset_of!(StubRam, open_ms), 0xC24);
        // stub 28, read by tests/test_alarm_e2e.py
        assert_eq!(offset_of!(StubRam, alarms), 0xC4C);
        // stub 33, read by tests/test_cinder_dots_e2e.py
        assert_eq!((offset_of!(StubRam, dots), offset_of!(StubRam, dots_block)), (0xD00, 0xD14));
        // read by tests/test_ember_wp3_e2e.py
        assert_eq!(offset_of!(StubRam, accent_choice), 0xD4D);
        // stub 38, read by tests/test_face_update_e2e.py
        assert_eq!(offset_of!(StubRam, update_at), 0xD54);
        // the loaders since stub 37 read it here
        assert_eq!(offset_of!(StubRam, volume), 0xD50);
        assert_eq!([36, 37, 38, 39, 41].map(has_volume), [false, true, false, true, true]);
        // stub 44, fx.api is read by the loader, fx.phase by tests/test_open_anim_e2e.py
        assert_eq!(offset_of!(StubRam, fx), 0xD58);
        assert_eq!(offset_of!(crate::fx::Fx, phase), 0x2A);
        // stub 46, read by tests/test_ongoing_e2e.py; the loader reads `ongoing`
        assert_eq!((offset_of!(StubRam, ongoing), offset_of!(StubRam, ongoing_state)), (0xDEC, 0xDF0));
        // stub 60 took the end of pick_name; the loader reads face_app, and all after it, where stub 59 had them
        assert_eq!((offset_of!(StubRam, icon_menu), offset_of!(StubRam, icon_type)), (0xC40, 0xC44));
        assert_eq!(offset_of!(StubRam, face_app), 0xC45);
        assert_eq!(icon_type_name(ICONS_ACCENT), b"Accent\0");
        assert_eq!(icon_type_name(ICONS_FMC), b"FMC\0");
        assert_eq!(icon_type_name(ICONS_STOCK), b"Stock\0");
        assert_eq!(icon_type_name(9), b"FMC\0");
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
        ram.stub_version = 70; // the last 24-slot stub on the Watch 3 Pro
        assert_eq!((ram.slots(&WP2), ram.slots(&WP3)), (24, 24));
        ram.stub_version = 71;
        assert_eq!((ram.slots(&WP2), ram.slots(&WP3)), (24, SLOTS_MAX));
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
        assert_eq!(&slot_path(24, false)[..22], b"/NAND:/wp2apps/24.pkg\0");
        assert_eq!(&slot_path(99, true)[..22], b"/NAND:/wp2apps/99.tmp\0");
        assert_eq!(&slot_path(100, false)[..23], b"/NAND:/wp2apps/100.pkg\0");
        assert_eq!(&slot_path(127, true)[..23], b"/NAND:/wp2apps/127.tmp\0");
        assert_eq!(slot_name(SLOTS_MAX), b"_");
        let mut seen = std::collections::HashSet::new();
        for s in (0..SLOTS_MAX).chain([LOADER_SLOT, EMOJI_SLOT, SHELL_SLOT, WASM_SLOT, ICON_SLOT]) {
            assert!(seen.insert(slot_name(s)), "slot {s} shares a name");
        }
        for s in 0..SLOTS_24 {
            assert_eq!(name_slot(slot_name(s)[0]), Some(s));
        }
        assert_eq!((name_slot(b'L'), name_slot(b'M'), name_slot(b'S'), name_slot(b'W'), name_slot(b'_')), (None, None, None, None, None));
        assert_eq!(name_slot(b'T'), None);
        // the longest paths still fit 24 bytes with their NUL
        assert_eq!(&file_path_in(DIR2, 79, b"pkg"), b"/NAND2:/wp2apps/79.pkg\0\0");
        assert_eq!(&file_path_in(DIR2, 127, b"pkg"), b"/NAND2:/wp2apps/127.pkg\0", "the longest: 23 bytes and the NUL");
        assert_eq!(named_path(127, b"d_on"), *b"/NAND:/wp2apps/127_d_on\0");
    }

    #[test]
    fn wide_launch() {
        let mut block = [0u32; (STUB_RAM_SIZE / 4) as usize];
        let ram = unsafe { &mut *(block.as_mut_ptr() as *mut StubRam) };
        ram.launch_app(29, LAUNCH_BACK);
        assert_eq!(ram.launch, 30 | LAUNCH_BACK);
        assert_eq!(ram.launch_want(30), 30);
        ram.launch_app(30, LAUNCH_SHEET);
        assert_eq!(ram.launch, 31 | LAUNCH_SHEET, "31 is still below LAUNCH_STOCK");
        ram.launch_app(SLOTS_MAX - 1, LAUNCH_BACK | LAUNCH_SHEET);
        assert_eq!(ram.launch, LAUNCH_WIDE | LAUNCH_BACK | LAUNCH_SHEET);
        assert_eq!(ram.launch_want(LAUNCH_WIDE), SLOTS_MAX);
        assert_eq!(ram.launch_want(LAUNCH_WIDE), 0, "taken");
        assert!(ram.push_at(SLOTS_MAX - 1).is_none(), "no block yet");
        let mut top = [[0u32; 2]; (SLOTS_MAX - SLOTS_24) as usize];
        ram.set_push_top(top.as_mut_ptr() as usize as u32);
        if usize::BITS == 32 {
            *ram.push_at(SLOTS_MAX - 1).unwrap() = [5, 6];
            assert_eq!(top[(SLOTS_MAX - SLOTS_24 - 1) as usize], [5, 6]);
        }
        assert!(ram.push_at(SLOTS_MAX).is_none());
        *ram.push_at(3).unwrap() = [1, 2];
        assert_eq!(ram.push_at[3], [1, 2]);
    }

    #[test]
    fn slot_paths() {
        assert_eq!(&slot_path(LOADER_SLOT, false)[..21], b"/NAND:/wp2apps/L.pkg\0");
        assert_eq!(&slot_path(EMOJI_SLOT, false)[..21], b"/NAND:/wp2apps/M.pkg\0");
        assert_eq!(&slot_path(SHELL_SLOT, false)[..21], b"/NAND:/wp2apps/S.pkg\0");
        assert_eq!(&slot_path(3, true)[..21], b"/NAND:/wp2apps/3.tmp\0");
        assert!(slot_path(3, true)[21..].iter().all(|&b| b == 0));
        assert_eq!(&DIR[..], b"/NAND:/wp2apps\0");
        assert_eq!(&file_path_in(dir_for(3, true), 3, b"pkg")[..22], b"/NAND2:/wp2apps/3.pkg\0");
        assert_eq!(&file_path_in(dir_for(23, true), 23, b"dat")[..22], b"/NAND2:/wp2apps/P.dat\0");
        assert_eq!(dir_for(LOADER_SLOT, true), DIR, "the loader stays on /NAND:");
        assert_eq!(dir_for(SHELL_SLOT, true), DIR);
        assert_eq!(dir_for(EMOJI_SLOT, true), DIR);
        assert_eq!(dir_for(3, false), DIR);
        assert_eq!(&named_path(20, b"d_on"), b"/NAND:/wp2apps/K_d_on\0\0\0");
        assert_eq!(&data_path(2, false)[..21], b"/NAND:/wp2apps/2.dat\0");
        assert_eq!(&data_path(2, true)[..21], b"/NAND:/wp2apps/2.new\0");
        assert_eq!(&widget_path(7)[..21], b"/NAND:/wp2apps/7.wgt\0");
        assert_eq!(&slot_path(9, false)[..21], b"/NAND:/wp2apps/9.pkg\0");
        assert_eq!(&slot_path(10, false)[..21], b"/NAND:/wp2apps/A.pkg\0");
        assert_eq!(&data_path(15, true)[..21], b"/NAND:/wp2apps/F.new\0");
    }
}
