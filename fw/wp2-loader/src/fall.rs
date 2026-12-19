// The background fall watch (stub 20, wp2-core resident.rs, docs/abi-1.4.md "Background fall watch"). This loader
// carries its model's resident package (build.rs, WP2_RESIDENT_PKG). An app turns the watch on with the FALL_WATCH
// record: the package goes to slot R with the app's slot in it (`R.pkg`), the app's name to `R.own`, and the stub's
// motion hook calls the resident from then on (the stub loads `R.pkg` again at every boot). Off clears the entry the
// hook calls and deletes both files; the RES block stays (a batch the sensor thread is handing over may be in it).
//
// When the resident sees a fall it sets StubRam.fall on the UI thread: with no loader open it also opens this view
// with the app's slot (as a tap in the stock list), else the tick here takes it: the app gets a FALL event, started
// first (another app stopped) if it was not running.
use crate::plat::heap::{self, RES};
use crate::plat::{fs, load, stub_ram};
use wp2_core::layout::{owner_path, slot_path, StubRam, E_IO, E_NOMEM, RESIDENT_SIZE, RESIDENT_SLOT};
use wp2_core::lvcmd::{FALL_WATCH_OFF, FALL_WATCH_ON, FALL_WATCH_QUERY};
use wp2_core::pkg::{crc32, HEADER_SIZE};

static RESIDENT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/resident.wp2app"));

const E_PERM: i32 = -1;
const E_NOTSUP: i32 = -95;
const NONE: u8 = 0xFF;
// package header fields (pkg.rs)
const IMAGE_SIZE: usize = 0x24;
const BODY_CRC: usize = 0x30;
const HEADER_CRC: usize = 0x34;
const NAME: core::ops::Range<usize> = 8..32;

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub fn supported() -> bool {
    stub_ram().version() >= 20 && RESIDENT.len() > HEADER_SIZE
}

// UI tick (lv.rs): the app thread waits in lv_submit
pub fn request(cmd: u8) -> i32 {
    if !supported() {
        return E_NOTSUP;
    }
    let ram = stub_ram();
    match cmd {
        FALL_WATCH_QUERY => i32::from(ram.resident != 0),
        FALL_WATCH_ON => on(ram),
        FALL_WATCH_OFF => {
            off(ram);
            0
        }
        _ => -22,
    }
}

fn on(ram: &mut StubRam) -> i32 {
    let slot = ram.running_slot;
    if slot == NONE {
        return E_PERM;
    }
    let Some(name) = app_name(slot) else { return E_IO };
    let size = u32_at(RESIDENT, IMAGE_SIZE) as usize;
    if size > RESIDENT_SIZE as usize || HEADER_SIZE + size > RESIDENT.len() {
        return E_NOTSUP;
    }
    // the package with the app's slot in its image: new body and header CRCs
    let block = heap::alloc(RES, RESIDENT.len() as u32, 8);
    if block.is_null() {
        return E_NOMEM;
    }
    let pkg = unsafe { core::slice::from_raw_parts_mut(block, RESIDENT.len()) };
    pkg.copy_from_slice(RESIDENT);
    let written = wp2_core::resident::set_slot(&mut pkg[HEADER_SIZE..HEADER_SIZE + size], slot).is_some() && {
        let body = crc32(0, &pkg[HEADER_SIZE..]);
        pkg[BODY_CRC..BODY_CRC + 4].copy_from_slice(&body.to_le_bytes());
        let head = crc32(0, &pkg[..HEADER_CRC]);
        pkg[HEADER_CRC..HEADER_CRC + 4].copy_from_slice(&head.to_le_bytes());
        write(&slot_path(RESIDENT_SLOT, false), pkg) && write(&owner_path(RESIDENT_SLOT), &name)
    };
    unsafe { heap::free(RES, block) };
    if !written {
        fs::unlink(&slot_path(RESIDENT_SLOT, false));
        return E_IO;
    }
    if ram.resident_block == 0 {
        let mut file = [0u8; 0x2C];
        let mut scratch = [0u8; 0x200];
        match load::load(RESIDENT_SLOT, &mut file, &mut scratch) {
            Ok((b, _)) => ram.resident_block = b as u32,
            Err(e) => return e,
        }
    } else {
        // loaded at boot or by an earlier ON: the same code, only the slot may differ
        let image = unsafe { core::slice::from_raw_parts_mut(ram.resident_block as *mut u8, size) };
        if wp2_core::resident::set_slot(image, slot).is_none() {
            return E_IO;
        }
    }
    ram.resident = ram.resident_block | 1;
    0
}

fn off(ram: &mut StubRam) {
    ram.resident = 0;
    ram.fall = 0;
    fs::unlink(&slot_path(RESIDENT_SLOT, false));
    fs::unlink(&owner_path(RESIDENT_SLOT));
}

fn write(path: &[u8], data: &[u8]) -> bool {
    let mut f: fs::File = [0; 0x2C];
    fs::unlink(path);
    if fs::open(&mut f, path, fs::WRITE | fs::CREATE) < 0 {
        return false;
    }
    let ok = fs::write(&mut f, data) == data.len() as i32;
    fs::close(&mut f) >= 0 && ok
}

// the package name in the slot's header
fn app_name(slot: u8) -> Option<[u8; 24]> {
    let mut f: fs::File = [0; 0x2C];
    let mut h = [0u8; HEADER_SIZE];
    if fs::open(&mut f, &slot_path(slot, false), fs::READ) < 0 {
        return None;
    }
    let ok = fs::read_exact(&mut f, &mut h);
    fs::close(&mut f);
    ok.then(|| h[NAME].try_into().unwrap())
}

/// UI tick: a fall the resident marked. `Some(slot)` = start that app (the menu's row), the caller stops another one
/// first; the FALL event goes out on a later tick, once the app runs. `None` = nothing to start (delivered, none
/// pending, or the app is gone, which turns the watch off).
pub fn take(running: Option<u8>, listed: impl Fn(u8) -> Option<[u8; 24]>) -> Option<u8> {
    let ram = stub_ram();
    if ram.version() < 20 || ram.fall == 0 {
        return None;
    }
    let Some(slot) = ram.fall_slot.checked_sub(1) else {
        ram.fall = 0;
        return None;
    };
    if running == Some(slot) {
        let fall = wp2_core::events::Event { kind: wp2_core::events::FALL, ..Default::default() };
        if crate::app::QUEUE.push(fall) {
            ram.fall = 0;
        }
        return None;
    }
    // the slot holds the app that turned the watch on: else (deleted, another app installed there) the watch goes off
    let mut own = [0u8; 24];
    let mut f: fs::File = [0; 0x2C];
    let known = fs::open(&mut f, &owner_path(RESIDENT_SLOT), fs::READ) >= 0 && {
        let ok = fs::read_exact(&mut f, &mut own);
        fs::close(&mut f);
        ok
    };
    if !known || listed(slot) != Some(own) {
        off(ram);
        return None;
    }
    Some(slot)
}

/// The menu listed the apps (`listed`): the watch of an app that is gone (deleted from the sheet or the phone) goes off.
pub fn sweep(listed: impl Fn(u8) -> bool) {
    let ram = stub_ram();
    if !supported() || ram.resident == 0 {
        return;
    }
    if let Some(slot) = unsafe { resident_slot(ram) }
        && !listed(slot)
    {
        off(ram);
    }
}

/// A fall waits for the loader (LAYOUT: this view was opened for it).
pub fn pending() -> bool {
    let ram = stub_ram();
    ram.version() >= 20 && ram.fall != 0
}

/// # Safety
/// `ram.resident_block` is 0 or the loaded resident.
unsafe fn resident_slot(ram: &StubRam) -> Option<u8> {
    if ram.resident_block == 0 {
        return None;
    }
    let size = u32_at(RESIDENT, IMAGE_SIZE) as usize;
    let image = unsafe { core::slice::from_raw_parts(ram.resident_block as *const u8, size) };
    let mark = &wp2_core::resident::SLOT_MARK;
    let at = image.windows(mark.len()).position(|w| w == mark)?;
    image.get(at + mark.len())?.checked_sub(1)
}
