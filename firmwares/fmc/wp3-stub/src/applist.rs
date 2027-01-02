// The stock app list of the Watch 3 Pro (jx402_08 1.0.1.77). List style: a row per installed app first (its package
// icon and its name as a title, in the phone's order, docs/app-order.md), then the "Apps" row, then the stock rows; a
// tap on an app row starts the app through the loader and its end comes back to the list (LAUNCH_BACK, as on the
// Watch Pro 2, docs/firmwares.md "Stock app list"); a long press opens the app's sheet there (stub 32). Grid style: the "Apps" icon only. A tap on "Apps" opens the stub's
// view (`model::WP3.menu_view`, menu.rs).
//
// Adapted from jimhooker's cmf-watch3-port-notes `patches/wp3-applist.patch` (MIT, Copyright (c) 2026 jimhooker),
// which ran on a real watch; addresses and offsets now come from `wp2_core::model::WP3`.
//
// Both hooks replace a style descriptor's update handler (`applist_hook_slot`, `applist_grid_hook_slot`). The stock
// view procedure calls it right after the layout, and the stock update rebuilds the screen through a direct call to
// the layout when an optional entry appears or goes, so the layout slot alone would lose the entry. No writable
// statics: our rows are the container's children after the stock entries shown, each marked in its user data (`key`);
// the stock layout leaves user data = entry index. The update handler also runs when nothing changed, so the rows are
// rebuilt only when the installed apps or their order differ from what the marks say (an install, a remove, a new
// loader with another order).
//
// The entry keeps its own tap path (an event callback on our object): the stock list treats tap targets >= 0x118 as
// function pointers, so our view id cannot go into the stock entry table.
use core::mem::transmute;
use core::ptr::null_mut;
use crate::SLOTS;
use wp2_core::gfx;
use wp2_core::layout::{slot_path, LAUNCH_BACK, LAUNCH_SHEET, LOADER_SLOT};
use wp2_core::model::WP3 as M;
use wp2_core::order::{self, Scan};
use wp2_core::pkg::{check_slot, icon_ok, parse_header, HEADER_SIZE, ICON_DESC, ICON_SIDE};

use crate::fs;

const fn some(v: Option<u32>) -> u32 {
    match v {
        Some(v) => v,
        None => panic!("WP3 model value missing"),
    }
}

const LIST_UPDATE: u32 = some(M.applist_update);
const GRID_UPDATE: u32 = some(M.applist_grid_update);
const GRID_PLACE: u32 = some(M.applist_grid_place);
const LABEL_SET_STRING_DSC: u32 = some(M.label_set_string_dsc);
const LABEL_SCROLL_SETUP: u32 = some(M.label_scroll_setup);
const IMG_SET_PIVOT: u32 = some(M.simple_img_set_pivot);

const VIEW_DATA: usize = some(M.applist_view_data) as usize;
const FLAGS: usize = some(M.applist_data_flags) as usize;
const LIST_CONT: usize = M.applist_data_cont as usize;
const LIST_COUNT: usize = M.applist_data_count as usize;
const LIST_STYLE: usize = M.applist_data_label_style as usize;
const LIST_LINE_HEIGHT: usize = M.applist_data_line_h as usize;
const GRID_OBJS: usize = some(M.applist_grid_objs) as usize;
const GRID_CONT: usize = some(M.applist_grid_cont) as usize;
const GRID_COUNT: usize = some(M.applist_grid_count) as usize;
const GRID_LOWEST: usize = some(M.applist_grid_lowest) as usize;
const GRID_SCROLL: usize = GRID_LOWEST + 4;
const ENTRIES: u32 = M.applist_entries;
const LIST_ICON: usize = M.applist_list_icon as usize;
const GRID_ICON: usize = some(M.applist_grid_icon) as usize;
const USER_DATA: usize = M.lv_obj_user_data as usize;
const _: () = assert!(LIST_ICON == ICON_SIDE as usize, "package icons are list size");

const SHORT_CLICKED: u32 = 4;
const LONG_PRESSED: u32 = 5;
const SCROLL: u32 = 11;
const DELETE: u32 = 33;
const HIDDEN: u32 = 1;
const CLICKABLE: u32 = 2;
const EVENT_BUBBLE: u32 = 0x4000;
const OUT_BOTTOM_LEFT: u32 = 0xD;
const OUT_RIGHT_MID: u32 = 0x14;
const LONG_SCROLL_CIRCULAR: u32 = 3;

// Like the stock icons: LV_IMG_CF_TRUE_COLOR_ALPHA (RGB565 LE + alpha), a filled circle with a light glyph, behind
// the 64-byte header the stock resource cache puts before its pixels (the emulator's GPU model reads it).
const HEAD: usize = 64;
const CIRCLE: u16 = 0x18C3; // the stock icons' circle on this watch
const GLYPH: u16 = 0xF79E;

type Obj = *mut u8;

#[repr(C)]
pub(crate) struct ImgDsc {
    header: u32,
    size: u32,
    data: *const u8,
}

#[repr(C)]
struct TextRec {
    text: *const u8,
    zero: u32,
}

unsafe impl Sync for TextRec {}

static LABEL: TextRec = TextRec { text: b"Apps\0".as_ptr(), zero: 0 };

macro_rules! stock {
    ($addr:expr, fn($($t:ty),*) -> $r:ty) => {
        unsafe { transmute::<usize, extern "C" fn($($t),*) -> $r>($addr as usize) }
    };
}

/// FMC's stock rows: all but 12, the voice Recorder (stub 71; its `/NAND2:` recordings and the useropus service go unused,
/// and its row and icon no longer take list memory). Ember keeps its own `KEEP`.
pub const FMC_KEEP: u32 = !(1 << 12);

pub extern "C" fn wp3_applist_list(view: *mut u8) {
    app_rows(view, FMC_KEEP);
}

/// The stock update of the List, then our rows. `keep`: the stock rows that stay, a bit per entry; the rest is hidden.
pub fn app_rows(view: *mut u8, keep: u32) {
    stock!(LIST_UPDATE, fn(*mut u8) -> ())(view);
    unsafe { rows(view, keep) };
}

pub extern "C" fn wp3_applist_grid(view: *mut u8) {
    stock!(GRID_UPDATE, fn(*mut u8) -> ())(view);
    unsafe { add_icon(view, FMC_KEEP) };
}

// Marks in the user data of our rows: MARK | slot << 16 | the package's header CRC (low half), MARK | APPS_ROW << 16
// for "Apps". Stock rows hold their entry index (0..30).
const MARK: u32 = 0xA5 << 24;
const APPS_ROW: u32 = 0xFF;

fn key(slot: u8, crc: u32) -> u32 {
    MARK | u32::from(slot) << 16 | (crc & 0xFFFF)
}

/// The installed apps in list order: the phone's order, then the rest in slot order.
struct Apps {
    n: usize,
    slots: [u8; SLOTS as usize],
    keys: [u32; SLOTS as usize],
    names: [[u8; 24]; SLOTS as usize],
}

/// `Apps` in a RES block (SLOTS x 29 B: kept off the UI thread's stack), freed when dropped.
struct Installed(*mut Apps);

impl core::ops::Deref for Installed {
    type Target = Apps;
    fn deref(&self) -> &Apps {
        unsafe { &*self.0 }
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        free(self.0 as *mut u8);
    }
}

/// None: no memory for the table (the list stays as it is).
fn installed() -> Option<Installed> {
    let p = crate::alloc(size_of::<Apps>() as u32) as *mut Apps;
    if p.is_null() {
        return None;
    }
    // all integers: zero is an empty table
    let a = unsafe {
        core::ptr::write_bytes(p, 0, 1);
        &mut *p
    };
    let mut file: fs::File = [0; 0x2C];
    for slot in 0..SLOTS {
        if fs::open(&mut file, &slot_path(slot, false), fs::READ) < 0 {
            continue;
        }
        let mut raw = [0u8; HEADER_SIZE];
        let ok = fs::read_exact(&mut file, &mut raw);
        fs::close(&mut file);
        let Some(h) = parse_header(&raw).ok().filter(|h| ok && check_slot(h, slot).is_ok()) else { continue };
        let crc = u32::from_le_bytes([raw[0x34], raw[0x35], raw[0x36], raw[0x37]]);
        (a.slots[a.n], a.keys[a.n], a.names[a.n]) = (slot, key(slot, crc), h.name);
        a.n += 1;
    }
    if a.n > 1 {
        let block = crate::alloc(ORDER_BLOCK as u32);
        if block.is_null() {
            return Some(Installed(p)); // slot order
        }
        let order = unsafe { loader_order(block) }.fields();
        // insertion sort: few entries, and core's sort is large
        let rank = |a: &Apps, i: usize| (order::place(&a.names[i], order), a.slots[i]);
        for i in 1..a.n {
            let mut j = i;
            while j > 0 && rank(a, j) < rank(a, j - 1) {
                a.slots.swap(j, j - 1);
                a.keys.swap(j, j - 1);
                a.names.swap(j, j - 1);
                j -= 1;
            }
        }
        free(block);
    }
    Some(Installed(p))
}

const CHUNK: usize = 512;
/// A read chunk, then the order table's `Scan` (128 x 24 B: kept off the UI thread's stack)
const ORDER_BLOCK: usize = CHUNK + size_of::<Scan<{ SLOTS as usize }>>();

/// The phone's order from the installed loader package (docs/app-order.md), read in `block` (ORDER_BLOCK bytes),
/// where it stays; none = slot order. A loader from before stub 26 carries 16 names, one from stubs 26..70 24 (`Scan`
/// tells by the table's end marker).
unsafe fn loader_order(block: *mut u8) -> &'static Scan<{ SLOTS as usize }> {
    let (buf, scan) = unsafe {
        let scan = block.add(CHUNK) as *mut Scan<{ SLOTS as usize }>;
        scan.write(Scan::new());
        (core::slice::from_raw_parts_mut(block, CHUNK), &mut *scan)
    };
    let mut file: fs::File = [0; 0x2C];
    if fs::open(&mut file, &slot_path(LOADER_SLOT, false), fs::READ) >= 0 {
        loop {
            let n = fs::read(&mut file, buf);
            if n <= 0 || scan.feed(&buf[..n as usize]) {
                break;
            }
        }
        fs::close(&mut file);
    }
    scan
}

/// The view data, its list container and the number of stock rows shown, once the stock layout has built them.
unsafe fn list_state(view: *mut u8) -> Option<(*mut u8, Obj, u32)> {
    let data = unsafe { *(view.add(VIEW_DATA) as *const *mut u8) };
    if data.is_null() || unsafe { *(data as *const Obj) }.is_null() {
        return None;
    }
    let cont = unsafe { *(data.add(LIST_CONT) as *const Obj) };
    if cont.is_null() || u32::from(unsafe { *data.add(LIST_COUNT) }) != ENTRIES {
        return None;
    }
    let shown = M.applist_always_shown + (unsafe { *data.add(FLAGS) } & 7).count_ones();
    (stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(cont) >= shown).then_some((data, cont, shown))
}

fn user_data(obj: Obj) -> u32 {
    unsafe { *(obj.add(USER_DATA) as *const u32) }
}

// Our rows after the stock ones. Stub 71: up to POOL app rows stand for all the installed apps and are moved to the
// rows the list scrolls to, with the icon and title of the app there, so 128 apps cost POOL rows of GUI heap and POOL
// icons of RES, not 128 of each (with a row per app, 128 apps left no GUI heap to draw the scrolled list). The "Apps"
// row after the last app owns the state (`Rows`) and is kept while the list lives; the app rows are rebuilt only when
// the installed apps or their order change. The stock fisheye walks every child, so ours zoom like the stock rows.
unsafe fn rows(view: *mut u8, keep: u32) {
    let Some((data, cont, shown)) = (unsafe { list_state(view) }) else { return };
    let get_child = stock!(M.lv_obj_get_child, fn(Obj, i32) -> Obj);
    let count = stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(cont);
    if (shown..count).any(|i| user_data(get_child(cont, i as i32)) & 0xFF00_0000 != MARK) {
        return; // a child we did not make: leave the list stock
    }
    let Some(apps) = installed() else { return };
    let apps_row = (shown..count).map(|i| get_child(cont, i as i32)).find(|&r| user_data(r) == MARK | APPS_ROW << 16);
    if let Some(row) = apps_row {
        let rs = unsafe { &mut *(user_data(get_child(row, 0)) as *mut Rows) };
        if rs.apps.n == apps.n && rs.apps.keys[..apps.n] == apps.keys[..apps.n] && count == shown + rs.made as u32 + 1 {
            if unsafe { bind(rs) } {
                stock!(M.event_send, fn(Obj, u32, *mut u8) -> u32)(cont, SCROLL, null_mut());
            }
            return;
        }
    }
    for i in (shown..count).rev() {
        let r = get_child(cont, i as i32);
        if Some(r) != apps_row {
            stock!(M.lv_obj_del, fn(Obj) -> ())(r);
        }
    }
    let Some(apps_row) = apps_row.or_else(|| unsafe { new_apps_row(cont, data) }) else { return };
    let rs = unsafe { &mut *(user_data(get_child(apps_row, 0)) as *mut Rows) };
    unsafe { core::ptr::copy_nonoverlapping(&*apps as *const Apps, &mut rs.apps, 1) };
    rs.made = 0;
    for j in 0..apps.n.min(POOL) {
        let drawn = |side: usize| {
            image_block(side, 2 * TITLE, |px| { draw_icon(px, side); true }).map(|(b, d, e)| (b, d, e, side))
        };
        // short of RES memory: a small drawn icon, so the row still shows
        let Some((block, dsc, extra, side)) = drawn(LIST_ICON).or_else(|| drawn(SPARE_ICON)) else {
            break;
        };
        let text = unsafe { title(extra, 0, &apps.names[j]) };
        let Some(row) = new_row(cont, data, block, dsc, text, apps.keys[j]) else { break };
        let add_cb = stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8);
        // the row's own user data (the key of the app it shows) tells the tap which app it is
        let me = unsafe { row.add(USER_DATA) };
        add_cb(row, open_row, SHORT_CLICKED, me);
        // stub 32: a long press opens the app's sheet in the loader (SHORT_CLICKED does not follow it)
        add_cb(row, open_row_sheet, LONG_PRESSED, me);
        (rs.pool[j], rs.blocks[j], rs.sides[j], rs.shows[j]) = (row, block, side as u8, NONE);
        rs.made += 1;
    }
    // the apps' rows, then "Apps", then the stock rows in their order
    stock!(M.lv_obj_set_pos, fn(Obj, i32, i32) -> ())(apps_row, LEFT, TOP + PITCH * apps.n as i32);
    let align_to = stock!(M.lv_obj_align_to, fn(Obj, Obj, u32, i32, i32) -> ());
    let mut prev = apps_row;
    for i in 0..shown {
        let r = get_child(cont, i as i32);
        if keep >> user_data(r) & 1 == 0 {
            stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ())(r, HIDDEN);
            continue;
        }
        align_to(r, prev, OUT_BOTTOM_LEFT, 0, GAP);
        prev = r;
    }
    unsafe { bind(rs) };
    stock!(M.event_send, fn(Obj, u32, *mut u8) -> u32)(cont, SCROLL, null_mut());
}

const POOL: usize = 8;
const LEFT: i32 = 0x10;
const TOP: i32 = 0x50;
const GAP: i32 = 8;
const PITCH: i32 = LIST_ICON as i32 + GAP;
const NONE: u8 = 0xFF;
/// Each pool row has two titles after its descriptor: a TextRec and the name, word aligned (TextRec is two words).
const TITLE: usize = NAME_BYTES.next_multiple_of(4);
/// POOL rows of PITCH cover the screen and a row above and below it at every scroll position.
const _: () = assert!(POOL as i32 * PITCH >= 466 + 3 * PITCH);

/// The state of our part of a List, in a RES block freed with the "Apps" row, whose image holds its address in its
/// user data (the container's scroll callback gets it as its user data).
struct Rows {
    apps: Apps,
    cont: Obj,
    made: usize,
    pool: [Obj; POOL],
    blocks: [*mut u8; POOL],
    sides: [u8; POOL],
    /// the list index each pool row shows, NONE before its first
    shows: [u8; POOL],
    /// which of the two titles in each block the label shows (a new pointer makes the label take the new text)
    titles: [u8; POOL],
}

/// The "Apps" row and its `Rows`, once per list container.
unsafe fn new_apps_row(cont: Obj, data: *mut u8) -> Option<Obj> {
    let rs = crate::alloc(size_of::<Rows>() as u32) as *mut Rows;
    if rs.is_null() {
        return None;
    }
    unsafe { core::ptr::write_bytes(rs, 0, 1) }; // integers and null pointers
    unsafe { (*rs).cont = cont };
    let Some((block, dsc)) = icon_block(LIST_ICON) else {
        free(rs as *mut u8);
        return None;
    };
    let Some(row) = new_row(cont, data, block, dsc, &LABEL, MARK | APPS_ROW << 16) else {
        free(rs as *mut u8);
        return None;
    };
    let add_cb = stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8);
    add_cb(row, clicked, SHORT_CLICKED, null_mut());
    add_cb(row, freed, DELETE, rs as *mut u8);
    let img = stock!(M.lv_obj_get_child, fn(Obj, i32) -> Obj)(row, 0);
    unsafe { *(img.add(USER_DATA) as *mut u32) = rs as u32 };
    add_cb(cont, scrolled, SCROLL, rs as *mut u8);
    Some(row)
}

// A scroll of the list: the pool rows move to the rows now in view; then the stock fisheye runs once more for them.
extern "C" fn scrolled(e: *mut u8) {
    let rs = unsafe { &mut *(stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e) as *mut Rows) };
    if unsafe { bind(rs) } {
        stock!(M.event_send, fn(Obj, u32, *mut u8) -> u32)(rs.cont, SCROLL, null_mut());
    }
}

/// The list indexes the pool rows show at scroll offset `y` with `n` apps: the row above the screen first.
fn window(y: i32, n: usize) -> core::ops::Range<usize> {
    let first = ((y - TOP).div_euclid(PITCH) - 1).max(0) as usize;
    first.min(n)..(first + POOL).min(n)
}

/// Moves each pool row whose place in the window shows another app. True when one moved.
unsafe fn bind(rs: &mut Rows) -> bool {
    if rs.made == 0 {
        return false;
    }
    let y = stock!(M.lv_obj_get_scroll_y, fn(Obj) -> i32)(rs.cont);
    let mut moved = false;
    for i in window(y, rs.apps.n) {
        let j = i % rs.made;
        if usize::from(rs.shows[j]) != i {
            unsafe { show(rs, j, i) };
            moved = true;
        }
    }
    moved
}

/// Pool row `j` shows app `i` of the list: its icon (read into the row's block), its title, its key, its place.
unsafe fn show(rs: &mut Rows, j: usize, i: usize) {
    let (row, block, side) = (rs.pool[j], rs.blocks[j], usize::from(rs.sides[j]));
    let get_child = stock!(M.lv_obj_get_child, fn(Obj, i32) -> Obj);
    let (img, lab) = (get_child(row, 0), get_child(row, 1));
    let pixels = unsafe { core::slice::from_raw_parts_mut(block.add(HEAD), side * side * 3) };
    if side != LIST_ICON || !read_icon(rs.apps.slots[i], pixels) {
        draw_icon(pixels, side);
    }
    let total = HEAD + side * side * 3 + size_of::<ImgDsc>() + 2 * TITLE;
    unsafe { core::arch::asm!("dsb sy", options(nostack)) };
    stock!(M.psram_cache_flush_invalidate, fn(*mut u8, u32) -> i32)(block, total as u32);
    unsafe { core::arch::asm!("dsb sy", "isb sy", options(nostack)) };
    rs.titles[j] ^= 1;
    let extra = unsafe { block.add(HEAD + side * side * 3 + size_of::<ImgDsc>()) };
    let text = unsafe { title(extra, usize::from(rs.titles[j]), &rs.apps.names[i]) };
    unsafe { *(row.add(USER_DATA) as *mut u32) = rs.apps.keys[i] };
    stock!(M.lv_obj_set_pos, fn(Obj, i32, i32) -> ())(row, LEFT, TOP + PITCH * i as i32);
    let dsc = unsafe { block.add(HEAD + side * side * 3) } as *const ImgDsc;
    stock!(M.simple_img_set_src, fn(Obj, *const ImgDsc) -> ())(img, dsc);
    stock!(LABEL_SET_STRING_DSC, fn(Obj, *const TextRec) -> ())(lab, text);
    stock!(LABEL_SCROLL_SETUP, fn(Obj, u32, i32, u32) -> ())(lab, 0, -1, 0);
    stock!(M.lv_obj_invalidate, fn(Obj) -> ())(row);
    rs.shows[j] = i as u8;
}

/// The package icon of `slot` into `pixels` (list size). False: none, or no valid package.
fn read_icon(slot: u8, pixels: &mut [u8]) -> bool {
    let mut file: fs::File = [0; 0x2C];
    if fs::open(&mut file, &slot_path(slot, false), fs::READ) < 0 {
        return false;
    }
    let mut raw = [0u8; HEADER_SIZE];
    let mut desc = [0u8; ICON_DESC];
    let ok = fs::read_exact(&mut file, &mut raw)
        && parse_header(&raw).ok().filter(|h| check_slot(h, slot).is_ok()).is_some_and(|h| {
            fs::read_exact(&mut file, &mut desc) && icon_ok(&desc, h.image_size) && fs::read_exact(&mut file, pixels)
        });
    fs::close(&mut file);
    ok
}

/// Title `which` (0 or 1) of the two after a block's descriptor at `extra`: the app's name, title cased, in a TextRec.
unsafe fn title(extra: *mut u8, which: usize, name: &[u8; 24]) -> *const TextRec {
    let at = unsafe { extra.add(which * TITLE) };
    let len = name.iter().position(|&b| b == 0).unwrap_or(name.len());
    unsafe {
        let text = core::slice::from_raw_parts_mut(at.add(NAME_AT), len + 1);
        text[..len].copy_from_slice(&name[..len]);
        text[len] = 0;
        order::title(&mut text[..len]);
        (at as *mut TextRec).write(TextRec { text: text.as_ptr(), zero: 0 });
    }
    at as *const TextRec
}

/// A row built like the stock rows (`applist_layout`), the last child of `cont`: the image shows `dsc` from `block`
/// (freed with the image), `text` next to it, `key` in its user data; the caller adds the tap. The stock fisheye takes
/// child 0 as the image and child 1 as the label, so a row without both is deleted again. None frees `block`.
fn new_row(cont: Obj, data: *mut u8, block: *mut u8, dsc: *const ImgDsc, text: *const TextRec, key: u32) -> Option<Obj> {
    let add_flag = stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ());
    let set_size = stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ());
    let add_cb = stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8);
    let row = stock!(M.lv_obj_create, fn(Obj) -> Obj)(cont);
    let img = if row.is_null() { row } else { stock!(M.simple_img_create, fn(Obj) -> Obj)(row) };
    if img.is_null() {
        if !row.is_null() {
            stock!(M.lv_obj_del, fn(Obj) -> ())(row);
        }
        free(block);
        return None;
    }
    unsafe { *(row.add(USER_DATA) as *mut u32) = key };
    add_cb(img, freed, DELETE, block);
    let lab = stock!(M.lv_label_create, fn(Obj) -> Obj)(row);
    if lab.is_null() {
        stock!(M.lv_obj_del, fn(Obj) -> ())(row); // frees the block through the image
        return None;
    }
    set_size(row, 0x18A, LIST_ICON as i32);
    add_flag(img, EVENT_BUBBLE);
    stock!(M.simple_img_set_src, fn(Obj, *const ImgDsc) -> ())(img, dsc);
    set_size(lab, 0x172 - LIST_ICON as i32, unsafe { *(data.add(LIST_LINE_HEIGHT) as *const i32) });
    stock!(M.obj_add_style, fn(Obj, *mut u8, u32) -> ())(lab, unsafe { data.add(LIST_STYLE) }, 0);
    stock!(M.lv_label_set_long_mode, fn(Obj, u32) -> ())(lab, LONG_SCROLL_CIRCULAR);
    stock!(LABEL_SET_STRING_DSC, fn(Obj, *const TextRec) -> ())(lab, text);
    stock!(LABEL_SCROLL_SETUP, fn(Obj, u32, i32, u32) -> ())(lab, 0, -1, 0);
    add_flag(lab, EVENT_BUBBLE);
    stock!(M.lv_obj_align_to, fn(Obj, Obj, u32, i32, i32) -> ())(lab, img, OUT_RIGHT_MID, 0x18, 0);
    Some(row)
}

// the name after the image block's descriptor: TextRec, then the NUL-terminated title
const NAME_AT: usize = size_of::<TextRec>();
const NAME_BYTES: usize = NAME_AT + 25;
/// The icon side of a row whose package icon found no memory (1.7 KiB instead of 27.7).
const SPARE_ICON: usize = 24;

/// The app in `slot`: its package icon (else the Apps one) in an image block, its name as a title in a TextRec after
/// it; all freed with the image.
fn app_icon(slot: u8) -> Option<(*mut u8, *const ImgDsc, *const TextRec)> {
    let mut file: fs::File = [0; 0x2C];
    if fs::open(&mut file, &slot_path(slot, false), fs::READ) < 0 {
        return None;
    }
    let mut raw = [0u8; HEADER_SIZE];
    let mut desc = [0u8; ICON_DESC];
    let header = fs::read_exact(&mut file, &mut raw)
        .then(|| parse_header(&raw).ok())
        .flatten()
        .filter(|h| check_slot(h, slot).is_ok());
    let has_icon = header.is_some_and(|h| fs::read_exact(&mut file, &mut desc) && icon_ok(&desc, h.image_size));
    let made = header.and_then(|h| {
        image_block(LIST_ICON, NAME_BYTES, |px| if has_icon { fs::read_exact(&mut file, px) } else { draw_icon(px, LIST_ICON); true })
            // short of RES memory (many apps, the Apps menu open too): a small drawn icon, so the row still shows
            .or_else(|| image_block(SPARE_ICON, NAME_BYTES, |px| { draw_icon(px, SPARE_ICON); true }))
            .map(|b| (h, b))
    });
    fs::close(&mut file);
    let (h, (block, dsc, extra)) = made?;
    let len = h.name.iter().position(|&b| b == 0).unwrap_or(h.name.len());
    unsafe {
        let name = core::slice::from_raw_parts_mut(extra.add(NAME_AT), len + 1);
        name[..len].copy_from_slice(&h.name[..len]);
        name[len] = 0;
        order::title(&mut name[..len]);
        (extra as *mut TextRec).write(TextRec { text: name.as_ptr(), zero: 0 });
    }
    Some((block, dsc, extra as *const TextRec))
}

// the Grid's icons: user data = slot + 1; the loader starts it at LAYOUT instead of showing its menu, and pops back
// here when it ends
extern "C" fn open_app(e: *mut u8) {
    open(e, LAUNCH_BACK);
}

// a long press: the loader shows only the app's sheet (widget, page, delete) and pops back here after the answer
extern "C" fn open_sheet(e: *mut u8) {
    open(e, LAUNCH_BACK | LAUNCH_SHEET);
}

// the List's rows: the event's user data is the row's own user data, the key of the app it shows now (`show`)
extern "C" fn open_row(e: *mut u8) {
    open_key(e, LAUNCH_BACK);
}

extern "C" fn open_row_sheet(e: *mut u8) {
    open_key(e, LAUNCH_BACK | LAUNCH_SHEET);
}

fn open_key(e: *mut u8, flags: u8) {
    let key = unsafe { *(stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e) as *const u32) };
    crate::ble::ram().launch_app((key >> 16) as u8, flags);
    stock!(M.view_open, fn(u32, u32) -> i32)(M.menu_view, 0);
}

fn open(e: *mut u8, flags: u8) {
    let want = stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e) as usize as u8;
    crate::ble::ram().launch_app(want - 1, flags);
    stock!(M.view_open, fn(u32, u32) -> i32)(M.menu_view, 0);
}

/// The view data and the grid's container when the stock layout has run and our icon is not there yet, with the number
/// of stock entries shown.
unsafe fn grid_state(view: *mut u8) -> Option<(*mut u8, Obj, u32)> {
    let data = unsafe { *(view.add(VIEW_DATA) as *const *mut u8) };
    if data.is_null() || unsafe { *(data as *const Obj) }.is_null() {
        return None;
    }
    let cont = unsafe { *(data.add(GRID_CONT) as *const Obj) };
    if cont.is_null() || u32::from(unsafe { *data.add(GRID_COUNT) }) != ENTRIES {
        return None;
    }
    let shown = M.applist_always_shown + (unsafe { *data.add(FLAGS) } & 7).count_ones();
    (stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(cont) == shown).then_some((data, cont, shown))
}

// One more icon after the stock ones (`applist_grid_layout`): the stock position function takes the count from the
// container and the objects from a 30-pointer array, whose next word is the container pointer (`applist_grid_cont`), so
// at most 30 objects go in (docs/recon.md, "Apps in the Grid"). FMC deletes the Recorder's icon first (stub 71), so with
// all three optional stock entries shown (27 + 3 = 30) Apps still has the 30th place.
/// `keep`: the stock icons that stay (a bit per entry); the others are deleted first, which also leaves room for Apps.
unsafe fn add_icon(view: *mut u8, keep: u32) {
    let Some((data, cont, _)) = (unsafe { grid_state(view) }) else { return };
    let child = |i: u32| stock!(M.lv_obj_get_child, fn(Obj, i32) -> Obj)(cont, i as i32);
    let count = || stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(cont);
    for i in (0..count()).rev().filter(|&i| keep >> user_data(child(i)) & 1 == 0) {
        stock!(M.lv_obj_del, fn(Obj) -> ())(child(i));
    }
    let mut shown = count();
    for i in 0..shown {
        unsafe { *(data.add(GRID_OBJS + 4 * i as usize) as *mut Obj) = child(i) };
    }
    if shown < ENTRIES {
        if let Some((block, dsc)) = icon_block(GRID_ICON) {
            if let Some(img) = new_icon(cont, block, dsc, clicked, null_mut(), 0) {
                unsafe { *(data.add(GRID_OBJS + 4 * shown as usize) as *mut Obj) = img };
                shown += 1;
            }
        }
    }
    unsafe {
        // three icons per row, GRID_ICON px apart
        let lowest = 480 - GRID_ICON as i32 * (shown as i32 + 2).div_euclid(3);
        *(data.add(GRID_LOWEST) as *mut i32) = lowest;
        let at = data.add(GRID_SCROLL) as *mut i32;
        *at = (*at).max(lowest);
    }
    stock!(GRID_PLACE, fn(*mut u8) -> ())(data);
}

/// The stock update of the Grid, then an icon per installed app, "Apps" and the stock icons in `keep` (a bit per entry).
/// The others are deleted: the stock places as many objects as the container has children, from its array of 30.
pub fn app_grid(view: *mut u8, keep: u32) {
    stock!(GRID_UPDATE, fn(*mut u8) -> ())(view);
    unsafe { icons(view, keep) };
}

unsafe fn icons(view: *mut u8, keep: u32) {
    let data = unsafe { *(view.add(VIEW_DATA) as *const *mut u8) };
    if data.is_null() || unsafe { *(data as *const Obj) }.is_null() {
        return;
    }
    let cont = unsafe { *(data.add(GRID_CONT) as *const Obj) };
    if cont.is_null() || u32::from(unsafe { *data.add(GRID_COUNT) }) != ENTRIES {
        return;
    }
    let child = |i: u32| stock!(M.lv_obj_get_child, fn(Obj, i32) -> Obj)(cont, i as i32);
    let count = || stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(cont);
    let ours = |i: u32| user_data(child(i)) & 0xFF00_0000 == MARK;
    let stays = |i: u32| !ours(i) && keep >> user_data(child(i)) & 1 != 0;
    let had = count();
    let kept = (0..had).filter(|&i| stays(i)).count();
    let Some(apps) = installed() else { return };
    let n = apps.n.min((ENTRIES as usize - 1).saturating_sub(kept));
    let want = |k: usize| if k < n { apps.keys[k] } else { MARK | APPS_ROW << 16 };
    // ours are the last children
    if had as usize == kept + n + 1 && (0..=n).all(|k| user_data(child((kept + k) as u32)) == want(k)) {
        return;
    }
    for i in (0..had).rev().filter(|&i| !stays(i)) {
        stock!(M.lv_obj_del, fn(Obj) -> ())(child(i));
    }
    for k in 0..n {
        let Some((block, dsc)) = big_icon(apps.slots[k]) else { continue };
        let user = (u32::from(apps.slots[k]) + 1) as usize as *mut u8;
        if let Some(img) = new_icon(cont, block, dsc, open_app, user, want(k)) {
            stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(img, open_sheet,
                                                                                                LONG_PRESSED, user);
        }
    }
    if let Some((block, dsc)) = icon_block(GRID_ICON) {
        new_icon(cont, block, dsc, clicked, null_mut(), want(n));
    }
    let total = count();
    for (at, i) in (kept as u32..total).chain(0..kept as u32).enumerate() {
        unsafe { *(data.add(GRID_OBJS + 4 * at) as *mut Obj) = child(i) };
    }
    unsafe {
        let lowest = 480 - GRID_ICON as i32 * (total as i32 + 2).div_euclid(3);
        *(data.add(GRID_LOWEST) as *mut i32) = lowest;
        let at = data.add(GRID_SCROLL) as *mut i32;
        *at = (*at).max(lowest); // the place the stock kept from a longer grid
    }
    stock!(GRID_PLACE, fn(*mut u8) -> ())(data);
}

/// An icon like the stock ones on the Grid: hidden until the stock places it. None frees `block`.
fn new_icon(cont: Obj, block: *mut u8, dsc: *const ImgDsc, click: extern "C" fn(*mut u8), user: *mut u8, key: u32) -> Option<Obj> {
    let add_flag = stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ());
    let add_cb = stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8);
    let img = stock!(M.simple_img_create, fn(Obj) -> Obj)(cont);
    if img.is_null() {
        free(block);
        return None;
    }
    unsafe { *(img.add(USER_DATA) as *mut u32) = key };
    add_cb(img, freed, DELETE, block);
    stock!(M.simple_img_set_src, fn(Obj, *const ImgDsc) -> ())(img, dsc);
    stock!(IMG_SET_PIVOT, fn(Obj, i32, i32) -> ())(img, GRID_ICON as i32 / 2, GRID_ICON as i32 / 2);
    add_flag(img, HIDDEN | CLICKABLE | EVENT_BUBBLE);
    add_cb(img, click, SHORT_CLICKED, user);
    Some(img)
}

/// The icon of the app in `slot` at the Grid's size.
fn big_icon(slot: u8) -> Option<(*mut u8, *const ImgDsc)> {
    let (small, dsc, _) = app_icon(slot)?;
    let big = image_block(GRID_ICON, 0, |px| {
        gfx::scale(unsafe { core::slice::from_raw_parts((*dsc).data, LIST_ICON * LIST_ICON * 3) }, LIST_ICON, px, GRID_ICON);
        true
    });
    free(small);
    big.map(|(block, dsc, _)| (block, dsc))
}

/// The Apps icon in a RES block (`image_block`).
pub(crate) fn icon_block(size: usize) -> Option<(*mut u8, *const ImgDsc)> {
    image_block(size, 0, |px| {
        draw_icon(px, size);
        true
    })
    .map(|(block, dsc, _)| (block, dsc))
}

/// A `size`² CF 5 image in a RES block: [64 B header][pixels][ImgDsc][`extra` bytes, for data that lives as long as
/// the image]; `fill` writes the pixels, false frees the block. Freed with `free(block)`.
pub(crate) fn image_block(size: usize, extra: usize, fill: impl FnOnce(&mut [u8]) -> bool) -> Option<(*mut u8, *const ImgDsc, *mut u8)> {
    let pixels_len = size * size * 3;
    let total = HEAD + pixels_len + size_of::<ImgDsc>() + extra;
    let block = crate::alloc(total as u32);
    if block.is_null() {
        return None;
    }
    let (pixels, dsc) = unsafe { (block.add(HEAD), block.add(HEAD + pixels_len) as *mut ImgDsc) };
    if !fill(unsafe { core::slice::from_raw_parts_mut(pixels, pixels_len) }) {
        free(block);
        return None;
    }
    unsafe {
        let head = core::slice::from_raw_parts_mut(block as *mut u32, HEAD / 4);
        head.fill(0);
        (head[2], head[4], head[5], head[6], head[8]) = ((HEAD + pixels_len) as u32, size as u32, size as u32, 3, pixels as u32);
        dsc.write(ImgDsc { header: 5 | (size as u32) << 10 | (size as u32) << 21, size: pixels_len as u32, data: pixels });
    }
    // pixels written through the cached PSRAM mapping must reach PSRAM before the display reads them
    unsafe { core::arch::asm!("dsb sy", options(nostack)) };
    stock!(M.psram_cache_flush_invalidate, fn(*mut u8, u32) -> i32)(block, total as u32);
    unsafe { core::arch::asm!("dsb sy", "isb sy", options(nostack)) };
    Some((block, dsc, unsafe { (dsc as *mut u8).add(size_of::<ImgDsc>()) }))
}

fn free(block: *mut u8) {
    crate::free(block);
}

extern "C" fn freed(e: *mut u8) {
    free(stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e));
}

extern "C" fn clicked(_e: *mut u8) {
    stock!(M.view_open, fn(u32, u32) -> i32)(M.menu_view, 0);
}

// Own artwork (as on the Watch Pro 2 stub): a filled circle with a 2x2 grid of rounded squares, antialiased;
// distances in 1/16 px, sizes given for a 96 px icon and scaled.
fn draw_icon(out: &mut [u8], size: usize) {
    let scale = |px: i32| px * 16 * size as i32 / 96;
    let (c, sq, gap, r) = (size as i32 * 8, scale(17), scale(6), scale(5));
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as i32 * 16 + 8 - c, y as i32 * 16 + 8 - c);
            let circle = cover(isqrt(px * px + py * py) - c);
            // each square's centre is (sq + gap) / 2 from the icon centre on both axes
            let (qx, qy) = (px.abs() - (sq + gap) / 2, py.abs() - (sq + gap) / 2);
            let (qx, qy) = (qx.abs() - (sq / 2 - r), qy.abs() - (sq / 2 - r));
            let glyph = cover(isqrt(qx.max(0).pow(2) + qy.max(0).pow(2)) + qx.max(qy).min(0) - r);
            let colour = mix(CIRCLE, GLYPH, glyph);
            let i = (y * size + x) * 3;
            out[i..i + 3].copy_from_slice(&[colour as u8, (colour >> 8) as u8, (circle * 255 / 16) as u8]);
        }
    }
}

// 0..=16 of a pixel covered by a shape whose edge is `d` (1/16 px, negative inside) from the pixel centre
fn cover(d: i32) -> i32 {
    (8 - d).clamp(0, 16)
}

fn mix(a: u16, b: u16, t: i32) -> u16 {
    let ch = |shift: u32, mask: i32| {
        let (ca, cb) = ((a >> shift) as i32 & mask, (b >> shift) as i32 & mask);
        (((ca * (16 - t) + cb * t + 8) / 16) as u16) << shift
    };
    ch(11, 31) | ch(5, 63) | ch(0, 31)
}

fn isqrt(n: i32) -> i32 {
    let mut x = n as u32;
    let mut r = 0u32;
    let mut bit = 1u32 << 30;
    while bit > x {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r as i32
}
