// The app widget on the cards left of the watch face (Watch 3 Pro 1.0.1.77; docs/recon.md "Watch 3 Pro (1.0.1.77):
// widget cards and app pages"). The stock registry is full (ids 0..0x17, one reader that bounds the id), so the patch
// copies it after the stub, adds WIDGET as id 0x18 (`model::WP3.wgt_free_id`) and raises the reader's bound
// (src/wp2apps/firmware.py, add_stub_wp3). The stock card view lays the widget out as on the Watch Pro 2: a wide
// (class 3, 374x180) container, `user_data` = the card entry's param, our callbacks fill it, a tap calls `tap` with
// the container. param 0 is "Apps", N the app in slot N - 1 with its widget record (docs/app-guide.md, "Widget");
// the same records and the same drawing as fw/wp2-stub/src/card.rs, at this model's addresses and size.
use core::mem::transmute;
use core::ptr::null_mut;
use wp2_core::layout::{slot_path, widget_path, WIDGET_REC, WIDGET_TITLE};
use wp2_core::model::WP3 as M;
use wp2_core::pkg::{file_size, parse_header, HEADER_SIZE};
use wp2_core::widget::{
    card, code_colors, code_line_at, code_pixels, icon_at, trailer_head, Card, CAPTION, CODE_PAPER, CODE_PX, CODE_TITLE_AT,
    COLUMN, COLUMNS_AT, ICON_SIDE, REC_MAX, TRAILER_HEAD,
};

use crate::applist::{icon_block, image_block, ImgDsc};
use crate::fs::{self, File};

/// size class 3 (the stock size table 0x10201E04: 0/1 = 180x180, 2 = 180x374, 3 = 374x180, 4 = 374x374); every stock
/// widget on this model is class 0, the layout takes any of the five
const WIDE: u8 = 3;
const W: i32 = 374;
const H: i32 = 180;
/// the Apps tile's icon (the stock list's 96 px), centred vertically
const ICON: usize = M.applist_list_icon as usize;
const PAD: i32 = (H - ICON as i32) / 2;

const STYLE_RADIUS: u32 = 0x0B;
const STYLE_BG_COLOR: u32 = 0x20;
const STYLE_BG_OPA: u32 = 0x21;
const STYLE_BORDER_COLOR: u32 = 0x30;
const STYLE_BORDER_WIDTH: u32 = 0x32;
const STYLE_TEXT_COLOR: u32 = 0x55;
const STYLE_TEXT_FONT: u32 = 0x57;
const STYLE_TEXT_ALIGN: u32 = 0x5B;
/// `LV_TEXT_ALIGN_CENTER`
const CENTER: u32 = 2;
const LONG_DOT: u32 = 1;
/// `LV_SIZE_CONTENT`, `LV_RADIUS_CIRCLE`, `LV_ALIGN_OUT_RIGHT_TOP`, `LV_OBJ_FLAG_CLICKABLE` and `_SCROLLABLE`
const CONTENT: i32 = 0x2000_07D1;
const CIRCLE: u32 = 0x7FFF;
const OUT_RIGHT_TOP: u32 = 0x13;
const CLICKABLE: u32 = 1 << 1;
const SCROLLABLE: u32 = 1 << 4;
/// clicks on the icon and the text reach the container and its stock tap handler
const EVENT_BUBBLE: u32 = 0x4000;
/// the stock tiles' grey (emulator frame of a stock card, docs/recon.md)
const CARD_BG: u32 = 0x2966;
const WHITE: u32 = 0xFFFF;
/// an app widget's title, as the stock cards' grey captions
const GREY: u32 = 0x9CF3;
const USER_DATA: usize = M.lv_obj_user_data as usize;
const TEXT: &[u8] = b"Apps\0";

type Obj = *mut u8;

macro_rules! stock {
    ($addr:expr, fn($($t:ty),*) -> $r:ty) => {
        unsafe { transmute::<usize, extern "C" fn($($t),*) -> $r>($addr as usize) }
    };
}

/// A wgt_reg entry: {u8 id, u8 size class, u16 state size, u32 resource scene, u32 tap action, 5 callbacks}, as on the
/// Watch Pro 2 (the 24 stock entries at 0x1021C38C..; the layout 0x10094C08 reads class at +1, state at +2, tap at
/// +8, create at +0x10 and update at +0x14)
#[repr(C)]
pub struct WgtReg {
    id: u8,
    class: u8,
    state: u16,
    scene: u32,
    /// a view id < 0x118, or a function the stock click handler (0x101CD002) tail-calls with r0 = the container
    tap: extern "C" fn(Obj),
    delete: extern "C" fn(*mut Ctx) -> i32,
    create: extern "C" fn(*mut Ctx) -> i32,
    update: extern "C" fn(*mut Ctx) -> i32,
    focus: extern "C" fn(*mut Ctx, u32) -> i32,
    reload: extern "C" fn(*mut Ctx, u32) -> i32,
}

unsafe impl Sync for WgtReg {}

/// The card view's per-widget record (view data + 0x28 + 0x20 k): 16 bytes of the presenter, then the container, the
/// state and the widget id (the layout stores them at +0x10, +0x14, +0x18)
#[repr(C)]
pub struct Ctx {
    presenter: [u32; 4],
    obj: Obj,
    state: *mut State,
    id: u16,
}

/// Per tile: up to two fonts and, for `columns`, 4 × (caption, icon, value with its degree ring and the text after it)
/// objects and 4 icon blocks.
#[repr(C)]
pub struct State {
    font: [[u32; 16]; 2],
    font_open: [u32; 2],
    objs: [Obj; OBJS],
    blocks: [*mut u8; 4],
    /// `widget_generation` when this card was drawn
    drawn_generation: u32,
}

const OBJS: usize = 20;
/// a text card's title: up to two degree rings; its value takes the other objects (up to seven)
const TITLE_OBJS: usize = 5;
/// objects per column: caption, icon, value, ring, the value's rest
const PER_COLUMN: usize = 5;

/// size class 4: a card of its own, 374x374
const FULL: u8 = 4;
const FULL_SIDE: i32 = 374;

/// The same widget the full size, for apps that declare `F_WIDGET_FULL` (`cards::Fmt::app_widget_full`): a `code`
/// record is a round card there (`code_full`), anything else is drawn as on the wide tile.
pub static WIDGET_FULL: WgtReg = WgtReg {
    id: wp2_core::cards::WP3.app_widget_full.unwrap(),
    class: FULL,
    state: size_of::<State>() as u16,
    scene: 0,
    tap,
    delete,
    create,
    update,
    focus,
    reload,
};

pub static WIDGET: WgtReg = WgtReg {
    id: M.wgt_free_id.unwrap() as u8,
    class: WIDE,
    state: size_of::<State>() as u16,
    scene: 0,
    tap,
    delete,
    create,
    update,
    focus,
    reload,
};

fn style(obj: Obj, prop: u32, value: u32) {
    stock!(M.lv_obj_set_local_style_prop, fn(Obj, u32, u32, u32) -> ())(obj, prop, value, 0)
}

fn param(obj: Obj) -> u16 {
    unsafe { (obj.add(USER_DATA) as *const u16).read_unaligned() }
}

/// `font_open_stock` as the stock widgets (it adds their line spacing to font24M and others, by path pointer)
fn open_font(s: &mut State, i: usize, path: u32) -> *const u32 {
    s.font_open[i] = (stock!(M.font_open_stock, fn(*mut u32, u32) -> i32)(s.font[i].as_mut_ptr(), path) == 0) as u32;
    if s.font_open[i] != 0 { s.font[i].as_ptr() } else { core::ptr::null() }
}

fn line(font: *const u32) -> i32 {
    if font.is_null() { 32 } else { unsafe { *font.add(2) as i32 } }.clamp(1, H)
}

#[allow(clippy::too_many_arguments)]
fn label(parent: Obj, font: *const u32, text: *const u8, color: u32, x: i32, y: i32, w: i32, h: i32) -> Obj {
    let label = stock!(M.lv_label_create, fn(Obj) -> Obj)(parent);
    if label.is_null() {
        return label;
    }
    stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ())(label, EVENT_BUBBLE);
    if !font.is_null() {
        style(label, STYLE_TEXT_FONT, font as u32);
    }
    style(label, STYLE_TEXT_COLOR, color);
    stock!(M.lv_label_set_long_mode, fn(Obj, u32) -> ())(label, LONG_DOT);
    stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(label, text);
    stock!(M.lv_obj_set_pos, fn(Obj, i32, i32) -> ())(label, x, y);
    stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(label, w, h);
    label
}

/// The 3 Pro's fonts have no degree sign, neither `°` nor `º` (emulator frames of font24M and font32M, 2026-12-19), so
/// each one (C2 B0 or C2 BA) is drawn as a ring, as Weather's own screen does: the text before it, a ring of `ring` px
/// right of it at its top, the text after it, and so on while `objs` has room for another ring and label (the rest of
/// the text then stays in the last label, its marks undrawn). `text` is NUL-terminated and is cut at each mark. A
/// text with a second line (0A) is one label: the ring would follow its widest line, not the mark.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn degree_label(objs: &mut [Obj], parent: Obj, font: *const u32, text: &mut [u8], color: u32, x: i32, y: i32, w: i32,
                h: i32, ring: i32) {
    let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let with_nul = end + usize::from(end < text.len());
    let text = &mut text[..with_nul];
    if text[..end].contains(&b'\n') || mark(&text[..end]).is_none() {
        objs[0] = label(parent, font, text.as_ptr(), color, x, y, w, h);
        return;
    }
    let (mut from, mut i) = (0, 0);
    let mut prev: Obj = null_mut();
    loop {
        // a ring and the next label need two more objects
        let cut = mark(&text[from..end]).filter(|_| i + 3 <= objs.len()).map(|at| from + at);
        if let Some(at) = cut {
            text[at] = 0;
        }
        let part = label(parent, font, text[from..].as_ptr(), color, x, y, CONTENT, h);
        objs[i] = part;
        if part.is_null() {
            return;
        }
        if !prev.is_null() {
            stock!(M.lv_obj_align_to, fn(Obj, Obj, u32, i32, i32) -> ())(part, prev, OUT_RIGHT_TOP, 2, -ring / 2);
        }
        let Some(at) = cut else { return };
        prev = ring_after(parent, part, color, ring);
        objs[i + 1] = prev;
        if prev.is_null() {
            return;
        }
        (from, i) = (at + 2, i + 2);
    }
}

/// the offset of the first degree mark (C2 B0 or C2 BA) in `text`
fn mark(text: &[u8]) -> Option<usize> {
    text.windows(2).position(|p| p[0] == 0xC2 && (p[1] == 0xB0 || p[1] == 0xBA))
}

/// A ring of `ring` px in `color`, right of `first` at its top: the degree sign the 3 Pro's fonts lack.
/// Its own function on purpose: written inline in degree_label, rustc 1.100.1 read lv_obj_create's and label's
/// results from r11 and r1 instead of r0 (stub 23 disassembly, 2026-12-19), so the ring went to
/// lv_obj_set_size(NULL) and the watch faulted on every boot with a pushed card. Check the disassembly after changes.
#[inline(never)]
fn ring_after(parent: Obj, first: Obj, color: u32, ring: i32) -> Obj {
    let circle = stock!(M.lv_obj_create, fn(Obj) -> Obj)(parent);
    if circle.is_null() {
        return circle;
    }
    stock!(M.lv_obj_clear_flag, fn(Obj, u32) -> ())(circle, CLICKABLE | SCROLLABLE);
    stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ())(circle, EVENT_BUBBLE);
    stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(circle, ring, ring);
    style(circle, STYLE_RADIUS, CIRCLE);
    style(circle, STYLE_BG_OPA, 0);
    style(circle, STYLE_BORDER_WIDTH, (ring as u32 / 4).max(2));
    style(circle, STYLE_BORDER_COLOR, color);
    // align_to lays the first label out first, so its content width is known here
    stock!(M.lv_obj_align_to, fn(Obj, Obj, u32, i32, i32) -> ())(circle, first, OUT_RIGHT_TOP, 2, ring / 2);
    circle
}

fn image(parent: Obj, dsc: *const ImgDsc, x: i32, y: i32, side: i32) -> Obj {
    let img = stock!(M.simple_img_create, fn(Obj) -> Obj)(parent);
    if !img.is_null() {
        stock!(M.lv_obj_set_pos, fn(Obj, i32, i32) -> ())(img, x, y);
        stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(img, side, side);
        stock!(M.simple_img_set_src, fn(Obj, *const ImgDsc) -> ())(img, dsc);
        stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ())(img, EVENT_BUBBLE);
    }
    img
}

/// `buf.len()` bytes of `path` from `offset`; false if the file is missing or short
fn read_at(path: &[u8], offset: u32, buf: &mut [u8]) -> bool {
    let mut file: File = [0; M.fs_file as usize];
    if fs::open(&mut file, path, fs::READ) < 0 {
        return false;
    }
    let ok = (offset == 0 || fs::seek(&mut file, offset) == 0) && fs::read_exact(&mut file, buf);
    fs::close(&mut file);
    ok
}

/// up to `buf.len()` bytes of `path`, how many were read (0 if it is missing)
fn read_upto(path: &[u8], buf: &mut [u8]) -> usize {
    let mut file: File = [0; M.fs_file as usize];
    if fs::open(&mut file, path, fs::READ) < 0 {
        return 0;
    }
    let mut done = 0;
    while done < buf.len() {
        let n = fs::read(&mut file, &mut buf[done..]);
        if n <= 0 {
            break;
        }
        done += n as usize;
    }
    fs::close(&mut file);
    done
}

extern "C" fn create(ctx: *mut Ctx) -> i32 {
    let ctx = unsafe { &mut *ctx };
    if ctx.obj.is_null() || ctx.state.is_null() {
        return 0;
    }
    let s = unsafe { &mut *ctx.state };
    s.drawn_generation = crate::ble::ram().widget_generation;
    style(ctx.obj, STYLE_BG_COLOR, CARD_BG);
    let slot = param(ctx.obj).wrapping_sub(1);
    if slot >= u16::from(crate::SLOTS) {
        apps(s, ctx.obj);
        return 0;
    }
    let slot = slot as u8;
    // read here, and again from `update` once a record was written: the card view stays alive across swipes to the
    // face and back (emulator, 2026-12-19), so a phone push or the app's own write would not show until it is rebuilt
    let pkg = slot_path(slot, false);
    let mut head = [0u8; HEADER_SIZE];
    let mut name = [0u8; WIDGET_TITLE];
    let (mut icons, mut trailer) = (0, 0);
    if read_at(&pkg, 0, &mut head) {
        name.copy_from_slice(&head[8..8 + WIDGET_TITLE]);
        // the widget icons: the trailer's head is checked before any icon is read; a bad one means no icons
        if let Ok(h) = parse_header(&head) {
            let mut t = [0u8; TRAILER_HEAD];
            trailer = file_size(&h);
            if let Some((n, _)) = read_at(&pkg, trailer, &mut t).then(|| trailer_head(&t)).flatten() {
                icons = n;
            }
        }
    } else {
        name[..TEXT.len()].copy_from_slice(TEXT);
    }
    let mut rec = [0u8; REC_MAX + 1];
    let n = read_upto(&widget_path(slot), &mut rec);
    match card(&rec[..n]) {
        Some(Card::Columns(k)) => columns(s, ctx.obj, &mut rec, k, &pkg, trailer, icons),
        Some(Card::Code) if ctx.id == u16::from(WIDGET_FULL.id) => code_full(s, ctx.obj, &rec),
        Some(Card::Code) => code(s, ctx.obj, &rec),
        Some(Card::Text(at)) => {
            rec[at + WIDGET_TITLE - 1] = 0; // v1 fields are not checked: as on the Watch Pro 2 before stub 10
            rec[at + WIDGET_REC] = 0;
            text(s, ctx.obj, &mut rec[at..])
        }
        // no record, or one this stub does not draw: the package name (header +8, 24 bytes NUL-padded)
        None => {
            name[WIDGET_TITLE - 1] = 0;
            text(s, ctx.obj, &mut name)
        }
    }
    0
}

/// title (grey) and value (white) in font32M; `rec` is NUL-terminated at WIDGET_TITLE - 1 and, if longer, at WIDGET_REC
fn text(s: &mut State, obj: Obj, rec: &mut [u8]) {
    let font = open_font(s, 0, M.font_32m);
    let lh = line(font);
    let (title, value) = rec.split_at_mut(WIDGET_TITLE.min(rec.len()));
    degree_label(&mut s.objs[..TITLE_OBJS], obj, font, title, GREY, 28, 28, W - 56, lh, RING_32);
    if !value.is_empty() {
        let (y, h) = (28 + lh + 8, H - 56 - lh - 8);
        degree_label(&mut s.objs[TITLE_OBJS..], obj, font, value, WHITE, 28, y, W - 56, h, RING_32);
    }
}

/// the ring's side for font32M and font24M (Weather's is 14 for its 48 px digits)
const RING_32: i32 = 10;
const RING_24: i32 = 8;

/// The Watch Pro 2's columns layout (its stock widget 97) on this tile: four columns 80 px apart, centred (x from
/// 27), the caption in font24L 25 px down, the 40 px icon centred, the value in font24M 123 px down, all white. Fewer
/// than 4 columns share the 320 px evenly. A degree sign in a value is a ring (`degree_label`).
#[allow(clippy::too_many_arguments)]
fn columns(s: &mut State, obj: Obj, rec: &mut [u8], k: u8, pkg: &[u8], trailer: u32, icons: u8) {
    let caption = open_font(s, 0, M.font_24l);
    let value = open_font(s, 1, M.font_24m);
    let stride = 320 / i32::from(k);
    let (x0, dy) = ((W - 320) / 2, (H - 166) / 2);
    for i in 0..usize::from(k) {
        let col = &mut rec[COLUMNS_AT + i * COLUMN..COLUMNS_AT + (i + 1) * COLUMN];
        let x = x0 + i as i32 * stride;
        let objs = &mut s.objs[PER_COLUMN * i..PER_COLUMN * (i + 1)];
        objs[0] = label(obj, caption, col.as_ptr(), WHITE, x, 18 + dy, stride, 36);
        // none asked for, or one the package lacks (stored stripped, a bad trailer, fewer icons): just no icon
        if let Some(at) = icon_at(col[CAPTION], icons) {
            let at = trailer + at as u32;
            if let Some((block, dsc, _)) = image_block(ICON_SIDE.into(), 0, |px| read_at(pkg, at, px)) {
                s.blocks[i] = block;
                objs[1] = image(obj, dsc, x, (H - i32::from(ICON_SIDE)) / 2, ICON_SIDE.into());
            }
        }
        degree_label(&mut objs[2..5], obj, value, &mut col[CAPTION + 1..], WHITE, x, 116 + dy, stride, 44, RING_24);
    }
}

/// A `code` record: the tile in the record's paint, the code on white paper at the left, and right of it the title in
/// font32M, a line in font24M under it and a line in font32M at the bottom, all in the record's ink.
fn code(s: &mut State, obj: Obj, rec: &[u8]) {
    let (paint, ink) = code_colors(rec);
    style(obj, STYLE_BG_COLOR, paint.into());
    let big = open_font(s, 0, M.font_32m);
    let small = open_font(s, 1, M.font_24m);
    let (paper, px) = (CODE_PAPER as i32, CODE_PX as i32);
    let pad = (H - paper) / 2;
    s.objs[0] = sheet(obj, pad, pad, paper);
    if let Some((block, dsc, _)) = image_block(CODE_PX, 0, |out| {
        code_pixels(rec, out);
        true
    }) {
        s.blocks[0] = block;
        s.objs[1] = image(obj, dsc, pad + (paper - px) / 2, pad + (paper - px) / 2, px);
    }
    let (x, lh) = (pad + paper + 16, line(big));
    let w = W - x - 12;
    s.objs[2] = label(obj, big, rec[CODE_TITLE_AT..].as_ptr(), ink.into(), x, 24, w, lh);
    s.objs[3] = label(obj, small, rec[code_line_at(0)..].as_ptr(), ink.into(), x, 24 + lh + 2, w, line(small));
    s.objs[4] = label(obj, big, rec[code_line_at(1)..].as_ptr(), ink.into(), x, H - 24 - lh, w, lh);
}

/// A `code` record on the full tile: a circle in the record's paint, the title in font32M and the first line in
/// font24M over the code on its white paper, the second line in font32M and the third in font24M under it, all
/// centred and in the record's ink.
fn code_full(s: &mut State, obj: Obj, rec: &[u8]) {
    let (paint, ink) = code_colors(rec);
    style(obj, STYLE_BG_COLOR, paint.into());
    style(obj, STYLE_RADIUS, CIRCLE);
    let big = open_font(s, 0, M.font_32m);
    let small = open_font(s, 1, M.font_24m);
    let (paper, px) = (CODE_PAPER as i32, CODE_PX as i32);
    let (left, top) = ((FULL_SIDE - paper) / 2, 108);
    s.objs[0] = sheet(obj, left, top, paper);
    if let Some((block, dsc, _)) = image_block(CODE_PX, 0, |out| {
        code_pixels(rec, out);
        true
    }) {
        s.blocks[0] = block;
        s.objs[1] = image(obj, dsc, left + (paper - px) / 2, top + (paper - px) / 2, px);
    }
    let (lh, sh) = (line(big), line(small));
    // each line as wide as the circle is there
    let rows = [(CODE_TITLE_AT, big, top - 6 - sh - lh, lh, 230), (code_line_at(0), small, top - 6 - sh, sh, 270),
                (code_line_at(1), big, top + paper + 6, lh, 270), (code_line_at(2), small, top + paper + 6 + lh, sh, 220)];
    for (i, (at, font, y, h, w)) in rows.into_iter().enumerate() {
        let text = label(obj, font, rec[at..].as_ptr(), ink.into(), (FULL_SIDE - w) / 2, y, w, h);
        if !text.is_null() {
            style(text, STYLE_TEXT_ALIGN, CENTER);
        }
        s.objs[2 + i] = text;
    }
}

/// A white rounded square that takes no touch: the paper under a code. Its own function, as `ring_after`.
#[inline(never)]
fn sheet(parent: Obj, x: i32, y: i32, side: i32) -> Obj {
    let sheet = stock!(M.lv_obj_create, fn(Obj) -> Obj)(parent);
    if sheet.is_null() {
        return sheet;
    }
    stock!(M.lv_obj_clear_flag, fn(Obj, u32) -> ())(sheet, CLICKABLE | SCROLLABLE);
    stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ())(sheet, EVENT_BUBBLE);
    stock!(M.lv_obj_set_pos, fn(Obj, i32, i32) -> ())(sheet, x, y);
    stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(sheet, side, side);
    style(sheet, STYLE_RADIUS, 12);
    style(sheet, STYLE_BG_COLOR, WHITE);
    style(sheet, STYLE_BG_OPA, 255);
    style(sheet, STYLE_BORDER_WIDTH, 0);
    sheet
}

/// param 0: the Apps icon and "Apps"
fn apps(s: &mut State, obj: Obj) {
    let font = open_font(s, 0, M.font_32m);
    let lh = line(font);
    if let Some((block, dsc)) = icon_block(ICON) {
        s.blocks[0] = block;
        s.objs[0] = image(obj, dsc, PAD, PAD, ICON as i32);
    }
    let x = PAD + ICON as i32 + 20;
    s.objs[1] = label(obj, font, TEXT.as_ptr(), WHITE, x, (H - lh) / 2, W - x - 24, lh);
}

// Children go before the font and the pixels they use; the stock then frees the state and deletes the container.
extern "C" fn delete(ctx: *mut Ctx) -> i32 {
    let ctx = unsafe { &mut *ctx };
    if ctx.state.is_null() {
        return 0;
    }
    let s = unsafe { &mut *ctx.state };
    for obj in s.objs.iter_mut().rev() {
        if !obj.is_null() {
            stock!(M.lv_obj_del, fn(Obj) -> ())(*obj);
            *obj = null_mut();
        }
    }
    for i in 0..2 {
        if s.font_open[i] != 0 {
            stock!(M.lvgl_bitmap_font_close, fn(*mut u32) -> ())(s.font[i].as_mut_ptr());
            s.font_open[i] = 0;
        }
    }
    for block in &mut s.blocks {
        if !block.is_null() {
            crate::free(*block);
            *block = null_mut();
        }
    }
    0
}

// r0 = the container (the stock click handler tail-calls an action of 0x118 and up with the current target): the
// loader takes `launch` at LAYOUT and starts that slot instead of showing its menu
extern "C" fn tap(obj: Obj) {
    crate::ble::ram().launch = param(obj) as u8;
    stock!(M.view_open, fn(u32, u32) -> i32)(M.menu_view, 0);
}

// right after create, then each second while the card view is on top: a record written since (PUSH, or the app's
// save_widget, both bump `widget_generation`) draws the card again
extern "C" fn update(ctx: *mut Ctx) -> i32 {
    let c = unsafe { &*ctx };
    if c.state.is_null() || unsafe { (*c.state).drawn_generation } == crate::ble::ram().widget_generation {
        return 0;
    }
    delete(ctx);
    create(ctx)
}

extern "C" fn focus(_ctx: *mut Ctx, _on: u32) -> i32 {
    0
}

extern "C" fn reload(_ctx: *mut Ctx, _arg: u32) -> i32 {
    0
}
