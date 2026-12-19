// "Custom Apps" row at the top of the stock app list (list style), built like the stock rows (docs/recon.md), and its
// icon first in Grid View; or, for a firmware that wants it (`app_rows`, `grid_apps`), a row / an icon per installed
// app and only some of the stock ones.
use core::mem::transmute;
use wp2_core::fs::{self, File};
use wp2_core::heap::{self, RES};
use crate::SLOTS;
use wp2_core::layout::{slot_path, stub_ram, LAUNCH_BACK, LAUNCH_SHEET};
use wp2_core::load::sync_psram;
use wp2_core::pkg::{check_slot, icon_ok, parse_header, HEADER_SIZE, ICON_DESC};

const STOCK_LAYOUT: u32 = 0x1005EEE5;
const OBJ_CREATE: u32 = 0x10127CFD;
const OBJ_GET_CHILD: u32 = 0x1012C3DD;
const OBJ_GET_CHILD_CNT: u32 = 0x1012C4AD;
const OBJ_GET_Y: u32 = 0x101298B9;
const OBJ_GET_Y2: u32 = 0x10129B05;
const OBJ_GET_SCROLL_Y: u32 = 0x101C6515;
const OBJ_SET_SIZE: u32 = 0x101294C9;
const OBJ_SET_X: u32 = 0x101290CD;
const OBJ_SET_OPA: u32 = 0x101C74C5;
const OBJ_ALIGN: u32 = 0x101C5DE5;
const OBJ_ALIGN_TO: u32 = 0x1012A87D;
const OBJ_ADD_FLAG: u32 = 0x10128D39;
const OBJ_ADD_EVENT_CB: u32 = 0x10125A95;
const OBJ_ADD_STYLE: u32 = 0x1012BB15;
const EVENT_SEND: u32 = 0x101259C5;
const EVENT_GET_USER_DATA: u32 = 0x101C4CA7;
const VIMG_CREATE: u32 = 0x1005A015;
const VIMG_SET_SRC: u32 = 0x1005A02D;
const VIMG_SET_ZOOM: u32 = 0x1005A2D1;
const VLABEL_CREATE: u32 = 0x1005B579;
const VLABEL_SET_LONG_MODE: u32 = 0x101ACBA5;
const VLABEL_SET_TEXT: u32 = 0x1005B70D;
const OPEN_VIEW: u32 = 0x101898BD;
const LOADER_VIEW: u32 = 0xF0;
const HIDDEN: u32 = 1;

pub const ROWS: u8 = 25;
const SHORT_CLICKED: u32 = 4;
const LONG_PRESSED: u32 = 5;
const SCROLL: u32 = 11;
const DELETE: u32 = 33;
const EVENT_BUBBLE: u32 = 0x4000;
const ALIGN_TOP_LEFT: u32 = 1;
const OUT_BOTTOM_LEFT: u32 = 0xD;
const OUT_RIGHT_MID: u32 = 0x14;

// Stock icons: LV_IMG_CF_TRUE_COLOR_ALPHA 96x96 (RGB565 LE + alpha), a filled circle with a light glyph.
pub(crate) const ICON: usize = 96;
// The emulator's GPU model reads 3-byte pixels only behind this header (cmf-watch-utils acts_vg_resource_packed);
// the firmware programs the GPU the same way for stock icons and ours.
const HEAD: usize = 64;
const CIRCLE: u16 = 0x2966;
const GLYPH: u16 = 0xF79E;

type Obj = *mut u8;

#[repr(C)]
pub(crate) struct ImgDsc {
    header: u32,
    size: u32,
    data: *const u8,
}

#[repr(C)]
pub struct TextRec {
    text: *const u8,
    zero: u32,
}

unsafe impl Sync for TextRec {}

static LABEL: TextRec = TextRec { text: b"Custom Apps\0".as_ptr(), zero: 0 };

macro_rules! stock {
    ($addr:expr, fn($($t:ty),*) -> $r:ty) => {
        unsafe { transmute::<usize, extern "C" fn($($t),*) -> $r>($addr as usize) }
    };
}

pub extern "C" fn wp2_applist_layout(view: *mut u8) -> i32 {
    let rc = stock_layout(view);
    if rc == 0 {
        unsafe { add_row(*(view.add(0x14) as *const *mut u8)) };
    }
    rc
}

/// The stock list layout; a firmware's own layout hook calls it first, then `app_rows` with the view's data.
pub fn stock_layout(view: *mut u8) -> i32 {
    stock!(STOCK_LAYOUT, fn(*mut u8) -> i32)(view)
}

/// The list's container when the stock layout built all its rows, else NULL.
fn container(data: *mut u8) -> Obj {
    let cont = unsafe { *(data.add(4) as *const Obj) };
    if cont.is_null() || unsafe { *data.add(8) } != ROWS || stock!(OBJ_GET_CHILD_CNT, fn(Obj) -> u32)(cont) != ROWS as u32 {
        return core::ptr::null_mut();
    }
    cont
}

unsafe fn add_row(data: *mut u8) {
    let cont = container(data);
    if cont.is_null() {
        return;
    }
    let Some((block, dsc)) = icon_block() else { return };
    // The row stays the last child: the stock fisheye walks children 0..24 and must keep seeing the stock rows.
    let Some(row) = new_row(cont, data, block, dsc, &LABEL, clicked, core::ptr::null_mut()) else { return };
    chain(cont, row, &[]);
}

/// A row like the stock ones, last child of `cont`, its image showing `dsc` from `block` (freed with the image),
/// `text` next to it, `click(user)` on a tap; the stock fisheye is applied to it on scroll. None frees `block`.
fn new_row(cont: Obj, data: *mut u8, block: *mut u8, dsc: *const ImgDsc, text: *const TextRec,
           click: extern "C" fn(*mut u8), user: *mut u8) -> Option<Obj> {
    let add_flag = stock!(OBJ_ADD_FLAG, fn(Obj, u32) -> ());
    let set_size = stock!(OBJ_SET_SIZE, fn(Obj, i32, i32) -> ());
    let add_cb = stock!(OBJ_ADD_EVENT_CB, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8);
    let row = stock!(OBJ_CREATE, fn(Obj) -> Obj)(cont);
    let img = if row.is_null() { row } else { stock!(VIMG_CREATE, fn(Obj) -> Obj)(row) };
    if img.is_null() {
        unsafe { heap::free(RES, block) };
        return None;
    }
    add_cb(img, freed, DELETE, block);
    set_size(row, 0x18A, ICON as i32);
    add_cb(row, click, SHORT_CLICKED, user);
    add_flag(img, EVENT_BUBBLE);
    stock!(VIMG_SET_SRC, fn(Obj, *const ImgDsc) -> ())(img, dsc);
    let lab = stock!(VLABEL_CREATE, fn(Obj) -> Obj)(row);
    set_size(lab, 0x172 - ICON as i32, unsafe { *(data.add(0x214) as *const i32) });
    stock!(OBJ_ADD_STYLE, fn(Obj, *mut u8, u32) -> ())(lab, unsafe { data.add(0x200) }, 0);
    stock!(VLABEL_SET_LONG_MODE, fn(Obj, u32) -> ())(lab, 3);
    stock!(VLABEL_SET_TEXT, fn(Obj, *const TextRec) -> ())(lab, text);
    add_flag(lab, EVENT_BUBBLE);
    stock!(OBJ_ALIGN_TO, fn(Obj, Obj, u32, i32, i32) -> ())(lab, img, OUT_RIGHT_MID, 0x18, 0);
    add_cb(cont, fisheye, SCROLL, row);
    Some(row)
}

/// Lays the list out from the top: `first` (our first row), the rows of ours after it (children 25.. in order),
/// then every stock row that is not hidden; `hidden` are stock row indices. Then one scroll event runs the fisheye.
fn chain(cont: Obj, first: Obj, hidden: &[u8]) {
    let get_child = stock!(OBJ_GET_CHILD, fn(Obj, i32) -> Obj);
    let align_to = stock!(OBJ_ALIGN_TO, fn(Obj, Obj, u32, i32, i32) -> ());
    stock!(OBJ_ALIGN, fn(Obj, u32, i32, i32) -> ())(first, ALIGN_TOP_LEFT, 0x10, 0x50);
    let mut prev = first;
    let count = stock!(OBJ_GET_CHILD_CNT, fn(Obj) -> u32)(cont) as i32;
    let ours = (ROWS as i32..count).map(|i| get_child(cont, i)).filter(|&r| r != first);
    let stock_rows = (0..ROWS).filter(|i| !hidden.contains(i)).map(|i| get_child(cont, i.into()));
    for r in ours.chain(stock_rows) {
        align_to(r, prev, OUT_BOTTOM_LEFT, 0, 8);
        prev = r;
    }
    stock!(EVENT_SEND, fn(Obj, u32, *mut u8) -> u32)(cont, SCROLL, core::ptr::null_mut());
}

/// A row per installed app at the top of the list (its package icon, else the Custom Apps one, and its name; a tap
/// starts it, its end comes back here), then the stock rows whose index is in `keep` (stock order, docs/firmwares.md
/// lists them). Apps in slot order. Without the stock rows built, the list stays stock.
pub fn app_rows(data: *mut u8, keep: &[u8]) {
    let cont = container(data);
    if cont.is_null() {
        return;
    }
    let mut first: Obj = core::ptr::null_mut();
    for slot in 0..SLOTS {
        if let Some(row) = app_row(cont, data, slot) {
            first = if first.is_null() { row } else { first };
        }
    }
    let mut hidden = [0u8; ROWS as usize];
    let mut n = 0;
    for i in (0..ROWS).filter(|i| !keep.contains(i)) {
        stock!(OBJ_ADD_FLAG, fn(Obj, u32) -> ())(stock!(OBJ_GET_CHILD, fn(Obj, i32) -> Obj)(cont, i.into()), HIDDEN);
        hidden[n] = i;
        n += 1;
    }
    if first.is_null() {
        // no app: the first kept stock row goes to the top
        let Some(top) = (0..ROWS).find(|i| keep.contains(i)) else { return };
        first = stock!(OBJ_GET_CHILD, fn(Obj, i32) -> Obj)(cont, top.into());
        hidden[n] = top;
        n += 1;
    }
    chain(cont, first, &hidden[..n]);
}

// the name after the image block's descriptor: TextRec, then the NUL-terminated name
const NAME_AT: usize = size_of::<TextRec>();
const NAME_BYTES: usize = NAME_AT + 25;

fn app_row(cont: Obj, data: *mut u8, slot: u8) -> Option<Obj> {
    let (block, dsc, text) = app_icon(slot)?;
    new_row(cont, data, block, dsc, text, open_app, app_user(slot)).inspect(|&row| long_press(row, slot))
}

/// A long press on an app's row or icon opens its action sheet in the loader (SHORT_CLICKED does not follow it)
fn long_press(obj: Obj, slot: u8) {
    stock!(OBJ_ADD_EVENT_CB, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(obj, open_sheet, LONG_PRESSED,
                                                                                       app_user(slot));
}

fn app_user(slot: u8) -> *mut u8 {
    (u32::from(slot) + 1) as usize as *mut u8
}

/// The app in `slot`: its package icon (else the Custom Apps one) in an image block, its name in a TextRec after it.
fn app_icon(slot: u8) -> Option<(*mut u8, *const ImgDsc, *const TextRec)> {
    let path = slot_path(slot, false);
    let mut file: File = [0; 0x2C];
    if fs::open(&mut file, &path, fs::READ) < 0 {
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
        image_block_extra(ICON, NAME_BYTES, |px| if has_icon { fs::read_exact(&mut file, px) } else { draw_icon(px); true })
            .map(|b| (h, b))
    });
    fs::close(&mut file);
    let (h, (block, dsc, extra)) = made?;
    let len = h.name.iter().position(|&b| b == 0).unwrap_or(h.name.len());
    unsafe {
        let name = extra.add(NAME_AT);
        core::ptr::copy_nonoverlapping(h.name.as_ptr(), name, len);
        *name.add(len) = 0;
        (extra as *mut TextRec).write(TextRec { text: name, zero: 0 });
    }
    Some((block, dsc, extra as *const TextRec))
}

// Grid View: the stock "waterfall" style (descriptor 0x101EB184, layout 0x1005F180). Its view data: the 25 stock
// icons' descriptors at +4, the icon objects (a stock heap array) at +0x130, the container +0x134, their count
// +0x13C, the left column's x +0x148 and the column gap +0x14C. Icon i sits in row i / 3: i % 3 == 0 in the middle,
// 1 on the left and 2 on the right, half a row lower. The scroll handler (0x1004ABB0) zooms the first count icons
// and bends the side columns by setting x of every left icon and of the one after it.
const GRID_STOCK_LAYOUT: u32 = 0x1005F181;
const STOCK_ALLOC: u32 = 0x10146A3D; // (size) -> zeroed block of the heap the stock layout takes its array from
const STOCK_FREE: u32 = 0x101CE04B;
const OBJ_SET_POS: u32 = 0x1012926D;
const OBJ_UPDATE_LAYOUT: u32 = 0x1012A849;
const OBJ_SCROLL_TO_Y: u32 = 0x1012B381;
const VIMG_SET_PIVOT: u32 = 0x1005A119;
const CLICKABLE: u32 = 2;
const G_OBJS: usize = 0x130;
const G_CONT: usize = 0x134;
const G_COUNT: usize = 0x13C;
const G_X0: usize = 0x148;
const G_GAP: usize = 0x14C;

/// The stock Grid View layout; a firmware's own grid hook calls it first, then `grid_apps` with the view's data.
pub fn grid_stock_layout(view: *mut u8) -> i32 {
    stock!(GRID_STOCK_LAYOUT, fn(*mut u8) -> i32)(view)
}

pub extern "C" fn wp2_applist_grid(view: *mut u8) -> i32 {
    let rc = grid_stock_layout(view);
    if rc == 0 {
        let data = unsafe { *(view.add(0x14) as *const *mut u8) };
        let cont = grid_container(data);
        if let Some(icon) = icon_block().and_then(|(block, dsc)| grid_icon(cont, block, dsc, clicked, core::ptr::null_mut())) {
            grid(data, cont, &[icon], |_| true);
        }
    }
    rc
}

/// An icon per installed app first (slot order; a tap starts it, its end comes back here), then the stock icons whose
/// index is in `keep`. Without the stock icons built, the grid stays stock.
pub fn grid_apps(data: *mut u8, keep: &[u8]) {
    let cont = grid_container(data);
    let mut ours: [Obj; SLOTS as usize] = [core::ptr::null_mut(); SLOTS as usize];
    let mut n = 0;
    for slot in 0..SLOTS {
        if let Some(img) = app_icon(slot).and_then(|(block, dsc, _)| grid_icon(cont, block, dsc, open_app, app_user(slot))) {
            long_press(img, slot);
            ours[n] = img;
            n += 1;
        }
    }
    grid(data, cont, &ours[..n], |i| keep.contains(&i));
}

/// The grid's container when the stock layout built all its icons, else NULL (then nothing gets created).
fn grid_container(data: *mut u8) -> Obj {
    let (objs, cont, count) = unsafe {
        (*(data.add(G_OBJS) as *const *mut Obj), *(data.add(G_CONT) as *const Obj), *(data.add(G_COUNT) as *const u32))
    };
    if objs.is_null() || count != ROWS as u32 { core::ptr::null_mut() } else { cont }
}

/// An icon like the stock ones on `cont` (none when `cont` is NULL), showing `dsc` from `block` (freed with it),
/// `click(user)` on a tap. None frees `block`.
fn grid_icon(cont: Obj, block: *mut u8, dsc: *const ImgDsc, click: extern "C" fn(*mut u8), user: *mut u8) -> Option<Obj> {
    let img = if cont.is_null() { cont } else { stock!(VIMG_CREATE, fn(Obj) -> Obj)(cont) };
    if img.is_null() {
        unsafe { heap::free(RES, block) };
        return None;
    }
    let add_cb = stock!(OBJ_ADD_EVENT_CB, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8);
    add_cb(img, freed, DELETE, block);
    stock!(VIMG_SET_SRC, fn(Obj, *const ImgDsc) -> ())(img, dsc);
    stock!(VIMG_SET_PIVOT, fn(Obj, i32, i32) -> ())(img, ICON as i32 / 2, ICON as i32 / 2);
    add_cb(img, click, SHORT_CLICKED, user);
    stock!(OBJ_ADD_FLAG, fn(Obj, u32) -> ())(img, CLICKABLE);
    Some(img)
}

/// Lays the grid out again from the top: `ours`, then the stock icons `keep` takes, in a new icon array (the view's
/// unload frees it like the stock one); every other stock icon is hidden.
fn grid(data: *mut u8, cont: Obj, ours: &[Obj], keep: impl Fn(u8) -> bool) {
    let add_flag = stock!(OBJ_ADD_FLAG, fn(Obj, u32) -> ());
    let old = unsafe { *(data.add(G_OBJS) as *const *mut Obj) };
    let total = ours.len() + (0..ROWS).filter(|&i| keep(i)).count();
    // one more for the neighbour the scroll handler reads after a last icon on the left
    let objs = stock!(STOCK_ALLOC, fn(u32) -> *mut Obj)(4 * (total as u32 + 1));
    if objs.is_null() {
        ours.iter().for_each(|&o| add_flag(o, HIDDEN));
        return;
    }
    let (w, pitch, x0, gap) = unsafe {
        let w = (*(data.add(4) as *const u32) >> 10 & 0x7FF) as i32;
        let h = (*(data.add(6) as *const u16) >> 5) as i32;
        (w, h + 0x28, *(data.add(G_X0) as *const i32), *(data.add(G_GAP) as *const i32))
    };
    let mut n = 0;
    let mut place = |o: Obj| {
        let (x, y) = grid_pos(n as i32, w, pitch, x0, gap);
        stock!(OBJ_SET_POS, fn(Obj, i32, i32) -> ())(o, x, y);
        unsafe { *objs.add(n) = o };
        n += 1;
    };
    ours.iter().for_each(|&o| place(o));
    for i in 0..ROWS {
        let o = unsafe { *old.add(i.into()) };
        if keep(i) { place(o) } else { add_flag(o, HIDDEN) }
    }
    if n % 3 == 2 {
        let pad = stock!(OBJ_CREATE, fn(Obj) -> Obj)(cont);
        if !pad.is_null() {
            add_flag(pad, HIDDEN);
        }
        unsafe { *objs.add(n) = if pad.is_null() { *objs.add(n - 1) } else { pad } };
    }
    unsafe {
        *(data.add(G_OBJS) as *mut *mut Obj) = objs;
        *(data.add(G_COUNT) as *mut u32) = n as u32;
    }
    stock!(STOCK_FREE, fn(*mut Obj) -> ())(old);
    stock!(OBJ_UPDATE_LAYOUT, fn(Obj) -> ())(cont);
    // the restored scroll position, within what is left of the grid
    stock!(OBJ_SCROLL_TO_Y, fn(Obj, i32, u32) -> ())(cont, stock!(OBJ_GET_SCROLL_Y, fn(Obj) -> i32)(cont), 0);
    stock!(EVENT_SEND, fn(Obj, u32, *mut u8) -> u32)(cont, SCROLL, core::ptr::null_mut());
}

fn grid_pos(i: i32, w: i32, pitch: i32, x0: i32, gap: i32) -> (i32, i32) {
    let y = i / 3 * pitch;
    match i % 3 {
        0 => (x0 + w + gap, y),
        1 => (x0, y + pitch / 2),
        _ => (x0 + 2 * (w + gap), y + pitch / 2),
    }
}

// user data = slot + 1: the loader starts it at LAYOUT instead of showing its menu (as a widget tap, card.rs)
extern "C" fn open_app(e: *mut u8) {
    let want = stock!(EVENT_GET_USER_DATA, fn(*mut u8) -> *mut u8)(e) as usize as u8;
    stub_ram().launch = want | LAUNCH_BACK;
    stock!(OPEN_VIEW, fn(u32, u32) -> i32)(LOADER_VIEW, 0);
}

// as open_app, but the loader shows the app's action sheet (widget, page, delete) and then pops back here
extern "C" fn open_sheet(e: *mut u8) {
    let want = stock!(EVENT_GET_USER_DATA, fn(*mut u8) -> *mut u8)(e) as usize as u8;
    stub_ram().launch = want | LAUNCH_BACK | LAUNCH_SHEET;
    stock!(OPEN_VIEW, fn(u32, u32) -> i32)(LOADER_VIEW, 0);
}

/// The Custom Apps icon in a RES block (`image_block`). Freed with `heap::free(RES, block)`.
pub(crate) fn icon_block() -> Option<(*mut u8, *const ImgDsc)> {
    image_block(ICON, |px| {
        draw_icon(px);
        true
    })
}

/// A `side`² CF 5 image in a RES block: [64 B header like the stock resource cache's][pixels, 64-byte aligned like
/// the stock icons][ImgDsc]; `fill` writes the pixels, false frees the block. Freed with `heap::free(RES, block)`.
pub(crate) fn image_block(side: usize, fill: impl FnOnce(&mut [u8]) -> bool) -> Option<(*mut u8, *const ImgDsc)> {
    image_block_extra(side, 0, fill).map(|(block, dsc, _)| (block, dsc))
}

/// `image_block` with `extra` bytes after the descriptor (4-aligned), for data that lives as long as the image.
fn image_block_extra(side: usize, extra: usize, fill: impl FnOnce(&mut [u8]) -> bool)
    -> Option<(*mut u8, *const ImgDsc, *mut u8)> {
    let pixels = side * side * 3;
    let size = HEAD + pixels + size_of::<ImgDsc>() + extra;
    let block = heap::alloc(RES, size as u32, 0x40);
    if block.is_null() {
        return None;
    }
    let (px, dsc) = unsafe { (block.add(HEAD), block.add(HEAD + pixels) as *mut ImgDsc) };
    if !fill(unsafe { core::slice::from_raw_parts_mut(px, pixels) }) {
        unsafe { heap::free(RES, block) };
        return None;
    }
    unsafe {
        let head = core::slice::from_raw_parts_mut(block as *mut u32, HEAD / 4);
        head.fill(0);
        (head[2], head[4], head[5], head[6], head[8]) = ((HEAD + pixels) as u32, side as u32, side as u32, 3, px as u32);
        dsc.write(ImgDsc { header: 5 | (side as u32) << 10 | (side as u32) << 21, size: pixels as u32, data: px });
    }
    sync_psram(block, size as u32);
    Some((block, dsc, unsafe { (dsc as *mut u8).add(size_of::<ImgDsc>()) }))
}

// The stock fisheye (0x1005ED98) for our row: x shift, icon zoom and label opacity by distance from the centre.
extern "C" fn fisheye(e: *mut u8) {
    let row = stock!(EVENT_GET_USER_DATA, fn(*mut u8) -> Obj)(e);
    let cont = unsafe { *(row.add(4) as *const Obj) };
    let get_child = stock!(OBJ_GET_CHILD, fn(Obj, i32) -> Obj);
    let mid = (stock!(OBJ_GET_Y, fn(Obj) -> i32)(row) + stock!(OBJ_GET_Y2, fn(Obj) -> i32)(row)) >> 1;
    let d = (mid - 233 - stock!(OBJ_GET_SCROLL_Y, fn(Obj) -> i32)(cont)).abs();
    let Some((x, zoom, opa)) = shape(d) else { return };
    stock!(VIMG_SET_ZOOM, fn(Obj, u32) -> ())(get_child(row, 0), zoom);
    stock!(OBJ_SET_OPA, fn(Obj, u32, u32) -> ())(get_child(row, 1), opa, 0);
    stock!(OBJ_SET_X, fn(Obj, i32) -> ())(row, x);
}

fn shape(d: i32) -> Option<(i32, u32, u32)> {
    match d {
        0..104 => Some((d * 4 / 13 + 16, 0x100, 0xFF)),
        104..281 => Some(((d - 104) * 25 / 48 + 48, (256 - (90 * d - 9360) / 177) as u32, (255 - (180 * d - 18720) / 177) as u32)),
        _ => None,
    }
}

extern "C" fn freed(e: *mut u8) {
    let block = stock!(EVENT_GET_USER_DATA, fn(*mut u8) -> *mut u8)(e);
    unsafe { heap::free(RES, block) };
}

extern "C" fn clicked(_e: *mut u8) {
    stock!(OPEN_VIEW, fn(u32, u32) -> i32)(LOADER_VIEW, 0);
}

// Own artwork: a filled circle with a 2x2 grid of rounded squares, antialiased; distances in 1/16 px.
fn draw_icon(out: &mut [u8]) {
    const C: i32 = ICON as i32 * 8;
    const SQ: i32 = 17 * 16;
    const GAP: i32 = 6 * 16;
    const R: i32 = 5 * 16;
    for y in 0..ICON {
        for x in 0..ICON {
            let (px, py) = (x as i32 * 16 + 8 - C, y as i32 * 16 + 8 - C);
            let circle = cover(isqrt(px * px + py * py) - C);
            // each square's centre is (SQ + GAP) / 2 from the icon centre on both axes
            let (qx, qy) = (px.abs() - (SQ + GAP) / 2, py.abs() - (SQ + GAP) / 2);
            let (qx, qy) = (qx.abs() - (SQ / 2 - R), qy.abs() - (SQ / 2 - R));
            let glyph = cover(isqrt(qx.max(0).pow(2) + qy.max(0).pow(2)) + qx.max(qy).min(0) - R);
            let c = mix(CIRCLE, GLYPH, glyph);
            let i = (y * ICON + x) * 3;
            out[i..i + 3].copy_from_slice(&[c as u8, (c >> 8) as u8, (circle * 255 / 16) as u8]);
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
