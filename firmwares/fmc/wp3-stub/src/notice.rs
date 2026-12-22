// iPhone notifications closer to the phone's own (stub 36, header version 8; docs/notifications.md). Four hooks:
// - `wp3_notice_request` replaces the stock GetNotificationAttributes: the same command plus the action labels and a
//   1000-byte message (notice::attributes_request);
// - `wp3_notice_ds` sits in front of the stock Data Source parser: it reassembles a reply, keeps the subtitle, the
//   whole message, the labels and the app id, records the app in the seen list, and gives the stock parser a reply
//   with ids 0..=5 only (it gives up at 6), so the stock type mapping, gate, store and popup all still run;
// - `wp3_notice_ns` keeps each notification's EventFlags (which actions iOS offers) and closes the popup when iOS
//   removes the notification it shows, then calls the stock handler;
// - `wp3_notice_proc` wraps the message popup's proc: after the stock paint it lays the popup out as the iPhone
//   does: the pack icon, the app's name, the title, the subtitle, the whole message, then the action buttons.
// Everything lives in one ResFbHeap block (StubRam.notice), taken at the first request. No block, no changes: each
// hook then calls the stock as it was.
use crate::fs::{self, File};
use core::mem::transmute;
use wp2_core::layout::{slot_path, ICON_SLOT, NOTIFY_PATH, SEEN_PATH};
use wp2_core::model::WP3 as M;
use wp2_core::notice::{self, wp3 as S, Seen};

type Obj = *mut u8;

macro_rules! stock {
    ($addr:expr, fn($($t:ty),*) -> $r:ty) => {
        unsafe { transmute::<usize, extern "C" fn($($t),*) -> $r>($addr as usize) }
    };
}

const FONT_OBJ: usize = 0x20;
const ID_MAX: usize = notice::SEEN_ID_MAX + 2;
const NAME_MAX: usize = 32;
const ASM_MAX: usize = 1600;
const STOCK_MAX: usize = 320;
const FLAGS: usize = 8;

// LVGL 8.3 local style props and values the layout uses
const P_TEXT_COLOR: u32 = 0x55;
const P_TEXT_FONT: u32 = 0x57;
const P_TEXT_ALIGN: u32 = 0x5B;
const P_BG_COLOR: u32 = 0x20;
const P_BG_OPA: u32 = 0x21;
const P_RADIUS: u32 = 0x0B;
const P_PAD_BOTTOM: u32 = 0x11;
const P_PAD_ROW: u32 = 0x14;
const TOP_MID: u32 = 2;
const CENTER: u32 = 9;
const CONTENT: i32 = 0x2000_07D1;
const LONG_DOT: u32 = 1;
const FLEX_COLUMN: u32 = 1;
const FLEX_START: u32 = 0;
const FLEX_CENTER: u32 = 2;
const EVENT_CLICKED: u32 = 7;
const GREY: u32 = 0xAD55;
const WHITE: u32 = 0xFFFF;
const PILL: u32 = 0x2945;

#[repr(C)]
struct Text<const N: usize> {
    len: u16,
    bytes: [u8; N],
}

impl<const N: usize> Text<N> {
    fn set(&mut self, v: &[u8]) {
        let n = notice::utf8_cut(v, N - 1);
        self.bytes[..n].copy_from_slice(&v[..n]);
        self.bytes[n] = 0;
        self.len = n as u16;
    }
    fn get(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }
    fn ptr(&self) -> *const u8 {
        self.bytes.as_ptr()
    }
}

const NAMES: usize = 8;
const BODY_W: i32 = 340;
// the DisplayName reply follows the popup by a few hundred ms: look for it every NAME_TICK_MS, NAME_TICKS times
const NAME_TICK_MS: u32 = 150;
const NAME_TICKS: u8 = 20;

#[repr(C)]
struct State {
    conn: u32,
    request: [u8; 20],
    action: [u8; 8],
    // uid, EventFlags of the last notifications
    flags: [(u32, u8); FLAGS],
    flag_next: u8,
    asm_len: u16,
    asm: [u8; ASM_MAX],
    stock: [u8; STOCK_MAX],
    // the newest notification's extras
    uid: u32,
    valid: u8,
    app: Text<ID_MAX>,
    title: Text<64>,
    subtitle: Text<{ notice::SUBTITLE_MAX as usize + 4 }>,
    message: Text<{ notice::MESSAGE_MAX as usize + 4 }>,
    positive: Text<24>,
    negative: Text<24>,
    // the app line: the pack's name, else the DisplayName iOS sent for the app id (the last NAMES apps, by hash)
    names: [(u32, Text<NAME_MAX>); NAMES],
    name_next: u8,
    line: Text<{ NAME_MAX + 8 }>,
    // the line has the app's name; else `timer` (UI thread) looks for it until the DisplayName reply lands
    line_named: u8,
    timer: u32,
    timer_ticks: u8,
    // the popup laid out: its data block, our fonts, objects and icon
    popup: u32,
    fonts_open: u8,
    small: [u8; FONT_OBJ],
    big: [u8; FONT_OBJ],
    shown_uid: u32,
    line_obj: u32,
    sub_obj: u32,
    buttons: [u32; 2],
    icon_dsc: [u32; 3],
    icon_px: u32,
    seen_loaded: u8,
    // NOTIFY_PATH read once: 1 every app notifies, 2 the phone app's mask
    gate_mode: u8,
    seen_len: u16,
    seen: [u8; notice::SEEN_FILE_MAX],
}

fn state() -> Option<&'static mut State> {
    let ram = crate::ble::ram();
    if ram.notice == 0 {
        let block = crate::alloc(core::mem::size_of::<State>() as u32);
        if block.is_null() {
            return None;
        }
        unsafe { core::ptr::write_bytes(block, 0, core::mem::size_of::<State>()) };
        ram.notice = block as u32;
    }
    Some(unsafe { &mut *(ram.notice as *mut State) })
}

fn existing() -> Option<&'static mut State> {
    let p = crate::ble::ram().notice;
    (p != 0).then(|| unsafe { &mut *(p as *mut State) })
}

// ---- ANCS ----

/// Replaces `bl REQUEST` in the ANCS state machine (event 7 / 8): our request through the stock Control Point write.
pub extern "C" fn wp3_notice_request(conn: u32, uid: u32) {
    let Some(st) = state() else {
        return stock!(S::REQUEST | 1, fn(u32, u32) -> ())(conn, uid);
    };
    st.conn = conn;
    st.asm_len = 0; // a reply still open was abandoned: the next one starts here
    let mut req = [0u8; 19];
    let n = notice::attributes_request(uid, &mut req);
    st.request[..n].copy_from_slice(&req[..n]);
    stock!(S::CP_WRITE, fn(u32, *const u8, u32, u32) -> u32)(0, st.request.as_ptr(), n as u32, conn);
    unsafe { core::ptr::write_volatile(S::REQUEST_STATE as *mut u16, 0) };
}

/// Replaces `bl DS_PARSER`: reassembles a command 0 reply, keeps the extras, hands the stock parser a short copy.
pub extern "C" fn wp3_notice_ds(conn: u32, data: *const u8, len: u32) -> u32 {
    let parse = stock!(S::DS_PARSER | 1, fn(u32, *const u8, u32) -> u32);
    let Some(st) = existing() else { return parse(conn, data, len) };
    let chunk = unsafe { core::slice::from_raw_parts(data, len as usize) };
    if st.asm_len == 0 {
        if chunk.first() == Some(&1) {
            app_name(st, chunk);
        }
        if chunk.first() != Some(&0) {
            return parse(conn, data, len);
        }
    }
    let at = st.asm_len as usize;
    if at + chunk.len() > ASM_MAX {
        st.asm_len = 0;
        return parse(conn, data, len);
    }
    st.asm[at..at + chunk.len()].copy_from_slice(chunk);
    st.asm_len = (at + chunk.len()) as u16;
    let (n, unknown) = {
        let Some((_, r)) = notice::complete(&st.asm[..st.asm_len as usize]) else { return 1 };
        st.uid = r.uid;
        st.app.set(r.attrs[notice::APP_ID as usize]);
        st.title.set(r.attrs[notice::TITLE as usize]);
        st.subtitle.set(r.attrs[notice::SUBTITLE as usize]);
        st.message.set(r.attrs[notice::MESSAGE as usize]);
        st.positive.set(r.attrs[notice::POSITIVE as usize]);
        st.negative.set(r.attrs[notice::NEGATIVE as usize]);
        st.valid = 1;
        let n = notice::stock_reply(&r, S::STORE_TITLE_MAX, S::STORE_MESSAGE_MAX, &mut st.stock);
        (n, pack_has(st.app.get()))
    };
    st.asm_len = 0;
    remember(st);
    // the stock per-app mask (docs/notifications.md, "The gate"): open for this parse unless the owner left it to a
    // phone app; then an app the stock table lacks (type 0xFF) still shows when the phone installed an icon for it
    let gate = S::GATE as *mut [u8; 32];
    let before = unsafe { core::ptr::read_volatile(gate) };
    let open = gate_open(st);
    if open {
        unsafe { core::ptr::write_volatile(gate, [0xFF; 32]) };
    } else if unknown {
        let mut m = before;
        m[31] |= 0x80;
        unsafe { core::ptr::write_volatile(gate, m) };
    }
    let rc = parse(conn, st.stock.as_ptr(), n as u32);
    if open || unknown {
        unsafe { core::ptr::write_volatile(gate, before) };
    }
    rc
}

// a GetAppAttributes reply: [1, app id, 0, DisplayName attribute]
fn app_name(st: &mut State, chunk: &[u8]) {
    let Some(end) = chunk.iter().skip(1).position(|&b| b == 0).map(|p| p + 1) else { return };
    let rest = &chunk[end + 1..];
    if rest.len() >= 3 && rest[0] == 0 {
        let n = (u16::from_le_bytes([rest[1], rest[2]]) as usize).min(rest.len() - 3);
        let hash = notice::fnv1a32(&chunk[1..end]);
        let i = match st.names.iter().position(|(h, _)| *h == hash) {
            Some(i) => i,
            None => {
                let i = st.name_next as usize % NAMES;
                st.name_next = st.name_next.wrapping_add(1);
                i
            }
        };
        // the hash last: the UI thread reads an entry by it
        st.names[i].1.set(&rest[3..3 + n]);
        st.names[i].0 = hash;
    }
}

fn cached_name<'a>(st: &'a State, id: &[u8]) -> Option<&'a [u8]> {
    let hash = notice::fnv1a32(id);
    st.names.iter().find(|(h, t)| *h == hash && t.len != 0).map(|(_, t)| t.get())
}

/// Replaces `bl NS_HANDLER`: EventFlags per uid, Removed closes the popup that shows it, then the stock handler.
pub extern "C" fn wp3_notice_ns(conn: u32, data: *const u8) -> u32 {
    let handler = stock!(S::NS_HANDLER | 1, fn(u32, *const u8) -> u32);
    if data.is_null() {
        return handler(conn, data);
    }
    if let (Some(st), Some(e)) = (state(), notice::event(unsafe { core::slice::from_raw_parts(data, 8) })) {
        if e.id == 2 {
            if st.popup != 0 && st.shown_uid == e.uid {
                stock!(S::POPUP_CLOSE, fn(u32, u32) -> ())(S::POPUP_ID, 0);
            }
        } else {
            let i = st.flag_next as usize % FLAGS;
            st.flags[i] = (e.uid, e.flags);
            st.flag_next = st.flag_next.wrapping_add(1);
        }
    }
    handler(conn, data)
}

fn flags_of(st: &State, uid: u32) -> u8 {
    st.flags.iter().find(|(u, _)| *u == uid).map_or(notice::FLAG_NEGATIVE, |(_, f)| *f)
}

fn gate_open(st: &mut State) -> bool {
    if st.gate_mode == 0 {
        st.gate_mode = 1;
        let mut f: File = [0; M.fs_file as usize];
        if fs::open(&mut f, NOTIFY_PATH, fs::READ) >= 0 {
            let mut b = [0u8; 1];
            if fs::read_exact(&mut f, &mut b) && b[0] == b'p' {
                st.gate_mode = 2;
            }
            fs::close(&mut f);
        }
    }
    st.gate_mode == 1
}

// ---- seen list (proto SEEN) ----

fn load_seen(st: &mut State) {
    if st.seen_loaded != 0 {
        return;
    }
    st.seen_loaded = 1;
    let mut f: File = [0; M.fs_file as usize];
    st.seen_len = 0;
    if fs::open(&mut f, SEEN_PATH, fs::READ) >= 0 {
        let n = fs::read(&mut f, &mut st.seen);
        st.seen_len = n.max(0) as u16;
        fs::close(&mut f);
    }
}

fn remember(st: &mut State) {
    load_seen(st);
    let id_len = st.app.len as usize;
    let mut id = [0u8; ID_MAX];
    id[..id_len].copy_from_slice(st.app.get());
    let mut seen = Seen::new(&mut st.seen, st.seen_len as usize);
    if !seen.add(&id[..id_len]) {
        st.seen_len = seen.bytes().len() as u16;
        return;
    }
    let n = seen.bytes().len();
    st.seen_len = n as u16;
    let mut f: File = [0; M.fs_file as usize];
    let tmp = b"/NAND:/wp2apps/apps.tmp\0";
    fs::unlink(tmp);
    if fs::open(&mut f, tmp, fs::WRITE | fs::CREATE) >= 0 {
        let ok = fs::write(&mut f, &st.seen[..n]) == n as i32;
        if fs::close(&mut f) >= 0 && ok {
            fs::unlink(SEEN_PATH);
            fs::rename(tmp, SEEN_PATH);
        }
    }
}

/// The SEEN reply (BLE thread); takes the block if no notification has yet.
pub fn seen(index: u8, out: &mut [u8]) -> usize {
    let Some(st) = state() else {
        out[..3].copy_from_slice(&[0, 0, 0]);
        return 3;
    };
    load_seen(st);
    let len = st.seen_len as usize;
    let s = Seen::new(&mut st.seen, len);
    notice::seen_reply(&s, index, out)
}

// ---- icon pack ----

// The pack's entry for an app: (offset of its pixels, its name). Reads the header and the whole index each time:
// the pack is small, popups are rare, and a pack the phone just replaced is picked up without a reboot.
fn pack_entry(id: &[u8], name: &mut Text<NAME_MAX>) -> Option<u32> {
    let mut f: File = [0; M.fs_file as usize];
    if id.is_empty() || fs::open(&mut f, &slot_path(ICON_SLOT, false), fs::READ) < 0 {
        return None;
    }
    let found = (|| {
        let mut head = [0u8; notice::HEAD];
        if !fs::read_exact(&mut f, &mut head) {
            return None;
        }
        // the whole file was checked at install (ble.rs verify_icons); here the header must still be one
        let count = notice::pack_count(&head, notice::MAX_PACK)?;
        // binary search over the index on disk, one entry read per step
        let want = notice::fnv1a32(id);
        let (mut lo, mut hi) = (0usize, count);
        let mut e = [0u8; notice::ENTRY];
        while lo < hi {
            let mid = (lo + hi) / 2;
            if fs::seek(&mut f, (notice::HEAD + mid * notice::ENTRY) as u32) != 0 || !fs::read_exact(&mut f, &mut e) {
                return None;
            }
            let hash = u32::from_le_bytes(e[0..4].try_into().unwrap());
            if hash < want {
                lo = mid + 1;
            } else if hash > want {
                hi = mid;
            } else {
                let entry = notice::lookup(&e, 1, id)?;
                name.set(entry.name);
                return Some(entry.offset);
            }
        }
        None
    })();
    fs::close(&mut f);
    found
}

fn pack_has(id: &[u8]) -> bool {
    let mut name = Text::<NAME_MAX> { len: 0, bytes: [0; NAME_MAX] };
    pack_entry(id, &mut name).is_some()
}

fn load_icon(st: &mut State, offset: u32) -> bool {
    if st.icon_px == 0 {
        let px = crate::alloc(notice::ICON);
        if px.is_null() {
            return false;
        }
        st.icon_px = px as u32;
    }
    let mut f: File = [0; M.fs_file as usize];
    if fs::open(&mut f, &slot_path(ICON_SLOT, false), fs::READ) < 0 {
        return false;
    }
    let buf = unsafe { core::slice::from_raw_parts_mut(st.icon_px as *mut u8, notice::ICON as usize) };
    let ok = fs::seek(&mut f, offset) == 0 && fs::read_exact(&mut f, buf);
    fs::close(&mut f);
    // lv_img_dsc_t: cf TRUE_COLOR (4), w 48, h 48; data size; data
    st.icon_dsc = [4 | (notice::SIDE as u32) << 10 | (notice::SIDE as u32) << 21, notice::ICON, st.icon_px];
    ok
}

// ---- the popup ----

/// The message popup's proc (registry word POPUP_PROC_WORD): the stock proc, then our layout after its paint.
pub extern "C" fn wp3_notice_proc(id: u32, ev: u32, arg: u32, view: *mut u8) -> i32 {
    let rc = stock!(S::POPUP_PROC, fn(u32, u32, u32, *mut u8) -> i32)(id, ev, arg, view);
    if id != S::POPUP_ID || view.is_null() {
        return rc;
    }
    let d = unsafe { *(view.add(0x10) as *const u32) };
    match ev {
        // create paints too (the stock proc calls its paint at the end of create)
        S::EV_CREATE | S::EV_PAINT if rc == 0 && d != 0 => {
            if let Some(st) = existing() {
                layout(st, d as *mut u8);
            }
        }
        S::EV_CLOSE | S::EV_CLOSE2 => {
            if let Some(st) = existing() {
                closed(st);
            }
        }
        _ => {}
    }
    rc
}

// "WhatsApp  now", or "now" without a name (font28R has no U+00B7: two spaces stand between)
fn set_line(st: &mut State, name: &[u8]) {
    let mut line = [0u8; NAME_MAX + 8];
    let n = name.len().min(NAME_MAX);
    line[..n].copy_from_slice(&name[..n]);
    let tail: &[u8] = if n > 0 { b"  now" } else { b"now" };
    line[n..n + tail.len()].copy_from_slice(tail);
    st.line.set(&line[..n + tail.len()]);
    st.line_named = (n > 0) as u8;
}

fn stop_timer(st: &mut State) {
    if st.timer != 0 {
        stock!(M.lv_timer_del, fn(*mut u8) -> ())(st.timer as *mut u8);
        st.timer = 0;
    }
}

// UI thread: puts the DisplayName on the app line once its reply lands, then stops
extern "C" fn name_tick(_timer: *mut u8) {
    let Some(st) = existing() else { return };
    st.timer_ticks = st.timer_ticks.saturating_add(1);
    if st.popup != 0 && st.line_obj != 0 && st.line_named == 0 {
        let mut name = Text::<NAME_MAX> { len: 0, bytes: [0; NAME_MAX] };
        if let Some(n) = cached_name(st, st.app.get()) {
            name.set(n);
        }
        if name.len != 0 {
            set_line(st, name.get());
            stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(st.line_obj as Obj, st.line.ptr());
        }
    }
    if st.popup == 0 || st.line_named != 0 || st.timer_ticks >= NAME_TICKS {
        stop_timer(st);
    }
}

fn closed(st: &mut State) {
    stop_timer(st);
    // the stock close deleted the screen and every object on it, ours too; the fonts go after them
    if st.fonts_open != 0 {
        stock!(S::FONT_CLOSE, fn(*mut u8) -> ())(st.small.as_mut_ptr());
        stock!(S::FONT_CLOSE, fn(*mut u8) -> ())(st.big.as_mut_ptr());
        st.fonts_open = 0;
    }
    if st.icon_px != 0 {
        crate::free(st.icon_px as *mut u8);
        st.icon_px = 0;
    }
    st.popup = 0;
    st.line_obj = 0;
    st.sub_obj = 0;
    st.buttons = [0; 2];
}

// the newest stored notification's title, as the stock paint shows it
fn newest_title() -> Option<&'static [u8]> {
    (0..S::STORE_SLOTS).map(|i| S::STORE + i * S::STORE_STRIDE).find(|&a| unsafe { *(a as *const u8) } == 1).map(|a| {
        let t = unsafe { core::slice::from_raw_parts((a + S::STORE_TITLE) as *const u8, S::STORE_TITLE_MAX) };
        &t[..t.iter().position(|&b| b == 0).unwrap_or(t.len())]
    })
}

fn prop(obj: Obj, p: u32, v: u32) {
    stock!(M.lv_obj_set_local_style_prop, fn(Obj, u32, u32, u32) -> ())(obj, p, v, 0);
}

fn layout(st: &mut State, d: Obj) {
    let field = |off: usize| unsafe { *(d.add(off) as *const Obj) };
    let (root, icon, title, body) = (field(S::D_ROOT), field(S::D_ICON), field(S::D_TITLE), field(S::D_BODY));
    if root.is_null() || icon.is_null() || title.is_null() || body.is_null() {
        return;
    }
    // ours only when the stored newest record is the notification we hold the extras of
    let mine = st.valid != 0
        && newest_title().is_some_and(|t| !t.is_empty() && st.title.get().starts_with(t) || t.is_empty() && st.title.len == 0);
    if !mine {
        return;
    }
    let align = stock!(M.lv_obj_align, fn(Obj, u32, i32, i32) -> ());
    let set_size = stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ());
    let label = stock!(M.lv_label_create, fn(Obj) -> Obj);
    let set_text = stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ());
    let fresh = st.popup != d as u32;
    if fresh {
        closed(st);
        st.popup = d as u32;
        let open = stock!(M.font_open_stock, fn(*mut u8, *const u8) -> i32);
        if open(st.small.as_mut_ptr(), S::FONT_SMALL.as_ptr()) >= 0 {
            if open(st.big.as_mut_ptr(), S::FONT_TITLE.as_ptr()) >= 0 {
                st.fonts_open = 1;
            } else {
                stock!(S::FONT_CLOSE, fn(*mut u8) -> ())(st.small.as_mut_ptr());
            }
        }
    }
    st.shown_uid = st.uid;
    let font34 = unsafe { d.add(S::D_FONT34) } as u32;
    // icon and app line: the pack's, else the stock icon and the DisplayName iOS sent
    let mut name = Text::<NAME_MAX> { len: 0, bytes: [0; NAME_MAX] };
    let mut id = [0u8; ID_MAX];
    let id_len = st.app.len as usize;
    id[..id_len].copy_from_slice(st.app.get());
    if let Some(offset) = pack_entry(&id[..id_len], &mut name) {
        if load_icon(st, offset) {
            stock!(M.simple_img_set_src, fn(Obj, *const u32) -> ())(icon, st.icon_dsc.as_ptr());
        }
    } else if let Some(n) = cached_name(st, &id[..id_len]) {
        name.set(n);
    }
    align(icon, TOP_MID, 0, 22);
    set_line(st, name.get());
    if st.line_obj == 0 {
        let l = label(root);
        st.line_obj = l as u32;
        if st.fonts_open != 0 {
            prop(l, P_TEXT_FONT, st.small.as_ptr() as u32);
        }
        prop(l, P_TEXT_COLOR, GREY);
        align(l, TOP_MID, 0, 80);
    }
    set_text(st.line_obj as Obj, st.line.ptr());
    if st.line_named == 0 && st.timer == 0 {
        let t = stock!(M.lv_timer_create, fn(extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(
            name_tick,
            NAME_TICK_MS,
            core::ptr::null_mut(),
        );
        st.timer = t as u32;
        st.timer_ticks = 0;
    }
    if st.fonts_open != 0 {
        prop(title, P_TEXT_FONT, st.big.as_ptr() as u32);
    }
    align(title, TOP_MID, 0, 114);
    let has_sub = st.subtitle.len != 0;
    if has_sub && st.sub_obj == 0 {
        let l = label(root);
        st.sub_obj = l as u32;
        prop(l, P_TEXT_FONT, font34);
        prop(l, P_TEXT_COLOR, WHITE);
        stock!(M.lv_label_set_long_mode, fn(Obj, u32) -> ())(l, LONG_DOT);
        set_size(l, 380, CONTENT);
        prop(l, P_TEXT_ALIGN, 2);
        align(l, TOP_MID, 0, 164);
    }
    if st.sub_obj != 0 {
        set_text(st.sub_obj as Obj, if has_sub { st.subtitle.ptr() } else { b"\0".as_ptr() });
    }
    // the body's scroll box under them, the whole message, then the buttons in the same scroll
    let cont = unsafe { *(body.add(4) as *const Obj) };
    let top = if has_sub { 214 } else { 166 };
    // 340 wide: the round panel is 362 px across at y 380, so only the last line in view meets the edge
    set_size(cont, BODY_W, 466 - top - 20);
    align(cont, TOP_MID, 0, top);
    set_size(body, BODY_W, CONTENT);
    stock!(S::VLABEL_SET_STATIC, fn(Obj, *const u8) -> ())(body, st.message.ptr());
    if fresh || st.buttons == [0; 2] {
        stock!(M.lv_obj_set_flex_flow, fn(Obj, u32) -> ())(cont, FLEX_COLUMN);
        stock!(M.lv_obj_set_flex_align, fn(Obj, u32, u32, u32) -> ())(cont, FLEX_START, FLEX_CENTER, FLEX_CENTER);
        prop(cont, P_PAD_BOTTOM, 90);
        prop(cont, P_PAD_ROW, 12);
        let flags = flags_of(st, st.uid);
        let wanted = [
            (flags & notice::FLAG_POSITIVE != 0 && st.positive.len != 0, 0usize),
            (flags & notice::FLAG_NEGATIVE != 0 && st.negative.len != 0, 1usize),
        ];
        for (show, which) in wanted {
            if show && st.buttons[which] == 0 {
                st.buttons[which] = button(st, cont, which, font34) as u32;
            }
        }
    }
}

fn button(st: &State, cont: Obj, which: usize, font: u32) -> Obj {
    let b = stock!(M.lv_btn_create, fn(Obj) -> Obj)(cont);
    stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(b, 300, 72);
    prop(b, P_BG_COLOR, PILL);
    prop(b, P_BG_OPA, 255);
    prop(b, P_RADIUS, 36);
    let l = stock!(M.lv_label_create, fn(Obj) -> Obj)(b);
    let text = if which == 0 { st.positive.ptr() } else { st.negative.ptr() };
    stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(l, text);
    prop(l, P_TEXT_FONT, font);
    prop(l, P_TEXT_COLOR, WHITE);
    stock!(M.lv_obj_align, fn(Obj, u32, i32, i32) -> ())(l, CENTER, 0, 0);
    stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(
        b, action, EVENT_CLICKED, which as *mut u8);
    b
}

// A button: PerformNotificationAction through the stock Control Point write, then the popup closes. iOS answers
// with Removed, which the stock ignores and the NS hook uses to close a popup still showing it.
extern "C" fn action(e: *mut u8) {
    let which = stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e) as usize;
    let Some(st) = existing() else { return };
    if st.conn != 0 && unsafe { core::ptr::read_volatile(S::CP_BUSY as *const u8) } == 0 {
        let req = notice::action_request(st.shown_uid, which == 0);
        st.action[..6].copy_from_slice(&req);
        stock!(S::CP_WRITE, fn(u32, *const u8, u32, u32) -> u32)(0, st.action.as_ptr(), 6, st.conn);
    }
    stock!(S::POPUP_CLOSE, fn(u32, u32) -> ())(S::POPUP_ID, 0);
}
