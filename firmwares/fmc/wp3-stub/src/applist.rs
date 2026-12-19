// The stock app list of the Watch 3 Pro (jx402_08 1.0.1.77). List style: a row per installed app first (its package
// icon and its name as a title, in the phone's order, docs/app-order.md), then the "Apps" row, then the stock rows; a
// tap on an app row starts the app through the loader and its end comes back to the list (LAUNCH_BACK, as on the
// Watch Pro 2, docs/firmwares.md "Stock app list"); a long press opens the app's sheet there (stub 23). Grid style: the "Apps" icon only. A tap on "Apps" opens the stub's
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
use wp2_core::layout::{slot_path, LAUNCH_BACK, LAUNCH_SHEET, LOADER_SLOT};
use wp2_core::model::WP3 as M;
use wp2_core::order::{self, Order, Scan};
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
const ALIGN_TOP_LEFT: u32 = 1;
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

pub extern "C" fn wp3_applist_list(view: *mut u8) {
    stock!(LIST_UPDATE, fn(*mut u8) -> ())(view);
    unsafe { rows(view) };
}

pub extern "C" fn wp3_applist_grid(view: *mut u8) {
    stock!(GRID_UPDATE, fn(*mut u8) -> ())(view);
    unsafe { add_icon(view) };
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

fn installed() -> Apps {
    let mut a = Apps { n: 0, slots: [0; SLOTS as usize], keys: [0; SLOTS as usize], names: [[0; 24]; SLOTS as usize] };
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
        let order = loader_order();
        // insertion sort: few entries, and core's sort is large
        let rank = |a: &Apps, i: usize| (order::place(&a.names[i], &order), a.slots[i]);
        for i in 1..a.n {
            let mut j = i;
            while j > 0 && rank(&a, j) < rank(&a, j - 1) {
                a.slots.swap(j, j - 1);
                a.keys.swap(j, j - 1);
                a.names.swap(j, j - 1);
                j -= 1;
            }
        }
    }
    a
}

/// The phone's order from the installed loader package (docs/app-order.md); none = slot order. A loader from before
/// stub 22 carries 16 names (`Scan` tells by the table's end marker).
fn loader_order() -> Order<{ SLOTS as usize }> {
    const CHUNK: usize = 512;
    let none = [[0u8; 24]; SLOTS as usize];
    let block = crate::alloc((CHUNK + size_of::<Scan<{ SLOTS as usize }>>()) as u32);
    if block.is_null() {
        return none;
    }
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
    let order = scan.order();
    free(block);
    order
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

// Our rows after the stock ones: kept when they match the apps installed now, else replaced. The stock fisheye walks
// every child, so ours zoom like the stock rows.
unsafe fn rows(view: *mut u8) {
    let Some((data, cont, shown)) = (unsafe { list_state(view) }) else { return };
    let get_child = stock!(M.lv_obj_get_child, fn(Obj, i32) -> Obj);
    let count = stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(cont);
    let ours = |i: u32| user_data(get_child(cont, i as i32));
    if (shown..count).any(|i| ours(i) & 0xFF00_0000 != MARK) {
        return; // a child we did not make: leave the list stock
    }
    let apps = installed();
    let want = |k: usize| if k < apps.n { apps.keys[k] } else { MARK | APPS_ROW << 16 };
    if count as usize == shown as usize + apps.n + 1 && (0..=apps.n).all(|k| ours(shown + k as u32) == want(k)) {
        return;
    }
    for i in (shown..count).rev() {
        stock!(M.lv_obj_del, fn(Obj) -> ())(get_child(cont, i as i32));
    }
    for k in 0..apps.n {
        if let Some((block, dsc, text)) = app_icon(apps.slots[k]) {
            let user = (u32::from(apps.slots[k]) + 1) as usize as *mut u8;
            if let Some(row) = new_row(cont, data, block, dsc, text, open_app, user, apps.keys[k]) {
                // stub 23: a long press opens the app's sheet in the loader (SHORT_CLICKED does not follow it)
                stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(row, open_sheet,
                                                                                                    LONG_PRESSED, user);
            }
        }
    }
    if let Some((block, dsc)) = icon_block(LIST_ICON) {
        new_row(cont, data, block, dsc, &LABEL, clicked, null_mut(), MARK | APPS_ROW << 16);
    }
    // ours first, then the stock rows in their order
    let align_to = stock!(M.lv_obj_align_to, fn(Obj, Obj, u32, i32, i32) -> ());
    let count = stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(cont);
    let mut prev: Obj = null_mut();
    for i in (shown..count).chain(0..shown) {
        let r = get_child(cont, i as i32);
        if prev.is_null() {
            stock!(M.lv_obj_align, fn(Obj, u32, i32, i32) -> ())(r, ALIGN_TOP_LEFT, 0x10, 0x50);
        } else {
            align_to(r, prev, OUT_BOTTOM_LEFT, 0, 8);
        }
        prev = r;
    }
    stock!(M.event_send, fn(Obj, u32, *mut u8) -> u32)(cont, SCROLL, null_mut());
}

/// A row built like the stock rows (`applist_layout`), the last child of `cont`: the image shows `dsc` from `block`
/// (freed with the image), `text` next to it, `click(user)` on a tap, `key` in its user data. The stock fisheye takes
/// child 0 as the image and child 1 as the label, so a row without both is deleted again. None frees `block`.
fn new_row(cont: Obj, data: *mut u8, block: *mut u8, dsc: *const ImgDsc, text: *const TextRec,
           click: extern "C" fn(*mut u8), user: *mut u8, key: u32) -> Option<Obj> {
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
    add_cb(row, click, SHORT_CLICKED, user);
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

// user data = slot + 1: the loader starts it at LAYOUT instead of showing its menu, and pops back here when it ends
extern "C" fn open_app(e: *mut u8) {
    let want = stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e) as usize as u8;
    crate::ble::ram().launch = want | LAUNCH_BACK;
    stock!(M.view_open, fn(u32, u32) -> i32)(M.menu_view, 0);
}

// a long press: the loader shows only the app's sheet (widget, page, delete) and pops back here after the answer
extern "C" fn open_sheet(e: *mut u8) {
    let want = stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e) as usize as u8;
    crate::ble::ram().launch = want | LAUNCH_BACK | LAUNCH_SHEET;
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
// container and the objects from a 30-pointer array, so the entry needs a stock entry to be hidden. Known limitation:
// with all three optional stock entries shown (27 + 3 = 30) the Grid has no Apps icon (the List still has its row).
// The array is full then and the word after it is the container pointer (`applist_grid_cont`), so a 31st object
// cannot go in, and the place function would read that word as the 31st object (docs/recon.md, "Apps in the Grid").
unsafe fn add_icon(view: *mut u8) {
    let Some((data, cont, shown)) = (unsafe { grid_state(view) }) else { return };
    if shown >= ENTRIES {
        return;
    }
    let Some((block, dsc)) = icon_block(GRID_ICON) else { return };
    let add_flag = stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ());
    let add_cb = stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8);
    let img = stock!(M.simple_img_create, fn(Obj) -> Obj)(cont);
    if img.is_null() {
        free(block);
        return;
    }
    unsafe { *(data.add(GRID_OBJS + 4 * shown as usize) as *mut Obj) = img };
    add_cb(img, freed, DELETE, block);
    stock!(M.simple_img_set_src, fn(Obj, *const ImgDsc) -> ())(img, dsc);
    stock!(IMG_SET_PIVOT, fn(Obj, i32, i32) -> ())(img, GRID_ICON as i32 / 2, GRID_ICON as i32 / 2);
    add_flag(img, HIDDEN);
    add_cb(img, clicked, SHORT_CLICKED, core::ptr::null_mut());
    add_flag(img, CLICKABLE);
    add_flag(img, EVENT_BUBBLE);
    // three icons per row, GRID_ICON px apart
    let pitch = GRID_ICON as i32;
    unsafe { *(data.add(GRID_LOWEST) as *mut i32) = 480 - pitch * ((shown as i32 + 3) / 3) };
    stock!(GRID_PLACE, fn(*mut u8) -> ())(data);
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
