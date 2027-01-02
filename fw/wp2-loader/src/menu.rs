use wp2_core::pkg::{check_slot, parse_header, HEADER_SIZE};

// a row per app slot of this loader's model (`Model::app_slots`: 24 on the Watch Pro 2, 128 on the Watch 3 Pro); an
// older stub fills only the first 24, 16 or 8 (`StubRam::slots`)
pub const ROWS: usize = if cfg!(feature = "wp3") { wp2_core::model::WP3.app_slots } else { wp2_core::model::WP2.app_slots } as usize;

// the most rows the list shows: "Hidden apps" has installed and stock apps
pub const LIST: usize = if cfg!(feature = "wp3") { ROWS } else { ROWS + wp2_core::hidden::ROWS as usize };

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub slot: u8,
    pub name: [u8; 24],
    pub len: u8,
    pub version: u32,
    pub size: u32,
    // pkg::F_WIDGET | F_PAGE, read after the icon by scan
    pub features: u8,
}

// a stock app's Entry (stub 43, `lv::stock_apps`): this + its row in the stock list in place of a slot, so slot + 1 is the
// stub's launch code as for an app
const STOCK_SLOT: u8 = wp2_core::layout::LAUNCH_STOCK - 1;

impl Entry {
    pub fn stock_row(&self) -> Option<u8> {
        // the Watch 3 Pro lists no stock apps, and its app slots go past STOCK_SLOT (stub 71)
        if cfg!(feature = "wp3") {
            return None;
        }
        self.slot.checked_sub(STOCK_SLOT).filter(|&i| i < wp2_core::hidden::ROWS)
    }

    /// its bit in wp2_core::hidden
    #[cfg_attr(feature = "wp3", allow(dead_code))]
    pub fn hide_bit(&self) -> u8 {
        self.stock_row().unwrap_or(wp2_core::hidden::slot(self.slot))
    }
}

pub fn entry(slot: u8, raw: &[u8; HEADER_SIZE]) -> Option<Entry> {
    let h = parse_header(raw).ok()?;
    check_slot(&h, slot).ok()?;
    let len = h.name.iter().position(|&b| b == 0).unwrap_or(h.name.len()) as u8;
    Some(Entry { slot, name: h.name, len, version: h.version, size: h.image_size, features: 0 })
}

// The phone's app order (docs/app-order.md), in this loader's image; wp2_core::order has the format: a name per row,
// and after more than ORDER_SHORT of them the ORDER_END marker that tells a host the table's length.
pub use wp2_core::order::{ORDER_END, ORDER_MAGIC, ORDER_SHORT};
pub type Order = wp2_core::order::Order<ROWS>;
const END_LEN: usize = if ROWS > ORDER_SHORT { ORDER_END.len() } else { 0 };

#[repr(C)]
pub struct OrderTable {
    pub magic: [u8; 8],
    pub names: Order,
    pub end: [u8; END_LEN],
}

#[cfg(target_os = "none")]
const fn end_marker() -> [u8; END_LEN] {
    let mut end = [0; END_LEN];
    let mut i = 0;
    while i < END_LEN {
        end[i] = ORDER_END[i];
        i += 1;
    }
    end
}

#[cfg(target_os = "none")]
#[used]
#[unsafe(no_mangle)]
static WP2_ORDER: OrderTable = OrderTable { magic: *ORDER_MAGIC, names: [[0; 24]; ROWS], end: end_marker() };

// black_box: the compiler would fold the all-zero initializer the phone overwrites
#[cfg(target_os = "none")]
fn order() -> &'static Order {
    core::hint::black_box(&WP2_ORDER.names)
}

// the row key: the name's place in `order`, apps not in it after all of those; then the slot
pub fn rank(e: &Entry, order: &Order) -> (usize, u8) {
    (wp2_core::order::place(&e.name, order), e.slot)
}

// Entries are packed from index 0 of `out` in the phone's order; row i shows out[i], the rest is None. Filled in place:
// the table is 128 rows on the Watch 3 Pro, too big for a copy on the UI stack.
// `only`: a bit per slot whose app is listed.
#[cfg(target_os = "none")]
pub fn scan(only: u128, out: &mut [Option<Entry>; LIST]) {
    use crate::plat::fs; use wp2_core::layout::slot_path;
    // the rows and where their icons are, sorted together in place; a row reads its icon when the list shows it
    out.fill(None);
    let mut icons = [0u32; ROWS];
    let mut n = 0;
    let mut present = 0u128;
    let mut file: fs::File = [0; 0x2C];
    // a stub before 8 takes slots 0..7 only: 8.pkg..F.pkg left by a newer stub are not its apps (nor G.pkg.. before 22)
    let slots = crate::plat::stub_ram().slots(crate::plat::HEAP_MODEL);
    for slot in 0..slots {
        if fs::open(&mut file, &slot_path(slot, false), fs::READ) < 0 {
            continue;
        }
        // a package that opens is an app, even one this loader can't list (a newer abi_minor, a read error): its
        // named files stay
        present |= 1u128 << slot;
        if only >> slot & 1 == 0 {
            fs::close(&mut file);
            continue;
        }
        let mut raw = [0u8; HEADER_SIZE];
        let ok = fs::read_exact(&mut file, &mut raw);
        if let Some(mut e) = entry(slot, &raw).filter(|_| ok) {
            crate::owner::adopt(slot, &e.name);
            let mut desc = [0u8; wp2_core::pkg::ICON_DESC];
            if fs::read_exact(&mut file, &mut desc) {
                let icon = lv::icon_offset(&desc, e.size);
                let mut f = [0u8; wp2_core::pkg::FEATURES];
                // the declarations follow the icon, or stand at offset 0 without one
                e.features = match icon {
                    Some(at) => {
                        let ok = fs::seek(&mut file, at + wp2_core::pkg::ICON_BYTES) >= 0 && fs::read_exact(&mut file, &mut f);
                        if ok { wp2_core::pkg::features(&f) } else { 0 }
                    }
                    None => wp2_core::pkg::features(&desc),
                };
                icons[n] = icon.unwrap_or(0);
            }
            out[n] = Some(e);
            n += 1;
        }
        fs::close(&mut file);
    }
    // the named files of apps since removed
    crate::owner::sweep(present, slots);
    let order = order();
    // ponytail: insertion sort, core's sort costs ~7 KiB of the loader region
    for i in 1..n {
        let mut j = i;
        while j > 0 && out[j].map(|e: Entry| rank(&e, order)) < out[j - 1].map(|e: Entry| rank(&e, order)) {
            out.swap(j, j - 1);
            icons.swap(j, j - 1);
            j -= 1;
        }
    }
    for (row, &at) in icons.iter().enumerate() {
        lv::set_icon(row, out[row].map_or(255, |e| e.slot), core::ptr::null_mut(), at);
    }
}

/// Exit code of an app stopped by a CPU fault (crash.rs).
pub const CRASHED: i32 = -1000;

// Label texts, NUL-terminated for lv_label_set_text.
pub type Text = [u8; 50];

// the shown names of `lv::stock_apps`, by stock row: longer than Entry::name in some languages
#[cfg(target_os = "none")]
fn stock_names() -> &'static mut [Text; wp2_core::hidden::ROWS as usize] {
    static mut NAMES: [Text; wp2_core::hidden::ROWS as usize] = [[0; 50]; wp2_core::hidden::ROWS as usize];
    unsafe { &mut *core::ptr::addr_of_mut!(NAMES) }
}

/// `s` into `t`, cut at a character's end, NUL-terminated (`t` is zeros).
#[cfg_attr(feature = "wp3", allow(dead_code))]
pub fn copy_text(t: &mut Text, s: &[u8]) {
    let mut n = s.len().min(t.len() - 1);
    while n < s.len() && n > 0 && s[n] & 0xC0 == 0x80 {
        n -= 1;
    }
    t[..n].copy_from_slice(&s[..n]);
}

// "word-guess" shows as "Word Guess" (wp2_core::order::title).
pub fn name_text(e: &Entry) -> Text {
    #[cfg(target_os = "none")]
    if let Some(i) = e.stock_row() {
        return stock_names()[usize::from(i)];
    }
    let mut t = [0; 50];
    t[..usize::from(e.len)].copy_from_slice(&e.name[..usize::from(e.len)]);
    wp2_core::order::title(&mut t[..usize::from(e.len)]);
    t
}

// first character of the name (ASCII upper-cased) for the row icon
pub fn initial(e: &Entry) -> Text {
    let mut t = [0; 50];
    let n = e.name[1..usize::from(e.len).max(1)].iter().take_while(|&&b| b & 0xC0 == 0x80).count() + 1;
    t[..n].copy_from_slice(&e.name[..n]);
    t[0] = t[0].to_ascii_uppercase();
    t
}

pub fn error_text(code: i32) -> Text {
    if code == CRASHED {
        let mut t = [0; 50];
        t[..7].copy_from_slice(b"Crashed");
        return t;
    }
    num(b"Error ", code < 0, code.unsigned_abs())
}

// VER_W holds "v99". A store app's 0.1.0 is 1000 in the header: the name takes that room instead.
pub fn version_fits(v: u32) -> bool {
    v < 100
}

pub fn version_text(v: u32) -> Text {
    num(b"v", false, v)
}

fn num(prefix: &[u8], neg: bool, mut v: u32) -> Text {
    let mut t = [0; 50];
    t[..prefix.len()].copy_from_slice(prefix);
    let mut n = prefix.len();
    if neg {
        t[n] = b'-';
        n += 1;
    }
    let start = n;
    loop {
        t[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    t[start..n].reverse();
    t
}

// Geometry on the 466x466 round screen, rows as in the stock Settings list (emulator frame: rows 120 px with
// an 8 px gap from y 120, x 16..449, radius 44); the icon is a 96 px circle as in the stock app list.
// PAD_BOTTOM lets the last row scroll up to TITLE_Y, so the list always scrolls (a drag over a row
// scrolls it and LVGL sends no CLICKED) and the crown always moves it.
pub const TITLE_Y: i32 = 56;
pub const TOP: i32 = 120;
pub const PITCH: i32 = 128;
pub const ROW_H: i32 = 120;
pub const COL_X: i32 = 16;
pub const COL_W: i32 = 434;
pub const RADIUS: i32 = 44;
pub const ICON: i32 = wp2_core::pkg::ICON_SIDE as i32;
pub const ICON_X: i32 = (ROW_H - ICON) / 2;
pub const TEXT_X: i32 = ICON_X + ICON + 20;
pub const PAD_R: i32 = 28;
pub const VER_W: i32 = 64;
#[cfg(target_os = "none")]
const PLUS: i32 = 26;
pub const NAME_W: i32 = COL_W - TEXT_X - PAD_R - VER_W - 8;
pub const PAD_BOTTOM: i32 = 466 - TITLE_Y - ROW_H;

// The list draws its rows with POOL row objects that move as it scrolls: an object set per app took the Watch 3 Pro's
// 128 KiB LVGL heap past its end at 128 apps (docs/recon.md, "Watch 3 Pro (1.0.1.77): 128 app slots"). Row i is
// drawn by pool row i % POOL, so the rows of a window never share one.
pub const POOL: usize = 7;

/// The rows the pool draws with the list scrolled `y` px down: every row on the screen and one above it, so a crown
/// step between two ticks shows no gap. `off` rows (the picker's) stand above the apps, `n` is the number of apps.
pub fn window(y: i32, off: i32, n: usize) -> core::ops::Range<usize> {
    // the first row whose bottom is below the screen's top, less one
    let first = ((y - TOP - ROW_H).div_euclid(PITCH) - off).max(0) as usize;
    first.min(n)..(first + POOL).min(n)
}

// The long-press sheet, Storage-style: the app's icon, name and size on top, then rows (glyph, title, grey state)
// that scroll with the finger and the crown; SHEET_PAD lets the last row scroll up to the middle.
pub const SHEET_ICON_Y: i32 = 36;
pub const SHEET_NAME_Y: i32 = SHEET_ICON_Y + ICON + 8;
pub const SHEET_SIZE_Y: i32 = SHEET_NAME_Y + 44;
pub const SHEET_X: i32 = 24;
pub const SHEET_W: i32 = 418;
pub const SHEET_H: i32 = 112;
pub const SHEET_CANCEL_H: i32 = 88;
pub const SHEET_TOP: i32 = 228;
pub const SHEET_GAP: i32 = 10;
pub const SHEET_GLYPH: i32 = 44;
pub const SHEET_GLYPH_X: i32 = 34;
pub const SHEET_TEXT_X: i32 = 98;
pub const SHEET_PAD: i32 = (466 - SHEET_CANCEL_H) / 2;
pub const fn sheet_y(i: usize) -> i32 {
    SHEET_TOP + (SHEET_H + SHEET_GAP) * i as i32
}

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Widget,
    Page,
    Face,
    Delete,
    Hide,
    Show,
    /// a plain centred button (Cancel)
    None,
}

/// One row of the sheet: `state` in grey under the title, in the accent when `on`; `data` goes to the callback.
#[derive(Clone, Copy)]
pub struct SheetRow {
    pub glyph: Glyph,
    pub title: &'static [u8],
    pub state: &'static [u8],
    pub on: bool,
    pub data: usize,
}

// "79.4 KiB": the package size under the name in the sheet
pub fn size_text(bytes: u32) -> Text {
    let tenths = (bytes as u64 * 10 + 512) / 1024;
    let mut t = num(b"", false, (tenths / 10) as u32);
    let n = t.iter().position(|&b| b == 0).unwrap_or(0);
    t[n..n + 2].copy_from_slice(&[b'.', b'0' + (tenths % 10) as u8]);
    t[n + 2..n + 6].copy_from_slice(b" KiB");
    t
}

// the double press picker's "Off" row: its CLICKED user data, past every app row; then the actions (stub 36)
pub const PICK_OFF: usize = LIST;

// "No apps" sits where row 0 would
#[cfg(test)]
pub fn content_height(rows: usize) -> i32 {
    TOP + PITCH * (rows.max(1) as i32 - 1) + ROW_H + PAD_BOTTOM
}

#[cfg(target_os = "none")]
pub mod lv {
    use super::*;
    use core::ffi::c_void;
    use core::ptr::{addr_of_mut, null, null_mut};
    use crate::plat::fs;
    use crate::plat::heap::{self, RES};
    use crate::plat::load::sync_psram;
    use wp2_core::layout::{DOUBLE_ACTION, DOUBLE_ACTIONS};
    use wp2_core::pkg::{icon_ok, ICON_BYTES, ICON_DESC, ICON_SIDE};
    use crate::plat::stock::*;

    pub type Obj = *mut c_void;
    pub type Cb = extern "C" fn(*mut c_void);

    pub const FLAG_HIDDEN: u32 = 1;
    // cleared on the icon so a press on it goes to the row
    pub const FLAG_CLICKABLE: u32 = 2;
    // LV_OBJ_FLAG_USER_4: registers the object as the knob object; the crown scrolls it (docs/recon-lvgl.md)
    pub const FLAG_KNOB: u32 = 1 << 30;
    pub const CLICKED: u32 = 7;
    pub const LONG_PRESSED: u32 = 5;
    pub const STATE_PRESSED: u32 = 0x20;
    const LONG_DOT: u32 = 1;
    pub const ALIGN_CENTER: u32 = 2;
    const ALIGN_RIGHT: u32 = 3;
    const ALIGN_CENTER_OBJ: u32 = 9;
    pub const BLACK: u32 = 0x0000;
    pub const WHITE: u32 = 0xFFFF;
    pub const GREY: u32 = 0x8C92; // #8E9196
    // stock accent (wp2_core::accent::STOCK): the emulator shows it as (160, 43, 15), i.e. RGB565 31/17/3; now the
    // destructive button's color, the title draws the user's accent
    pub const RED: u32 = 0xFA23;
    // stock Settings row: the emulator frame reads (26, 28, 31), white reads 160, so RGB565 5/11/6
    pub const ROW_BG: u32 = 0x2966;
    pub const ROW_PRESSED: u32 = 0x4229;
    // letter circle of an app without an icon: #52555A, lighter than the row
    const LETTER_BG: u32 = 0x52AB;
    const CF_TRUE_COLOR_ALPHA: u32 = 5;
    // [64 B like the stock resource-cache header][pixels, 64-byte aligned]: the emulator's GPU model reads
    // RGB565+A8 only behind that header, the hardware ignores it (applist-style, docs/recon.md)
    const HEAD: usize = 64;
    const BLOCK: u32 = HEAD as u32 + ICON_BYTES;
    #[cfg(not(feature = "wp3"))] pub const FONT_PATH: &[u8] = b"/NAND:A/font32M.font\0"; #[cfg(feature = "wp3")] pub const FONT_PATH: &[u8] = b"/NAND:B/font32M.font\0";
    #[cfg(not(feature = "wp3"))] pub const SMALL_PATH: &[u8] = b"/NAND:A/font24M.font\0"; #[cfg(feature = "wp3")] pub const SMALL_PATH: &[u8] = b"/NAND:B/font24M.font\0";

    // repr(C): the e2e probe reads it by offset
    #[repr(C)]
    struct Ui {
        cont: Obj,
        pool: [Pool; POOL],
        font: [u32; 8],
        font_open: bool,
        bar: Obj,
        // where a row's icon pixels start in its package (0: none); `icons` holds them while the row is on the screen,
        // a stock app's (the Watch Pro 2's hidden apps) from `stock_apps` on
        icon_at: [u32; LIST],
        icons: [*mut u8; LIST],
        slots: [u8; LIST],
        thumbs: [*mut u8; LIST],
        thumb_dsc: [ImgDsc; LIST],
        dsc: [ImgDsc; LIST],
        // the long-press sheet over the list, on the screen, and its scroll bar; NULL when closed
        confirm: Obj,
        // the "Apps" title: recolored with the user's accent each time the list shows (an app may have changed it)
        title: Obj,
        confirm_bar: Obj,
        // the sheet's second font (states, size), open while the sheet is
        small: [u32; 8],
        small_open: bool,
        // what the pool draws (build): the menu's entries, the picker's rows above them, the number of apps
        entries: *const [Option<Entry>; LIST],
        off: i32,
        n: usize,
        hidden: bool,
        pick: Option<Option<u8>>,
        lh: i32,
        // a row's name replaced by `set_row_text` (a launch error) until it is set back
        note: (usize, Text),
    }

    // one row object of the list and its children, drawing row `index` (usize::MAX: none yet)
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pool {
        row: Obj,
        img: Obj,
        disc: Obj,
        letter: Obj,
        name: Obj,
        ver: Obj,
        plus: [Obj; 2],
        index: usize,
    }

    const NO_POOL: Pool = Pool {
        row: null_mut(),
        img: null_mut(),
        disc: null_mut(),
        letter: null_mut(),
        name: null_mut(),
        ver: null_mut(),
        plus: [null_mut(); 2],
        index: usize::MAX,
    };

    // CLICKED / LONG_PRESSED user data of a pool row: this | its pool index (`row_of` gives the row it draws)
    const POOL_TAG: usize = 1 << 16;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ImgDsc {
        header: u32,
        size: u32,
        data: *const u8,
    }

    const NO_DSC: ImgDsc = ImgDsc { header: 0, size: 0, data: null() };

    static mut UI: Ui = Ui {
        cont: null_mut(),
        pool: [NO_POOL; POOL],
        font: [0; 8],
        font_open: false,
        bar: null_mut(),
        icon_at: [0; LIST],
        icons: [null_mut(); LIST],
        slots: [255; LIST],
        thumbs: [null_mut(); LIST],
        thumb_dsc: [NO_DSC; LIST],
        dsc: [NO_DSC; LIST],
        confirm: null_mut(),
        title: null_mut(),
        confirm_bar: null_mut(),
        small: [0; 8],
        small_open: false,
        entries: null(),
        off: 0,
        n: 0,
        hidden: false,
        pick: None,
        lh: 0,
        note: (usize::MAX, [0; 50]),
    };

    fn ui() -> &'static mut Ui {
        unsafe { &mut *addr_of_mut!(UI) }
    }

    // Row `i`'s icon block, read from its package the first time; NULL without one (the row shows the letter), without
    // memory or when the read fails. Sets the row's descriptor.
    fn icon(i: usize) -> *mut u8 {
        let u = ui();
        if u.icons[i].is_null() && u.icon_at[i] != 0 {
            let mut file: fs::File = [0; 0x2C];
            if fs::open(&mut file, &wp2_core::layout::slot_path(u.slots[i], false), fs::READ) >= 0 {
                if fs::seek(&mut file, u.icon_at[i]) >= 0 {
                    u.icons[i] = icon_block(|px| fs::read_exact(&mut file, px));
                }
                fs::close(&mut file);
            }
        }
        let block = u.icons[i];
        if !block.is_null() {
            u.dsc[i] = ImgDsc { header: CF_TRUE_COLOR_ALPHA | ICON_SIDE << 10 | ICON_SIDE << 21, size: ICON_BYTES,
                                data: unsafe { block.add(HEAD) } };
        }
        block
    }

    // a package's icon leaves memory with its row; a stock app's stays (it is in no file)
    fn release(i: usize) {
        let u = ui();
        if u.icon_at[i] != 0 {
            unsafe { heap::free(RES, core::mem::replace(&mut u.icons[i], null_mut())) };
            u.dsc[i] = NO_DSC;
        }
    }

    fn on_screen(i: usize) -> bool {
        ui().pool[i % POOL].index == i
    }

    // the icons read for an app or the sheet, of rows the pool does not draw
    fn trim() {
        for i in (0..LIST).filter(|&i| !on_screen(i)) {
            release(i);
        }
    }

    /// The pixels of an icon at `offset` in a package with this header and image: `offset` + ICON_BYTES is where the
    /// declarations start. None when the package has no icon (its declarations stand at the descriptor's place).
    pub fn icon_offset(desc: &[u8; ICON_DESC], image_size: u32) -> Option<u32> {
        icon_ok(desc, image_size).then_some((HEADER_SIZE + ICON_DESC) as u32)
    }

    // an icon's block, its pixels by `fill`; NULL without memory or when `fill` fails
    fn icon_block(fill: impl FnOnce(&mut [u8]) -> bool) -> *mut u8 {
        let block = heap::alloc(RES, BLOCK, 0x40);
        if block.is_null() {
            return block;
        }
        let px = unsafe { block.add(HEAD) };
        if !fill(unsafe { core::slice::from_raw_parts_mut(px, ICON_BYTES as usize) }) {
            unsafe { heap::free(RES, block) };
            return null_mut();
        }
        let head = unsafe { core::slice::from_raw_parts_mut(block as *mut u32, HEAD / 4) };
        head.fill(0);
        (head[2], head[4], head[5], head[6], head[8]) = (BLOCK, ICON_SIDE, ICON_SIDE, 3, px as u32);
        sync_psram(block, BLOCK);
        block
    }

    /// The stock apps in `mask` (a bit per stock row) as list rows, with their icons and names in the watch's language from
    /// the stock list's own resources (docs/recon.md "Stock app list"), after the rows `out` has from `scan`.
    #[cfg(not(feature = "wp3"))]
    pub fn stock_apps(mask: u32, out: &mut [Option<Entry>; LIST]) {
        let first = out.iter().flatten().count();
        let mut scene = [0u32; 3];
        let lang = stock!(SCENE_LANG, fn() -> u32)();
        let open = stock!(SCENE_OPEN, fn(u32, *mut u32, u32, u32, u32) -> i32)(APPLIST_SCENE, scene.as_mut_ptr(), SCENE_STY,
                                                                              SCENE_RES, lang) >= 0;
        for (row, i) in (0..wp2_core::hidden::ROWS).filter(|i| mask & 1 << i != 0).enumerate() {
            let row = first + row;
            // {icon id, label id, target}
            let ids = APPLIST_TABLE + 12 * u32::from(i);
            let (mut img, mut name) = ([0u32; 3], [0u32; 2]);
            let mut icon = null_mut();
            if open && stock!(SCENE_IMGS, fn(*mut u32, u32, *mut u32, u32, u32) -> i32)(scene.as_mut_ptr(), ids, img.as_mut_ptr(), 0, 1) >= 0 {
                if img[0] == CF_TRUE_COLOR_ALPHA | ICON_SIDE << 10 | ICON_SIDE << 21 && img[2] != 0 {
                    icon = icon_block(|px| {
                        unsafe { core::ptr::copy_nonoverlapping(img[2] as *const u8, px.as_mut_ptr(), px.len()) };
                        true
                    });
                }
                stock!(SCENE_IMGS_FREE, fn(*mut u32, u32))(img.as_mut_ptr(), 1);
            }
            let text = &mut stock_names()[usize::from(i)];
            *text = [0; 50];
            if open && stock!(SCENE_TEXTS, fn(*mut u32, u32, *mut u32, u32) -> i32)(scene.as_mut_ptr(), ids + 4, name.as_mut_ptr(), 1) >= 0 {
                if name[0] != 0 {
                    copy_text(text, unsafe { core::ffi::CStr::from_ptr(name[0] as *const _) }.to_bytes());
                }
                stock!(SCENE_TEXTS_FREE, fn(*mut u32, u32))(name.as_mut_ptr(), 1);
            }
            let slot = STOCK_SLOT + i;
            // the letter of a row without its icon; no version, no size
            let mut first = [0; 24];
            first.copy_from_slice(&text[..24]);
            out[row] = Some(Entry { slot, name: first, len: 24, version: u32::MAX, size: 0, features: 0 });
            set_icon(row, slot, icon, 0);
        }
        if open {
            stock!(SCENE_CLOSE, fn(*mut u32))(scene.as_mut_ptr());
        }
    }

    /// Row `row` is `slot`'s: its icon is `block` (a stock app's, kept) or at `at` in its package (read while the row
    /// is on the screen), or neither.
    pub fn set_icon(row: usize, slot: u8, block: *mut u8, at: u32) {
        let u = ui();
        unsafe { heap::free(RES, u.thumbs[row]) };
        (u.thumbs[row], u.thumb_dsc[row], u.slots[row], u.icon_at[row]) = (null_mut(), NO_DSC, slot, at);
        let old = core::mem::replace(&mut u.icons[row], block);
        unsafe { heap::free(RES, old) };
        if !block.is_null() {
            icon(row);
        }
    }

    /// UI thread, app batch (`Batch::installed_app_icon`). The 96px icon is the menu's own descriptor (set in
    /// `build`); a 64px thumbnail is scaled lazily, one per row, freed in `clear_app_icons` or on rescan.
    pub fn app_icon(obj: Obj, slot: u8, side: u8) -> Result<(), i32> {
        const SIDE: u32 = 64;
        const BYTES: u32 = SIDE * SIDE * 3;
        const TOTAL: u32 = HEAD as u32 + BYTES;
        let u = ui();
        style(obj, LV_STYLE_BG_IMG_SRC, 0, 0);
        let Some(i) = (0..LIST).find(|&i| u.slots[i] == slot && (u.icon_at[i] != 0 || !u.icons[i].is_null())) else {
            return Ok(());
        };
        if side == ICON_SIDE as u8 {
            // read for this; `clear_app_icons` lets it go with the app's objects
            if !icon(i).is_null() {
                style(obj, LV_STYLE_BG_IMG_SRC, &u.dsc[i] as *const ImgDsc as u32, 0);
            }
            return Ok(());
        }
        if u.thumbs[i].is_null() {
            if icon(i).is_null() {
                return Ok(());
            }
            let block = heap::alloc(RES, TOTAL, 0x40);
            if block.is_null() {
                if !on_screen(i) {
                    release(i);
                }
                return Ok(());
            }
            let (src, px) = unsafe { (u.icons[i].add(HEAD), block.add(HEAD)) };
            let n = ICON_SIDE as usize;
            for y in 0..SIDE as usize {
                for x in 0..SIDE as usize {
                    // nearest neighbour, 3 bytes per pixel (RGB565 + alpha)
                    let from = ((y * n / SIDE as usize) * n + x * n / SIDE as usize) * 3;
                    unsafe { core::ptr::copy_nonoverlapping(src.add(from), px.add((y * SIDE as usize + x) * 3), 3) };
                }
            }
            // same block header as icon_block
            let head = unsafe { core::slice::from_raw_parts_mut(block as *mut u32, HEAD / 4) };
            head.fill(0);
            (head[2], head[4], head[5], head[6], head[8]) = (TOTAL, SIDE, SIDE, 3, px as u32);
            sync_psram(block, TOTAL);
            u.thumbs[i] = block;
            u.thumb_dsc[i] = ImgDsc { header: CF_TRUE_COLOR_ALPHA | SIDE << 10 | SIDE << 21, size: BYTES, data: px };
            // the 96 px source goes again unless the list shows it: an app may ask for every app's thumbnail
            if !on_screen(i) {
                release(i);
            }
        }
        style(obj, LV_STYLE_BG_IMG_SRC, &u.thumb_dsc[i] as *const ImgDsc as u32, 0);
        Ok(())
    }

    /// UI thread, after app LVGL objects have been deleted. The icons of the rows on the screen stay.
    pub fn clear_app_icons() {
        let u = ui();
        for b in &mut u.thumbs {
            unsafe { heap::free(RES, *b) };
            *b = null_mut();
        }
        u.thumb_dsc = [NO_DSC; LIST];
        trim();
    }

    pub fn style(obj: Obj, prop: u32, value: u32, selector: u32) {
        stock!(LV_OBJ_SET_LOCAL_STYLE_PROP, fn(Obj, u32, u32, u32))(obj, prop, value, selector)
    }

    pub fn place(obj: Obj, x: i32, y: i32, w: i32, h: i32) -> Obj {
        stock!(LV_OBJ_SET_POS, fn(Obj, i32, i32))(obj, x, y);
        stock!(LV_OBJ_SET_SIZE, fn(Obj, i32, i32))(obj, w, h);
        obj
    }

    pub fn panel(parent: Obj, x: i32, y: i32, w: i32, h: i32, color: u32) -> Obj {
        let o = place(stock!(LV_OBJ_CREATE, fn(Obj) -> Obj)(parent), x, y, w, h);
        style(o, LV_STYLE_BG_COLOR, color, 0);
        style(o, LV_STYLE_BG_OPA, 0xFF, 0);
        o
    }

    pub fn label(parent: Obj, x: i32, y: i32, w: i32, h: i32, text: &Text) -> Obj {
        let l = stock!(LV_LABEL_CREATE, fn(Obj) -> Obj)(parent);
        stock!(LV_LABEL_SET_LONG_MODE, fn(Obj, u32))(l, LONG_DOT);
        set_text(l, text);
        place(l, x, y, w, h)
    }

    pub fn set_text(l: Obj, text: &Text) {
        stock!(LV_LABEL_SET_TEXT, fn(Obj, *const u8))(l, text.as_ptr())
    }

    fn text(s: &[u8]) -> Text {
        let mut t = [0; 50];
        t[..s.len()].copy_from_slice(s);
        t
    }

    // UI thread (view msg 3). `click` gets CLICKED with the row index as user data.
    // `long` gets LONG_PRESSED likewise (a CLICKED still follows on release).
    // `pick`: the double press picker (stub 25), Some(the picked slot): "Off" first (PICK_OFF), the picked row's name red
    // `hidden`: the hidden apps (stub 43), a plus on each in place of a version: a tap shows it again
    pub fn build(scr: Obj, entries: &[Option<Entry>; LIST], click: Cb, long: Cb, pick: Option<Option<u8>>, hidden: bool) {
        let u = ui();
        u.font_open = stock!(LVGL_BITMAP_FONT_OPEN, fn(*mut u32, *const u8) -> i32)(u.font.as_mut_ptr(), FONT_PATH.as_ptr()) == 0;
        let font = if u.font_open { u.font.as_ptr() as u32 } else { LV_FONT_DEFAULT };
        let lh = unsafe { *(font as *const i32).add(2) }.clamp(1, ROW_H);
        let ty = (ROW_H - lh) / 2;
        let cont = panel(scr, 0, 0, 466, 466, BLACK);
        style(cont, LV_STYLE_PAD_BOTTOM, PAD_BOTTOM as u32, 0);
        style(cont, LV_STYLE_TEXT_FONT, font, 0);
        style(cont, LV_STYLE_TEXT_COLOR, WHITE, 0);
        let title = label(cont, 0, TITLE_Y, 466, lh, &text(match (pick, hidden) {
            (Some(_), _) => b"Double press",
            (_, true) => b"Hidden apps",
            _ => b"Apps",
        }));
        style(title, LV_STYLE_TEXT_ALIGN, ALIGN_CENTER, 0);
        // the user's accent (docs/accent-color.md, "Setting"); the red Delete button stays red: it means danger
        let accent = u32::from(crate::accent::effective().rgb);
        style(title, LV_STYLE_TEXT_COLOR, accent, 0);
        u.title = title;
        let mut off = pick.is_some() as i32;
        if let Some(cur) = pick {
            let row = panel(cont, COL_X, TOP, COL_W, ROW_H, ROW_BG);
            style(row, LV_STYLE_RADIUS, RADIUS as u32, 0);
            style(row, LV_STYLE_BG_COLOR, ROW_PRESSED, STATE_PRESSED);
            stock!(LV_OBJ_ADD_EVENT_CB, fn(Obj, Cb, u32, usize) -> *mut c_void)(row, click, CLICKED, PICK_OFF);
            let l = label(row, TEXT_X, ty, NAME_W, lh, &text(b"Off"));
            if cur.is_none() {
                style(l, LV_STYLE_TEXT_COLOR, accent, 0);
            }
            // what the stub does by itself, from 36 on
            let actions = if crate::plat::stub_ram().version() >= 36 { &DOUBLE_ACTIONS[..] } else { &[] };
            for (i, name) in actions.iter().enumerate() {
                let row = panel(cont, COL_X, TOP + PITCH * off, COL_W, ROW_H, ROW_BG);
                style(row, LV_STYLE_RADIUS, RADIUS as u32, 0);
                style(row, LV_STYLE_BG_COLOR, ROW_PRESSED, STATE_PRESSED);
                stock!(LV_OBJ_ADD_EVENT_CB, fn(Obj, Cb, u32, usize) -> *mut c_void)(row, click, CLICKED, PICK_OFF + 1 + i);
                action_glyph(disc(row, ICON_X, ICON_X, ICON, LETTER_BG), i);
                let l = label(row, TEXT_X, ty, NAME_W + 8 + VER_W, lh, &text(name));
                if cur == Some(DOUBLE_ACTION + i as u8) {
                    style(l, LV_STYLE_TEXT_COLOR, accent, 0);
                }
                off += 1;
            }
        }
        let n = entries.iter().flatten().count();
        (u.entries, u.off, u.n, u.hidden, u.pick, u.lh) = (entries, off, n, hidden, pick, lh);
        u.note.0 = usize::MAX;
        if n == 0 {
            label(cont, COL_X + TEXT_X, TOP + PITCH * off + ty, NAME_W + 8 + VER_W, lh,
                  &text(if hidden { b"No hidden apps" } else { b"No apps" }));
        } else {
            // the list's height: where the last row would stand (the pool's rows move, this does not)
            let end = panel(cont, COL_X, TOP + PITCH * (n as i32 - 1 + off), 1, ROW_H, BLACK);
            style(end, LV_STYLE_BG_OPA, 0, 0);
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(end, FLAG_CLICKABLE);
        }
        for j in 0..POOL.min(n) {
            let p = &mut u.pool[j];
            p.row = panel(cont, COL_X, TOP, COL_W, ROW_H, ROW_BG);
            style(p.row, LV_STYLE_RADIUS, RADIUS as u32, 0);
            style(p.row, LV_STYLE_BG_COLOR, ROW_PRESSED, STATE_PRESSED);
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(p.row, FLAG_HIDDEN);
            stock!(LV_OBJ_ADD_EVENT_CB, fn(Obj, Cb, u32, usize) -> *mut c_void)(p.row, click, CLICKED, POOL_TAG | j);
            stock!(LV_OBJ_ADD_EVENT_CB, fn(Obj, Cb, u32, usize) -> *mut c_void)(p.row, long, LONG_PRESSED, POOL_TAG | j);
            p.img = stock!(LV_IMG_CREATE, fn(Obj) -> Obj)(p.row);
            stock!(LV_OBJ_SET_POS, fn(Obj, i32, i32))(p.img, ICON_X, ICON_X);
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(p.img, FLAG_CLICKABLE);
            p.disc = panel(p.row, ICON_X, ICON_X, ICON, ICON, LETTER_BG);
            style(p.disc, LV_STYLE_RADIUS, (ICON / 2) as u32, 0);
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(p.disc, FLAG_CLICKABLE);
            p.letter = label(p.disc, 0, (ICON - lh) / 2, ICON, lh, &text(b""));
            style(p.letter, LV_STYLE_TEXT_ALIGN, ALIGN_CENTER, 0);
            p.name = label(p.row, TEXT_X, ty, NAME_W, lh, &text(b""));
            p.ver = label(p.row, COL_W - PAD_R - VER_W, ty, VER_W, lh, &text(b""));
            style(p.ver, LV_STYLE_TEXT_ALIGN, ALIGN_RIGHT, 0);
            style(p.ver, LV_STYLE_TEXT_COLOR, GREY, 0);
            if hidden {
                let (x, y) = (COL_W - PAD_R - PLUS, (ROW_H - PLUS) / 2);
                p.plus = [bar(p.row, x, y + (PLUS - 4) / 2, PLUS, 4, accent, 2), bar(p.row, x + (PLUS - 4) / 2, y, 4, PLUS, accent, 2)];
            }
            p.index = usize::MAX;
        }
        u.cont = cont;
        u.bar = scroll_bar(scr, cont);
        scroll();
    }

    /// UI thread (the loader's tick, and `build`): the pool's rows to the rows the list shows now.
    pub fn scroll() {
        let u = ui();
        if u.cont.is_null() || u.n == 0 {
            return;
        }
        let y = stock!(LV_OBJ_GET_SCROLL_Y, fn(Obj) -> i32)(u.cont);
        for i in super::window(y, u.off, u.n) {
            bind(i);
        }
    }

    // pool row i % POOL draws row i: its place, icon or letter, name (or the row's note) and version
    fn bind(i: usize) {
        let u = ui();
        let j = i % POOL;
        if u.pool[j].index == i {
            return;
        }
        if u.pool[j].index < LIST {
            release(u.pool[j].index);
        }
        u.pool[j].index = i;
        let p = u.pool[j];
        let Some(e) = (unsafe { &*u.entries })[i] else {
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(p.row, FLAG_HIDDEN);
            return;
        };
        let ty = (ROW_H - u.lh) / 2;
        stock!(LV_OBJ_SET_POS, fn(Obj, i32, i32))(p.row, COL_X, TOP + PITCH * (i as i32 + u.off));
        if icon(i).is_null() {
            set_text(p.letter, &initial(&e));
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(p.img, FLAG_HIDDEN);
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(p.disc, FLAG_HIDDEN);
        } else {
            stock!(LV_IMG_SET_SRC, fn(Obj, *const ImgDsc))(p.img, &u.dsc[i]);
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(p.disc, FLAG_HIDDEN);
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(p.img, FLAG_HIDDEN);
        }
        let shown = !u.hidden && version_fits(e.version);
        let name_w = if shown { NAME_W } else if u.hidden { NAME_W + 8 + VER_W - PLUS - 12 } else { NAME_W + 8 + VER_W };
        place(p.name, TEXT_X, ty, name_w, u.lh);
        set_text(p.name, &if u.note.0 == i { u.note.1 } else { name_text(&e) });
        let accent = u32::from(crate::accent::effective().rgb);
        style(p.name, LV_STYLE_TEXT_COLOR, if u.pick == Some(Some(e.slot)) { accent } else { WHITE }, 0);
        if shown {
            set_text(p.ver, &version_text(e.version));
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(p.ver, FLAG_HIDDEN);
        } else {
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(p.ver, FLAG_HIDDEN);
        }
        stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(p.row, FLAG_HIDDEN);
    }

    // The action sheet over the list after a long press, for list row `row`: the app's icon, name and size, then
    // `rows`, all CLICKED to `cb` with their data. It scrolls (finger, crown) with its own round bar; the list gets the
    // knob back on close. Close it from the timer, not from the callback (it runs on its own children).
    pub fn confirm(scr: Obj, row: usize, entry: &Entry, rows: &[SheetRow], cb: Cb) {
        let u = ui();
        if u.cont.is_null() || !u.confirm.is_null() {
            return;
        }
        let font = if u.font_open { u.font.as_ptr() as u32 } else { LV_FONT_DEFAULT };
        u.small_open = stock!(LVGL_BITMAP_FONT_OPEN, fn(*mut u32, *const u8) -> i32)(u.small.as_mut_ptr(), SMALL_PATH.as_ptr()) == 0;
        let small = if u.small_open { u.small.as_ptr() as u32 } else { font };
        let lh = unsafe { *(font as *const i32).add(2) }.clamp(1, ROW_H);
        let sh = unsafe { *(small as *const i32).add(2) }.clamp(1, ROW_H);
        let c = panel(scr, 0, 0, 466, 466, BLACK);
        style(c, LV_STYLE_PAD_BOTTOM, SHEET_PAD as u32, 0);
        style(c, LV_STYLE_TEXT_FONT, font, 0);
        style(c, LV_STYLE_TEXT_COLOR, WHITE, 0);
        let ix = (466 - ICON) / 2;
        let icon = match (row < LIST).then(|| icon(row)) {
            Some(b) if !b.is_null() => {
                let img = stock!(LV_IMG_CREATE, fn(Obj) -> Obj)(c);
                stock!(LV_IMG_SET_SRC, fn(Obj, *const ImgDsc))(img, &u.dsc[row]);
                stock!(LV_OBJ_SET_POS, fn(Obj, i32, i32))(img, ix, SHEET_ICON_Y);
                img
            }
            _ => {
                let l = disc(c, ix, SHEET_ICON_Y, ICON, LETTER_BG);
                let t = label(l, 0, (ICON - lh) / 2, ICON, lh, &initial(entry));
                style(t, LV_STYLE_TEXT_ALIGN, ALIGN_CENTER, 0);
                l
            }
        };
        stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(icon, FLAG_CLICKABLE);
        let t = label(c, COL_X, SHEET_NAME_Y, COL_W, lh, &name_text(entry));
        style(t, LV_STYLE_TEXT_ALIGN, ALIGN_CENTER, 0);
        let t = label(c, COL_X, SHEET_SIZE_Y, COL_W, sh, &if entry.stock_row().is_some() { text(b"Stock app") } else { size_text(entry.size) });
        style(t, LV_STYLE_TEXT_ALIGN, ALIGN_CENTER, 0);
        style(t, LV_STYLE_TEXT_FONT, small, 0);
        style(t, LV_STYLE_TEXT_COLOR, GREY, 0);
        let mut y = SHEET_TOP;
        for r in rows {
            let h = if r.glyph == Glyph::None { SHEET_CANCEL_H } else { SHEET_H };
            let b = panel(c, SHEET_X, y, SHEET_W, h, ROW_BG);
            y += h + SHEET_GAP;
            style(b, LV_STYLE_RADIUS, (h / 2) as u32, 0);
            style(b, LV_STYLE_BG_COLOR, ROW_PRESSED, STATE_PRESSED);
            stock!(LV_OBJ_ADD_EVENT_CB, fn(Obj, Cb, u32, usize) -> *mut c_void)(b, cb, CLICKED, r.data);
            if r.glyph == Glyph::None {
                let l = label(b, 0, (h - lh) / 2, SHEET_W, lh, &self::text(r.title));
                style(l, LV_STYLE_TEXT_ALIGN, ALIGN_CENTER, 0);
                stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(l, FLAG_CLICKABLE);
                continue;
            }
            glyph(b, r.glyph, SHEET_GLYPH_X, (h - SHEET_GLYPH) / 2);
            let w = SHEET_W - SHEET_TEXT_X - 40;
            let top = (h - lh - sh - 4) / 2;
            let l = label(b, SHEET_TEXT_X, top, w, lh, &self::text(r.title));
            if r.glyph == Glyph::Delete {
                style(l, LV_STYLE_TEXT_COLOR, RED, 0);
            }
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(l, FLAG_CLICKABLE);
            let l = label(b, SHEET_TEXT_X, top + lh + 4, w, sh, &self::text(r.state));
            style(l, LV_STYLE_TEXT_FONT, small, 0);
            style(l, LV_STYLE_TEXT_COLOR, if r.on { u32::from(crate::accent::effective().rgb) } else { GREY }, 0);
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(l, FLAG_CLICKABLE);
        }
        // the list's knob and bar give way to the sheet's (as `build`); the last knob object registered wins
        stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(u.cont, FLAG_KNOB);
        stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(u.bar, FLAG_HIDDEN);
        let bar = scroll_bar(scr, c);
        stock!(LV_DISP_ADD_KNOB_OBJ, fn(Obj))(c);
        u.confirm = c;
        u.confirm_bar = bar;
    }

    // as the stock app list (0x1005EFA6); the bar also gives the list the knob flag
    pub fn scroll_bar(scr: Obj, list: Obj) -> Obj {
        let bar = stock!(JX_SCROLL_BAR_CREATE, fn(Obj) -> Obj)(scr);
        stock!(LV_OBJ_SET_SIZE, fn(Obj, i32, i32))(bar, 462, 462);
        stock!(JX_SCROLL_BAR_SET_SCROLL_OBJ, fn(Obj, Obj))(bar, list);
        stock!(JX_SCROLL_BAR_SET_KNOB, fn(Obj, bool))(bar, true);
        stock!(LV_OBJ_ALIGN, fn(Obj, u32, i32, i32))(bar, ALIGN_CENTER_OBJ, 0, 0);
        bar
    }

    // a filled circle of `d` px; the glyphs are built of these and of rounded bars, as Storage's
    pub fn disc(parent: Obj, x: i32, y: i32, d: i32, color: u32) -> Obj {
        bar(parent, x, y, d, d, color, d / 2)
    }

    pub fn bar(parent: Obj, x: i32, y: i32, w: i32, h: i32, color: u32, radius: i32) -> Obj {
        let o = panel(parent, x, y, w, h, color);
        style(o, LV_STYLE_RADIUS, radius as u32, 0);
        stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(o, FLAG_CLICKABLE);
        o
    }

    // DOUBLE_ACTIONS on their 96 px circle
    fn action_glyph(c: Obj, action: usize) {
        match action {
            // a torch: head, neck, handle with its switch
            0 => {
                bar(c, 31, 22, 34, 14, WHITE, 4);
                bar(c, 37, 34, 22, 40, WHITE, 5);
                bar(c, 45, 46, 6, 12, LETTER_BG, 3);
            }
            // play and pause: the triangle in steps, two bars
            1 => {
                for i in 0..7 {
                    bar(c, 24 + 3 * i, 32 + 2 * i, 4, 32 - 4 * i, WHITE, 1);
                }
                bar(c, 53, 32, 7, 32, WHITE, 2);
                bar(c, 66, 32, 7, 32, WHITE, 2);
            }
            // a moon
            2 => {
                disc(c, 25, 25, 46, WHITE);
                disc(c, 40, 19, 38, LETTER_BG);
            }
            // a phone
            _ => {
                bar(c, 32, 20, 32, 56, WHITE, 7);
                bar(c, 36, 28, 24, 36, LETTER_BG, 2);
                bar(c, 44, 68, 8, 4, LETTER_BG, 2);
            }
        }
    }

    // 44 px glyphs at (x, y) of the row
    fn glyph(p: Obj, g: Glyph, x: i32, y: i32) {
        match g {
            // two wide tiles, as on a widget card
            Glyph::Widget => {
                bar(p, x, y + 4, 44, 16, WHITE, 6);
                bar(p, x, y + 24, 44, 16, GREY, 6);
            }
            // a page next to the face: a screen and the face's edge beside it
            Glyph::Page => {
                bar(p, x + 2, y + 2, 28, 40, WHITE, 8);
                bar(p, x + 34, y + 8, 8, 28, GREY, 4);
            }
            // Storage's watch: strap, case, dial, hands
            Glyph::Face => {
                bar(p, x + 13, y - 3, 18, 50, WHITE, 4);
                disc(p, x + 4, y + 5, 36, WHITE);
                disc(p, x + 9, y + 10, 26, ROW_BG);
                bar(p, x + 20, y + 14, 3, 12, WHITE, 1);
                bar(p, x + 20, y + 24, 10, 3, RED, 1);
            }
            // a bin: lid, handle, body with two slots
            Glyph::Delete => {
                bar(p, x + 16, y + 1, 12, 5, RED, 2);
                bar(p, x + 4, y + 6, 36, 5, RED, 2);
                bar(p, x + 8, y + 14, 28, 29, RED, 5);
                bar(p, x + 16, y + 19, 3, 18, ROW_BG, 1);
                bar(p, x + 25, y + 19, 3, 18, ROW_BG, 1);
            }
            // an eye, crossed out to hide
            Glyph::Hide | Glyph::Show => {
                bar(p, x, y + 9, 44, 26, WHITE, 13);
                bar(p, x + 4, y + 13, 36, 18, ROW_BG, 9);
                disc(p, x + 16, y + 16, 12, WHITE);
                if g == Glyph::Show {
                    return;
                }
                for i in 0..17 {
                    bar(p, x + 5 + 2 * i, y + 2 + 2 * i, 7, 5, ROW_BG, 1);
                }
                for i in 0..18 {
                    bar(p, x + 3 + 2 * i, y + 4 + 2 * i, 4, 4, WHITE, 2);
                }
            }
            Glyph::None => {}
        }
    }

    /// the list's container (466 x 466 at 0, 0), what the back swipe drags (swipe.rs); NULL before build
    pub fn container() -> Obj {
        ui().cont
    }

    pub fn confirm_open() -> bool {
        !ui().confirm.is_null()
    }

    pub fn close_confirm() {
        let u = ui();
        if !u.confirm.is_null() {
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(u.confirm, FLAG_KNOB);
            stock!(LV_OBJ_DEL, fn(Obj))(core::mem::replace(&mut u.confirm, null_mut()));
            stock!(LV_OBJ_DEL, fn(Obj))(core::mem::replace(&mut u.confirm_bar, null_mut()));
            if core::mem::take(&mut u.small_open) {
                stock!(LVGL_BITMAP_FONT_CLOSE, fn(*mut u32))(u.small.as_mut_ptr());
            }
            if !u.cont.is_null() {
                stock!(LV_DISP_ADD_KNOB_OBJ, fn(Obj))(u.cont);
            }
            trim();
        }
    }

    /// The row of a CLICKED or LONG_PRESSED: the one its pool row draws, or the picker's data as given.
    pub fn row_of(e: *mut c_void) -> usize {
        let data = stock!(LV_EVENT_GET_USER_DATA, fn(*mut c_void) -> usize)(e);
        if data & POOL_TAG != 0 { ui().pool[data & !POOL_TAG].index } else { data }
    }

    /// Row `row`'s name shows `t` (a launch error, or the name again), now if the row is on the screen, else when it is.
    pub fn set_row_text(row: usize, t: &Text) {
        let u = ui();
        u.note = (row, *t);
        if row < LIST && on_screen(row) {
            set_text(u.pool[row % POOL].name, t);
        }
    }

    // hidden: no touch, not drawn; shown: the knob object again (the image took it while an app ran).
    // The bar stays hidden until the list scrolls, as after its create.
    pub fn show(on: bool) {
        let u = ui();
        if u.cont.is_null() {
            return;
        }
        if on {
            if !u.title.is_null() {
                style(u.title, LV_STYLE_TEXT_COLOR, u32::from(crate::accent::effective().rgb), 0);
            }
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(u.cont, FLAG_HIDDEN);
            stock!(LV_DISP_ADD_KNOB_OBJ, fn(Obj))(u.cont);
        } else {
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(u.cont, FLAG_HIDDEN);
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(u.bar, FLAG_HIDDEN);
        }
    }

    /// Under an app's frame while a back swipe drags it (swipe.rs): drawn behind every other object at `x`, no knob;
    /// off: hidden again at 0. Watch Pro 2 only (the index call).
    #[cfg(not(feature = "wp3"))]
    pub fn underlay(on: bool, x: i32) {
        const LV_OBJ_MOVE_TO_INDEX: u32 = 0x1012_C955; // (obj, index), 1.0.0.73 (docs/recon.md)
        let u = ui();
        if u.cont.is_null() {
            return;
        }
        if on {
            stock!(LV_OBJ_MOVE_TO_INDEX, fn(Obj, i32))(u.cont, 0);
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(u.cont, FLAG_HIDDEN);
        } else {
            stock!(LV_OBJ_ADD_FLAG, fn(Obj, u32))(u.cont, FLAG_HIDDEN);
        }
        stock!(LV_OBJ_SET_POS, fn(Obj, i32, i32))(u.cont, if on { x } else { 0 }, 0);
    }

    // UI thread, view msg 4: the loader block is freed afterwards, so no object, callback or font is left.
    pub fn delete() {
        close_confirm();
        let u = ui();
        if !u.cont.is_null() {
            stock!(LV_OBJ_CLEAR_FLAG, fn(Obj, u32))(u.cont, FLAG_KNOB);
            stock!(LV_OBJ_DEL, fn(Obj))(u.cont);
            // after the list, as stock deletes the screen's children; its destructor drops its timer
            stock!(LV_OBJ_DEL, fn(Obj))(u.bar);
        }
        if u.font_open {
            stock!(LVGL_BITMAP_FONT_CLOSE, fn(*mut u32))(u.font.as_mut_ptr());
        }
        for b in &mut u.icons {
            unsafe { heap::free(RES, *b) };
            *b = null_mut();
        }
        clear_app_icons();
        u.slots = [255; LIST];
        u.icon_at = [0; LIST];
        u.dsc = [NO_DSC; LIST];
        u.cont = null_mut();
        u.bar = null_mut();
        u.title = null_mut();
        u.pool = [NO_POOL; POOL];
        (u.entries, u.n, u.note.0) = (null(), 0, usize::MAX);
        u.font_open = false;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn size_text_kib() {
        let s = |b| { let t = super::size_text(b); String::from_utf8(t[..t.iter().position(|&c| c == 0).unwrap()].to_vec()).unwrap() };
        assert_eq!(s(2048), "2.0 KiB");
        assert_eq!(s(81306), "79.4 KiB");
        assert_eq!(s(0), "0.0 KiB");
    }

    use super::*;
    use wp2_core::pkg::crc32;

    fn header(name: &[u8], kind: u8) -> [u8; HEADER_SIZE] {
        let mut raw = [0u8; HEADER_SIZE];
        raw[..4].copy_from_slice(b"WP2A");
        raw[4] = 1;
        raw[6] = kind;
        raw[8..8 + name.len()].copy_from_slice(name);
        raw[0x20..0x24].copy_from_slice(&7u32.to_le_bytes());
        raw[0x24..0x28].copy_from_slice(&0x100u32.to_le_bytes());
        let crc = crc32(0, &raw[..0x34]);
        raw[0x34..0x38].copy_from_slice(&crc.to_le_bytes());
        raw
    }

    fn cstr(t: &Text) -> &[u8] {
        &t[..t.iter().position(|&b| b == 0).unwrap()]
    }

    #[test]
    fn entry_needs_valid_app_header() {
        let e = entry(2, &header(b"hello", 0)).unwrap();
        assert_eq!((e.slot, &e.name[..e.len as usize], e.version), (2, &b"hello"[..], 7));
        assert_eq!(entry(2, &header(b"loader", 1)), None);
        let mut bad = header(b"hello", 0);
        bad[0x20] ^= 1;
        assert_eq!(entry(2, &bad), None);
    }

    #[test]
    fn texts_are_nul_terminated() {
        let e = entry(0, &header(b"abcdefghijklmnopqrstuvw", 0)).unwrap();
        assert_eq!(cstr(&name_text(&e)), b"Abcdefghijklmnopqrstuvw");
        assert_eq!(cstr(&error_text(-12)), b"Error -12");
        assert_eq!(cstr(&error_text(i32::MIN)), b"Error -2147483648");
        assert_eq!(cstr(&error_text(5)), b"Error 5");
        assert_eq!(cstr(&error_text(CRASHED)), b"Crashed");
        assert_eq!(cstr(&version_text(0)), b"v0");
        assert!(version_fits(99) && !version_fits(100));
        assert_eq!(cstr(&version_text(u32::MAX)), b"v4294967295");
        assert_eq!(cstr(&initial(&e)), b"A");
        assert_eq!(cstr(&initial(&entry(0, &header("éte".as_bytes(), 0)).unwrap())), "é".as_bytes());
        assert_eq!(cstr(&initial(&entry(0, &header(b"7", 0)).unwrap())), b"7");
    }

    #[test]
    fn names_show_as_titles() {
        // the rule itself: wp2_core::order tests
        assert_eq!(cstr(&name_text(&entry(0, &header(b"word-guess", 0)).unwrap())), b"Word Guess");
    }

    #[test]
    fn stock_entries_and_names() {
        let mut e = entry(0, &header(b"hello", 0)).unwrap();
        assert_eq!(e.stock_row(), None);
        e.slot = wp2_core::layout::SLOTS_MAX - 1;
        assert_eq!(e.stock_row(), None);
        e.slot = STOCK_SLOT + 12;
        if cfg!(feature = "wp3") {
            assert_eq!(e.stock_row(), None, "an app slot on the Watch 3 Pro (stub 71)");
        } else {
            assert_eq!((e.stock_row(), e.slot + 1), (Some(12), wp2_core::layout::LAUNCH_STOCK + 12));
            assert_eq!(e.hide_bit(), 12);
        }
        e.slot = 12;
        assert_eq!(e.hide_bit(), wp2_core::hidden::slot(12));
        let cut = |s: &str| { let mut t = [0; 50]; copy_text(&mut t, s.as_bytes()); cstr(&t).to_vec() };
        assert_eq!(cut("Blood Oxygen"), b"Blood Oxygen");
        assert_eq!(cut(&"я".repeat(30)), "я".repeat(24).as_bytes());
        assert_eq!(cut(&format!("a{}", "я".repeat(30))), format!("a{}", "я".repeat(24)).as_bytes());
    }

    #[test]
    fn order_ranks_rows() {
        let mut order: Order = [[0; 24]; ROWS];
        let field = |s: &[u8]| { let mut f = [0u8; 24]; f[..s.len()].copy_from_slice(s); f };
        (order[0], order[1], order[2]) = (field(b"c"), field(b"gone"), field(b"a"));
        order[4] = field(b"b"); // after the end of the list: ignored
        let mut rows = [b"a", b"b", b"c", b"d"].map(|n| entry(0, &header(n, 0)).unwrap());
        for (i, e) in rows.iter_mut().enumerate() {
            e.slot = i as u8;
        }
        rows.sort_unstable_by_key(|e| rank(e, &order));
        assert_eq!(rows.map(|e| e.name[0]), *b"cabd");
        rows.sort_unstable_by_key(|e| rank(e, &[[0; 24]; ROWS]));
        assert_eq!(rows.map(|e| e.slot), [0, 1, 2, 3], "no list: slot order");
        assert_eq!(core::mem::size_of::<OrderTable>(), 8 + 24 * ROWS + END_LEN);
        // 24 names (layout::SLOTS_MAX on the Watch 3 Pro) and the end marker (a loader before stub 26 has 16 and none)
        let names = if cfg!(feature = "wp3") { wp2_core::layout::SLOTS_MAX as usize } else { 24 };
        assert_eq!((ROWS, END_LEN), (names, ORDER_END.len()));
    }

    #[test]
    fn window_holds_every_row_on_the_screen() {
        for off in 0..3 {
            for n in [0, 1, 6, 7, 8, 24, ROWS] {
                let max = (content_height(n + off as usize) - 466).max(0);
                for y in 0..=max {
                    let w = window(y, off, n);
                    assert!(w.len() <= POOL);
                    for i in 0..n {
                        let top = TOP + PITCH * (i as i32 + off);
                        if top < y + 466 && top + ROW_H > y {
                            assert!(w.contains(&i), "row {i} at y {y}, off {off}, {n} rows: {w:?}");
                        }
                    }
                }
            }
        }
        assert_eq!(window(0, 0, ROWS), 0..POOL);
        assert_eq!(window(0, 0, 3), 0..3);
    }

    #[test]
    fn list_always_scrolls() {
        for n in 0..=ROWS {
            assert!(content_height(n) > 466, "{n} rows");
        }
        assert_eq!(content_height(ROWS) - 466, TOP + PITCH * (ROWS as i32 - 1) - TITLE_Y, "last row reaches the title");
        assert!(NAME_W > 200);
        assert_eq!(COL_X + COL_W, 450);
        assert!(ICON_X + ICON < TEXT_X && 2 * RADIUS < ROW_H);
    }
}
