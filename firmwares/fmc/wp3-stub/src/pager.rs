// Stub 70: the app pages after the stock cards (wp2-core pagelist.rs). The pager left of the face is a stock view group
// with two records (`GROUPS`, the face's layout builds one while the other shows): {u8, u8, u8 count, u8, u16 *ids, ...}.
// Both builders (0x10044CE0 and 0x10044F4C, docs/recon.md "Several pages") write the face's id 0x10 into ids[0] and call
// the stock CardList (`CARD_LIST`) for up to 8 ids after it, from the stored list (property 0x32), then store its
// count + 1. Their `bl CardList` comes here: the record gets an id array of the stub's with room for every page, the
// stock fills its part, and the stub's pages follow, the first next to the face. The stored list is not touched.
// The record's +8 points at a byte of view flags per index, which the view cache (0x1019E2B8) ORs into the flags it
// creates the view with. The stock array (`STOCK_FLAGS`, 0x20 for the face, then 0) has 9 bytes and a version string
// after them, whose '*' (0x2A) holds the floating bit: index 9 on would refuse to open ("only 1 floating view
// allowed"). So the record gets a flags array of the stub's as well, the stock's 9 bytes, then 0.
use crate::ble::ram;
use core::mem::transmute;
use wp2_core::cards::{FACE_VIEW, WP3};
use wp2_core::model::WP3 as M;
use wp2_core::pagelist::{self, MAX};

/// stock `CardList(u16 *ids, u32 max) -> u32`: the view ids of the stored cards, at most `max` and 8
const CARD_LIST: u32 = 0x1009_49DC;
/// the pager's two view group records; +4 holds the id array
const GROUPS: [u32; 2] = [0x3800_187C, 0x3800_18A8];
/// the face, the stock's 8, then a page per app slot
const IDS: usize = 1 + 8 + MAX;
/// the stock per-index view flags both records point at (+8), one for the face and each of the stock's 8
const STOCK_FLAGS: u32 = 0x1023_AA0E;
/// the block: both records' ids, then both records' flags
const BLOCK: usize = 2 * IDS * 2 + 2 * IDS;

fn word(at: u32) -> u32 {
    unsafe { (at as *const u32).read_volatile() }
}

// Replaces `bl CardList` in both builders; `ids` is the record's array + 2 (after the face's id).
pub extern "C" fn wp3_card_ids(ids: *mut u16, max: u32) -> u32 {
    let stock: extern "C" fn(*mut u16, u32) -> u32 = unsafe { transmute((CARD_LIST | 1) as usize) };
    let pages = crate::ble::wp3_ram();
    let Some(g) = GROUPS.iter().position(|&r| word(r + 4) == ids as u32 - 2) else { return stock(ids, max) };
    if pages.pager_ids == 0 {
        let block = crate::alloc(BLOCK as u32);
        if block.is_null() {
            return stock(ids, max); // no room: the stock's 8, and the pages an older stub kept there
        }
        let block = unsafe { core::slice::from_raw_parts_mut(block, BLOCK) };
        block.fill(0);
        for g in 0..2 {
            let flags = &mut block[2 * IDS * 2 + g * IDS..][..1 + 8];
            for (i, f) in flags.iter_mut().enumerate() {
                *f = unsafe { ((STOCK_FLAGS + i as u32) as *const u8).read_volatile() };
            }
        }
        pages.pager_ids = block.as_ptr() as u32;
    }
    let all = unsafe { core::slice::from_raw_parts_mut((pages.pager_ids as *mut u16).add(g * IDS), IDS) };
    all[0] = FACE_VIEW;
    let n = stock(all[1..].as_mut_ptr(), 8) as usize;
    let list = *pagelist::get(&M, ram());
    let n = pagelist::append(&WP3, &list, &mut all[1..], n.min(8));
    let flags = pages.pager_ids + (2 * IDS * 2 + g * IDS) as u32;
    unsafe {
        ((GROUPS[g] + 4) as *mut u32).write_volatile(all.as_ptr() as u32);
        ((GROUPS[g] + 8) as *mut u32).write_volatile(flags);
    }
    n as u32
}
