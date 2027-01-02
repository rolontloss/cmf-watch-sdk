// iPhone notifications closer to the phone's own (stub 67, header version 7; docs/notifications.md). Four hooks:
// - `wp3_notice_request` replaces the stock GetNotificationAttributes: the same command plus the action labels and a
//   1000-byte message (notice::attributes_request);
// - `wp3_notice_ds` sits in front of the stock Data Source parser: it reassembles a reply, keeps the subtitle, the
//   whole message, the labels and the app id, records the app in the seen list, and gives the stock parser a reply
//   with ids 0..=5 only (it gives up at 6), so the stock type mapping, gate, store and popup all still run;
// - `wp3_notice_ns` keeps each notification's EventFlags (which actions iOS offers) and closes the popup when iOS
//   removes the notification it shows, then calls the stock handler;
// - `wp3_notice_proc` wraps the message popup's proc: after the stock paint it lays the popup out as the iPhone
//   does: the pack icon, the app's name, the title, the subtitle, the whole message, then the action buttons.
// Stage 2 adds the message list (view 0x16) and its detail page:
// - each stored notification is bound to the uid, app, subtitle and actions it came with (`Ext`, by a fingerprint of
//   its store slot, so the binding survives the store shifting its ages);
// - `wp3_notice_list` lays the cards out as the iPhone's: the app's icon and name, the title, the subtitle, then the
//   stock preview and date; `wp3_notice_detail` puts the pack icon and the subtitle on the detail page, asks iOS for
//   the whole message again (ANCS keeps it) and adds the iPhone's action as a pill;
// - deleting on the watch (one card, or Clear All) sends the negative action, so the iPhone clears it too; a
//   notification cleared on the iPhone leaves the watch's list (an open list is built again, as the stock delete
//   pill does), held back while a detail page is up;
// - `wp3_notice_list_close` wraps the list view's close: the list is gone, its icons are freed.
// One lv_timer (`service`, UI thread) sends the queued actions one at a time, fills in the fetched message, applies
// those removals and puts a late DisplayName on the popup.
// Everything lives in one ResFbHeap block (Wp3Ram.notice), taken at the first request. No block, no changes: each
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
// a reply whose next fragment is this late was cut off (a lost link): the next fragment starts afresh
const ASM_STALE_MS: u32 = 2000;
const ASKED: usize = 4;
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
// the subtitle's box: one line of font34, the 50 px between its top (164) and the body's (214)
const SUB_H: i32 = 50;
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
const SERVICE_MS: u32 = 100;
const EXT: usize = S::STORE_SLOTS as usize;
const ACTS: usize = 8;
const LIST_ICONS: usize = EXT;
const EVENT_DELETE: u32 = 33;
const P_PAD_TOP: u32 = 0x10;
const P_PAD_LEFT: u32 = 0x12;
const P_PAD_RIGHT: u32 = 0x13;
const FLAG_CLICKABLE: u32 = 2;
const ROW_GAP: i32 = 8;
const CARD_W: i32 = 0x182;
// the detail page's stock delete pill: its callback (also reached from our action pill), size and color
const DETAIL_DELETE_CB: u32 = 0x1005_FDA9;
const STOCK_PILL: u32 = 0x3186;

// a stored notification's extras (stage 2); `fp` 0 = free
#[repr(C)]
struct Ext {
    fp: u32,
    uid: u32,
    app: u32,
    flags: u8,
    sub: Text<{ notice::SUBTITLE_MAX as usize + 4 }>,
    positive: Text<24>,
    negative: Text<24>,
    line: Text<NAME_MAX>,
}

// a pack icon scaled to the stock list icon's size, shared by the cards of one app; `build` is the list build that last
// used it (a build shows at most EXT apps, so an entry of an older build can go)
#[repr(C)]
struct ListIcon {
    hash: u32,
    w: u16,
    h: u16,
    px: u32,
    dsc: [u32; 3],
    build: u32,
}

#[repr(C)]
struct State {
    conn: u32,
    request: [u8; 20],
    action: [u8; 8],
    // uid, EventFlags of the last notifications
    flags: [(u32, u8); FLAGS],
    flag_next: u8,
    // the reply being put together from Data Source fragments, the time of its last fragment, the uids asked for
    asm_len: u16,
    asm_at: u32,
    asked: [u32; ASKED],
    asked_next: u8,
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
    // the line has the app's name; else `service` looks for it until the DisplayName reply lands
    line_named: u8,
    service: u32,
    // the popup laid out: its data block, our fonts, objects and icon
    popup: u32,
    fonts_open: u8,
    small: [u8; FONT_OBJ],
    big: [u8; FONT_OBJ],
    // what the popup shows: the store record's extras (fingerprint, uid, app hash) and its whole message, our own copy
    // (the body label keeps the pointer, so a newer notification must not write through it)
    shown_fp: u32,
    shown_uid: u32,
    shown_app: u32,
    shown_msg: Text<{ notice::MESSAGE_MAX as usize + 4 }>,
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
    // stage 2
    ext: [Ext; EXT],
    ext_next: u8,
    acts: [(u32, u8); ACTS],
    act_head: u8,
    act_len: u8,
    removals: [u32; ACTS],
    removal_len: u8,
    // a detail page is up (its delete pill holds a store index, so the store must not shift under it)
    detail_up: u8,
    // the list view's data block while the list is open (set by its build, cleared by its close)
    list_view: u32,
    list_build: u32,
    list_icons: [ListIcon; LIST_ICONS],
    detail_px: u32,
    detail_dsc: [u32; 3],
    detail_msg: u32,
    refetch: u32,
    detail_ready: u8,
    detail: Text<{ notice::MESSAGE_MAX as usize + 4 }>,
}

fn state() -> Option<&'static mut State> {
    let ram = crate::ble::wp3_ram();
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
    let p = crate::ble::wp3_ram().notice;
    (p != 0).then(|| unsafe { &mut *(p as *mut State) })
}

// ---- ANCS ----

/// Replaces `bl REQUEST` in the ANCS state machine (event 7 / 8): our request through the stock Control Point write.
pub extern "C" fn wp3_notice_request(conn: u32, uid: u32) {
    let Some(st) = state() else {
        return stock!(S::REQUEST | 1, fn(u32, u32) -> ())(conn, uid);
    };
    st.conn = conn;
    // a reply still arriving keeps going: iOS answers in order, so the next request must not cut it off
    st.asked[st.asked_next as usize % ASKED] = uid;
    st.asked_next = st.asked_next.wrapping_add(1);
    let mut req = [0u8; 19];
    let n = notice::attributes_request(uid, &mut req);
    st.request[..n].copy_from_slice(&req[..n]);
    stock!(S::CP_WRITE, fn(u32, *const u8, u32, u32) -> u32)(0, st.request.as_ptr(), n as u32, conn);
    unsafe { core::ptr::write_volatile(S::REQUEST_STATE as *mut u16, 0) };
}

/// Replaces `bl DS_PARSER`: puts each reply together from its fragments and hands the stock parser only whole
/// replies (command 0 cut short, command 1 as iOS sent it). The stock parser is a state machine across calls: the
/// middle of a reply read as a start stores text as titles and can index its attribute-name table with a text byte
/// (a bus fault in the BT RX thread), so a fragment whose start was lost is never passed on.
pub extern "C" fn wp3_notice_ds(conn: u32, data: *const u8, len: u32) -> u32 {
    let parse = stock!(S::DS_PARSER | 1, fn(u32, *const u8, u32) -> u32);
    let Some(st) = existing() else { return parse(conn, data, len) };
    let chunk = unsafe { core::slice::from_raw_parts(data, len as usize) };
    let now = stock!(M.sys_clock_tick_get, fn() -> u64)() as u32; // ms
    if st.asm_len != 0 && (now.wrapping_sub(st.asm_at) > ASM_STALE_MS || starts_other_reply(st, chunk)) {
        st.asm_len = 0;
    }
    st.asm_at = now;
    if st.asm_len == 0 && !matches!(chunk.first(), Some(&0) | Some(&1)) {
        return 1;
    }
    let at = st.asm_len as usize;
    if at + chunk.len() > ASM_MAX {
        st.asm_len = 0;
        return 1;
    }
    st.asm[at..at + chunk.len()].copy_from_slice(chunk);
    st.asm_len = (at + chunk.len()) as u16;
    if st.asm[0] == 1 {
        let Some(n) = notice::app_complete(&st.asm[..st.asm_len as usize]) else { return 1 };
        app_name(&mut st.names, &mut st.name_next, &st.asm[..n]);
        // the stock reads it only while it waits for one (mode 1) and only for the app it asked last: it steps over the
        // app id by the length of its own (two requests in flight put the other app's text where it reads an
        // attribute id). Its app-reply state starts over at the command.
        let asked = unsafe { core::slice::from_raw_parts(S::APP_ASKED as *const u8, S::APP_ASKED_MAX + 1) };
        let asked = &asked[..asked.iter().position(|&b| b == 0).unwrap_or(S::APP_ASKED_MAX)];
        let rc = if unsafe { core::ptr::read_volatile(S::REQUEST_STATE as *const u16) } == 1
            && notice::app_id(&st.asm[..n]) == asked
        {
            unsafe { core::ptr::write_volatile(S::APP_STATE as *mut u16, 0) };
            parse(conn, st.asm.as_ptr(), n as u32)
        } else {
            1
        };
        st.asm_len = 0;
        return rc;
    }
    let (n, unknown) = {
        let Some((_, r)) = notice::complete(&st.asm[..st.asm_len as usize]) else { return 1 };
        // the detail page asked for this one again: only its message, nothing for the stock (it is stored already)
        if st.refetch != 0 && r.uid == st.refetch {
            st.detail.set(r.attrs[notice::MESSAGE as usize]);
            st.refetch = 0;
            st.detail_ready = 1;
            st.asm_len = 0;
            return 1;
        }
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
    // an app reply still awaited (mode 1) would make the stock drop this one: read it as a notification, then wait
    // on as before unless the parse asked for an app reply of its own
    let mode = unsafe { core::ptr::read_volatile(S::REQUEST_STATE as *const u16) };
    if mode != 0 {
        unsafe { core::ptr::write_volatile(S::REQUEST_STATE as *mut u16, 0) };
    }
    let rc = parse(conn, st.stock.as_ptr(), n as u32);
    if mode != 0 && unsafe { core::ptr::read_volatile(S::REQUEST_STATE as *const u16) } == 0 {
        unsafe { core::ptr::write_volatile(S::REQUEST_STATE as *mut u16, mode) };
    }
    if open || unknown {
        unsafe { core::ptr::write_volatile(gate, before) };
    }
    bind(st);
    rc
}

// a fragment that opens the reply to another uid we asked for: the one being put together was cut off
fn starts_other_reply(st: &State, chunk: &[u8]) -> bool {
    if chunk.len() < 5 || chunk[0] != 0 || st.asm_len < 5 {
        return false;
    }
    let uid = u32::from_le_bytes([chunk[1], chunk[2], chunk[3], chunk[4]]);
    let current = u32::from_le_bytes([st.asm[1], st.asm[2], st.asm[3], st.asm[4]]);
    uid != current && st.asked.contains(&uid)
}

// a GetAppAttributes reply: [1, app id, 0, DisplayName attribute]
fn app_name(names: &mut [(u32, Text<NAME_MAX>); NAMES], name_next: &mut u8, chunk: &[u8]) {
    let Some(end) = chunk.iter().skip(1).position(|&b| b == 0).map(|p| p + 1) else { return };
    let rest = &chunk[end + 1..];
    if rest.len() >= 3 && rest[0] == 0 {
        let n = (u16::from_le_bytes([rest[1], rest[2]]) as usize).min(rest.len() - 3);
        let hash = notice::fnv1a32(&chunk[1..end]);
        let i = match names.iter().position(|(h, _)| *h == hash) {
            Some(i) => i,
            None => {
                let i = *name_next as usize % NAMES;
                *name_next = name_next.wrapping_add(1);
                i
            }
        };
        // the hash last: the UI thread reads an entry by it
        names[i].1.set(&rest[3..3 + n]);
        names[i].0 = hash;
    }
}

fn cached_name(st: &State, hash: u32) -> Option<&[u8]> {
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
            // cleared on the iPhone: `service` takes it off the watch's list (UI thread)
            let n = st.removal_len as usize;
            if n < ACTS && ext_of_uid(st, e.uid).is_some() {
                st.removals[n] = e.uid;
                st.removal_len = (n + 1) as u8;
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
    if id.is_empty() {
        return None;
    }
    pack_entry_hash(notice::fnv1a32(id), name)
}

fn pack_entry_hash(want: u32, name: &mut Text<NAME_MAX>) -> Option<u32> {
    let mut f: File = [0; M.fs_file as usize];
    if fs::open(&mut f, &slot_path(ICON_SLOT, false), fs::READ) < 0 {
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
                let entry = notice::lookup_hash(&e, 1, want)?;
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

fn ensure_service(st: &mut State) {
    if st.service == 0 {
        let t = stock!(M.lv_timer_create, fn(extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(
            service,
            SERVICE_MS,
            core::ptr::null_mut(),
        );
        st.service = t as u32;
    }
}

// UI thread, every SERVICE_MS for good (cheap when idle)
extern "C" fn service(_timer: *mut u8) {
    let Some(st) = existing() else { return };
    // a DisplayName that landed after the popup went up
    if st.popup != 0 && st.line_obj != 0 && st.line_named == 0 {
        let mut name = Text::<NAME_MAX> { len: 0, bytes: [0; NAME_MAX] };
        if let Some(n) = cached_name(st, st.shown_app) {
            name.set(n);
        }
        if name.len != 0 {
            set_line(st, name.get());
            stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(st.line_obj as Obj, st.line.ptr());
        }
    }
    // the detail page's whole message
    if st.detail_ready != 0 {
        st.detail_ready = 0;
        if st.detail_msg != 0 {
            stock!(S::VLABEL_SET_STATIC, fn(Obj, *const u8) -> ())(st.detail_msg as Obj, st.detail.ptr());
        }
    }
    // one action per tick, when the Control Point is free (its buffer must outlive the write: st.action)
    if st.act_len != 0 && st.conn != 0 && unsafe { core::ptr::read_volatile(S::CP_BUSY as *const u8) } == 0 {
        let (uid, positive) = st.acts[st.act_head as usize];
        let req = notice::action_request(uid, positive != 0);
        st.action[..6].copy_from_slice(&req);
        stock!(S::CP_WRITE, fn(u32, *const u8, u32, u32) -> u32)(0, st.action.as_ptr(), 6, st.conn);
        st.act_head = ((st.act_head as usize + 1) % ACTS) as u8;
        st.act_len -= 1;
    }
    // cleared on the iPhone: off the store (property 0x4C), then an open list is built again. The popup shows the
    // newest record and closes itself if iOS removed that one; a detail page waits.
    if st.removal_len != 0 && st.detail_up == 0 {
        let n = (st.removal_len as usize).min(ACTS);
        st.removal_len = 0;
        let mut deleted = false;
        for k in 0..n {
            let uid = st.removals[k];
            if let Some(i) = ext_of_uid(st, uid) {
                let age = age_of_fp(st.ext[i].fp);
                st.ext[i].fp = 0;
                if let Some(age) = age {
                    stock!(S::DELETE | 1, fn(u32) -> ())(u32::from(age) - 1);
                    deleted = true;
                }
            }
        }
        if deleted && st.list_view != 0 {
            stock!(S::LIST_BUILD, fn(u32) -> ())(st.list_view);
        }
    }
}

fn queue_action(st: &mut State, uid: u32, positive: bool) {
    let n = st.act_len as usize;
    if n < ACTS {
        st.acts[(st.act_head as usize + n) % ACTS] = (uid, positive as u8);
        st.act_len = (n + 1) as u8;
    }
}

fn closed(st: &mut State) {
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
    st.shown_fp = 0;
    st.shown_uid = 0;
    st.shown_app = 0;
    st.line_obj = 0;
    st.sub_obj = 0;
    st.buttons = [0; 2];
}

// ---- the store ----

fn slot_of_age(age: u8) -> Option<u32> {
    (0..S::STORE_SLOTS).map(|i| S::STORE + i * S::STORE_STRIDE).find(|&a| unsafe { *(a as *const u8) } == age)
}

fn title_at(slot: u32) -> &'static [u8] {
    let t = unsafe { core::slice::from_raw_parts((slot + S::STORE_TITLE) as *const u8, S::STORE_TITLE_MAX) };
    &t[..t.iter().position(|&b| b == 0).unwrap_or(t.len())]
}

// the type, time and title of a slot (not its flags byte, which the stock may change); never 0
fn fingerprint(slot: u32) -> u32 {
    let b = unsafe { core::slice::from_raw_parts(slot as *const u8, S::STORE_MESSAGE as usize) };
    let mut key = [0u8; 1 + S::STORE_MESSAGE as usize - 4];
    key[0] = b[1];
    key[1..].copy_from_slice(&b[4..]);
    notice::fnv1a32(&key) | 1
}

fn age_of_fp(fp: u32) -> Option<u8> {
    (0..S::STORE_SLOTS).map(|i| S::STORE + i * S::STORE_STRIDE).find_map(|a| {
        let age = unsafe { *(a as *const u8) };
        (age != 0 && fingerprint(a) == fp).then_some(age)
    })
}

fn ext_of_age(st: &State, age: u8) -> Option<usize> {
    let fp = fingerprint(slot_of_age(age)?);
    st.ext.iter().position(|e| e.fp == fp)
}

fn ext_of_uid(st: &State, uid: u32) -> Option<usize> {
    st.ext.iter().position(|e| e.fp != 0 && e.uid == uid)
}

// after the stock parse: bind the extras to the slot it stored them in (none when the gate or the store dropped it)
fn bind(st: &mut State) {
    let Some(slot) = slot_of_age(1) else { return };
    let t = title_at(slot);
    if !(st.title.get().starts_with(t) && (!t.is_empty() || st.title.len == 0)) {
        return;
    }
    let fp = fingerprint(slot);
    let i = match st.ext.iter().position(|e| e.fp == fp) {
        Some(i) => i,
        None => match st.ext.iter().position(|e| e.fp == 0 || age_of_fp(e.fp).is_none()) {
            Some(i) => i,
            None => {
                let i = st.ext_next as usize % EXT;
                st.ext_next = st.ext_next.wrapping_add(1);
                i
            }
        },
    };
    let flags = flags_of(st, st.uid);
    let e = &mut st.ext[i];
    e.fp = fp;
    e.uid = st.uid;
    e.app = notice::fnv1a32(st.app.get());
    e.flags = flags;
    e.sub.set(st.subtitle.get());
    e.positive.set(st.positive.get());
    e.negative.set(st.negative.get());
    e.line.len = 0;
}

// deleted on the watch: the iPhone clears it too (the negative action, when the app offers one)
fn forget(st: &mut State, age: u8) {
    if let Some(i) = ext_of_age(st, age) {
        let (uid, flags) = (st.ext[i].uid, st.ext[i].flags);
        st.ext[i].fp = 0;
        if flags & notice::FLAG_NEGATIVE != 0 {
            queue_action(st, uid, false);
        }
    }
}

/// Replaces the `bl DELETE` of the list's delete paths and the detail page's delete pill.
pub extern "C" fn wp3_notice_delete(index: u32) {
    if let Some(st) = existing() {
        forget(st, (index % S::STORE_SLOTS + 1) as u8);
    }
    stock!(S::DELETE | 1, fn(u32) -> ())(index);
}

/// Replaces the `bl CLEAR_ALL` of the list's Clear All button.
pub extern "C" fn wp3_notice_clear_all() {
    if let Some(st) = existing() {
        for age in 1..=S::STORE_SLOTS as u8 {
            forget(st, age);
        }
    }
    stock!(S::CLEAR_ALL | 1, fn() -> ())();
}

fn prop(obj: Obj, p: u32, v: u32) {
    stock!(M.lv_obj_set_local_style_prop, fn(Obj, u32, u32, u32) -> ())(obj, p, v, 0);
}

// Our look over the stock popup, after each of its paints. The stock paint shows the newest stored record; what we add
// comes from that record's extras (bound to its slot by `bind`), never from the newest reply, which may be a later one
// the stock dropped or one the paint has not caught up with. A new record on the same popup rebuilds every piece.
fn layout(st: &mut State, d: Obj) {
    let field = |off: usize| unsafe { *(d.add(off) as *const Obj) };
    let (root, icon, title, body) = (field(S::D_ROOT), field(S::D_ICON), field(S::D_TITLE), field(S::D_BODY));
    if root.is_null() || icon.is_null() || title.is_null() || body.is_null() {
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
    let ext = ext_of_age(st, 1);
    let (fp, uid, app) = ext.map_or((0, 0, 0), |i| (st.ext[i].fp, st.ext[i].uid, st.ext[i].app));
    let changed = fresh || st.shown_fp != fp || fp == 0;
    st.shown_fp = fp;
    st.shown_uid = uid;
    st.shown_app = app;
    let font34 = unsafe { d.add(S::D_FONT34) } as u32;
    // icon and app line: the pack's, else the stock icon and the DisplayName iOS sent
    let mut name = Text::<NAME_MAX> { len: 0, bytes: [0; NAME_MAX] };
    if app != 0 {
        if let Some(offset) = pack_entry_hash(app, &mut name) {
            if load_icon(st, offset) {
                stock!(M.simple_img_set_src, fn(Obj, *const u32) -> ())(icon, st.icon_dsc.as_ptr());
            }
        } else if let Some(n) = cached_name(st, app) {
            name.set(n);
        }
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
    ensure_service(st);
    if st.fonts_open != 0 {
        prop(title, P_TEXT_FONT, st.big.as_ptr() as u32);
    }
    align(title, TOP_MID, 0, 114);
    let has_sub = ext.is_some_and(|i| st.ext[i].sub.len != 0);
    if has_sub && st.sub_obj == 0 {
        let l = label(root);
        st.sub_obj = l as u32;
        prop(l, P_TEXT_FONT, font34);
        prop(l, P_TEXT_COLOR, WHITE);
        // one line, cut with an ellipsis as on the iPhone: the body below starts one line under it
        stock!(M.lv_label_set_long_mode, fn(Obj, u32) -> ())(l, LONG_DOT);
        set_size(l, 380, SUB_H);
        prop(l, P_TEXT_ALIGN, 2);
        align(l, TOP_MID, 0, 164);
    }
    if st.sub_obj != 0 {
        let text = match ext {
            Some(i) if has_sub => st.ext[i].sub.ptr(),
            _ => b"\0".as_ptr(),
        };
        set_text(st.sub_obj as Obj, text);
    }
    // the body's scroll box under them, the whole message, then the buttons in the same scroll
    let cont = unsafe { *(body.add(4) as *const Obj) };
    let top = if has_sub { 214 } else { 166 };
    // 340 wide: the round panel is 362 px across at y 380, so only the last line in view meets the edge
    set_size(cont, BODY_W, 466 - top - 20);
    align(cont, TOP_MID, 0, top);
    set_size(body, BODY_W, CONTENT);
    // the whole message when the newest reply is this record's; else the stock's (cut to the store's length) stays
    if ext.is_some() && st.valid != 0 && st.uid == uid {
        if changed {
            st.shown_msg.set(st.message.get());
        }
        stock!(S::VLABEL_SET_STATIC, fn(Obj, *const u8) -> ())(body, st.shown_msg.ptr());
    }
    if changed {
        let del = stock!(M.lv_obj_del, fn(Obj) -> ());
        for b in st.buttons.iter_mut().filter(|b| **b != 0) {
            del(*b as Obj);
            *b = 0;
        }
        stock!(M.lv_obj_set_flex_flow, fn(Obj, u32) -> ())(cont, FLEX_COLUMN);
        stock!(M.lv_obj_set_flex_align, fn(Obj, u32, u32, u32) -> ())(cont, FLEX_START, FLEX_CENTER, FLEX_CENTER);
        prop(cont, P_PAD_BOTTOM, 90);
        prop(cont, P_PAD_ROW, 12);
        if let Some(i) = ext {
            let e = &st.ext[i];
            let wanted = [
                e.flags & notice::FLAG_POSITIVE != 0 && e.positive.len != 0,
                e.flags & notice::FLAG_NEGATIVE != 0 && e.negative.len != 0,
            ];
            for which in 0..2 {
                if wanted[which] {
                    let text = if which == 0 { st.ext[i].positive.ptr() } else { st.ext[i].negative.ptr() };
                    st.buttons[which] = button(cont, which, text, font34) as u32;
                }
            }
        }
    }
}

fn button(cont: Obj, which: usize, text: *const u8, font: u32) -> Obj {
    let b = stock!(M.lv_btn_create, fn(Obj) -> Obj)(cont);
    stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(b, 300, 72);
    prop(b, P_BG_COLOR, PILL);
    prop(b, P_BG_OPA, 255);
    prop(b, P_RADIUS, 36);
    let l = stock!(M.lv_label_create, fn(Obj) -> Obj)(b);
    stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(l, text);
    prop(l, P_TEXT_FONT, font);
    prop(l, P_TEXT_COLOR, WHITE);
    stock!(M.lv_obj_align, fn(Obj, u32, i32, i32) -> ())(l, CENTER, 0, 0);
    stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(
        b, action, EVENT_CLICKED, which as *mut u8);
    b
}

// A button: PerformNotificationAction (queued: `service` writes it), then the popup closes. iOS answers with Removed,
// which the stock ignores; the NS hook closes a popup still showing it and takes the card off the list.
extern "C" fn action(e: *mut u8) {
    let which = stock!(M.lv_event_get_user_data, fn(*mut u8) -> *mut u8)(e) as usize;
    let Some(st) = existing() else { return };
    queue_action(st, st.shown_uid, which == 0);
    stock!(S::POPUP_CLOSE, fn(u32, u32) -> ())(S::POPUP_ID, 0);
}

// ---- the message list and its detail page (stage 2) ----

fn child(o: Obj, i: u32) -> Obj {
    stock!(M.lv_obj_get_child, fn(Obj, i32) -> Obj)(o, i as i32)
}

fn child_count(o: Obj) -> u32 {
    stock!(M.lv_obj_get_child_cnt, fn(Obj) -> u32)(o)
}

fn user_data(o: Obj) -> u32 {
    unsafe { *(o.add(0x10) as *const u32) }
}

// moves a child within its parent's child list (lv_obj_t spec_attr: children, child count), before any layout runs
fn move_child(parent: Obj, from: u32, to: u32) {
    let spec = unsafe { *(parent.add(8) as *const *mut u32) };
    if spec.is_null() {
        return;
    }
    let (children, count) = unsafe { (*spec as *mut Obj, *spec.add(1)) };
    if from >= count || to >= count || from == to {
        return;
    }
    let list = unsafe { core::slice::from_raw_parts_mut(children, count as usize) };
    if from > to {
        list[to as usize..=from as usize].rotate_right(1);
    } else {
        list[from as usize..=to as usize].rotate_left(1);
    }
}

// a column; `cross` places the items and the column itself (a column's one track is as wide as its widest item)
fn flex(o: Obj, cross: u32) {
    stock!(M.lv_obj_set_flex_flow, fn(Obj, u32) -> ())(o, FLEX_COLUMN);
    stock!(M.lv_obj_set_flex_align, fn(Obj, u32, u32, u32) -> ())(o, FLEX_START, cross, cross);
}

fn on_delete(o: Obj, cb: extern "C" fn(*mut u8)) {
    stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(
        o, cb, EVENT_DELETE, core::ptr::null_mut());
}

// a label in the list's own title style (font and size of the stock card title)
fn styled_label(parent: Obj, view: Obj, style: usize, text: *const u8, color: u32) -> Obj {
    let l = stock!(M.lv_label_create, fn(Obj) -> Obj)(parent);
    stock!(S::ADD_STYLE, fn(Obj, *mut u8, u32) -> ())(l, unsafe { view.add(style) }, 0);
    stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(l, CARD_W, CONTENT);
    prop(l, P_TEXT_COLOR, color);
    stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(l, text);
    l
}

// the pack's 48 px icon of an app, scaled into `px` (w x h); false without a pack entry
fn read_icon(hash: u32, w: usize, h: usize, px: *mut u8) -> bool {
    let mut name = Text::<NAME_MAX> { len: 0, bytes: [0; NAME_MAX] };
    let Some(offset) = pack_entry_hash(hash, &mut name) else { return false };
    let full = crate::alloc(notice::ICON);
    if full.is_null() {
        return false;
    }
    let mut f: File = [0; M.fs_file as usize];
    let mut ok = false;
    if fs::open(&mut f, &slot_path(ICON_SLOT, false), fs::READ) >= 0 {
        let buf = unsafe { core::slice::from_raw_parts_mut(full, notice::ICON as usize) };
        ok = fs::seek(&mut f, offset) == 0 && fs::read_exact(&mut f, buf);
        fs::close(&mut f);
        if ok {
            let out = unsafe { core::slice::from_raw_parts_mut(px, w * h * 2) };
            notice::scale_icon(buf, w, h, out);
        }
    }
    crate::free(full);
    ok
}

fn sized(header: u32) -> Option<(usize, usize)> {
    let (w, h) = notice::img_size(header);
    (w > 0 && h > 0 && w <= notice::SCALE_MAX && h <= notice::SCALE_MAX).then_some((w, h))
}

fn list_icon(st: &mut State, hash: u32, header: u32) -> Option<*const u32> {
    let (w, h) = sized(header)?;
    let build = st.list_build;
    if let Some(e) = st.list_icons.iter_mut().find(|e| e.px != 0 && e.hash == hash && e.w as usize == w && e.h as usize == h) {
        e.build = build;
        return Some(e.dsc.as_ptr());
    }
    let i = st.list_icons.iter().position(|e| e.px == 0).or_else(|| st.list_icons.iter().position(|e| e.build != build))?;
    if st.list_icons[i].px != 0 {
        crate::free(st.list_icons[i].px as *mut u8);
        st.list_icons[i].px = 0;
    }
    let px = crate::alloc((w * h * 2) as u32);
    if px.is_null() {
        return None;
    }
    if !read_icon(hash, w, h, px) {
        crate::free(px);
        return None;
    }
    let e = &mut st.list_icons[i];
    *e = ListIcon {
        hash,
        w: w as u16,
        h: h as u16,
        px: px as u32,
        dsc: [4 | (w as u32) << 10 | (h as u32) << 21, (w * h * 2) as u32, px as u32],
        build,
    };
    Some(e.dsc.as_ptr())
}

// the app line of a card: the pack's name, else the DisplayName iOS sent (kept in the Ext, the vlabel keeps a pointer)
fn card_line(st: &mut State, i: usize) {
    let hash = st.ext[i].app;
    let mut name = Text::<NAME_MAX> { len: 0, bytes: [0; NAME_MAX] };
    if pack_entry_hash(hash, &mut name).is_none() {
        if let Some(n) = cached_name(st, hash) {
            name.set(n);
        }
    }
    st.ext[i].line.set(name.get());
}

/// Replaces `bl FOCUS(container)` at the end of the card builder: the cards as the iPhone's, then the stock focus.
pub extern "C" fn wp3_notice_list(cont: Obj) {
    if let Some(st) = existing() {
        if !cont.is_null() {
            list(st, cont);
        }
    }
    stock!(S::FOCUS | 1, fn(Obj) -> ())(cont);
}

fn list(st: &mut State, cont: Obj) {
    ensure_service(st);
    st.list_build = st.list_build.wrapping_add(1);
    // the ages of the cards in order: a run of group-type notifications (0x29) makes one card, left as it is
    let mut ages = [(0u8, false); EXT];
    let mut n = 0;
    let mut grouped = false;
    for age in 1..=S::STORE_SLOTS as u8 {
        let Some(slot) = slot_of_age(age) else { break };
        let group = unsafe { *((slot + 1) as *const u8) } == S::TYPE_GROUP;
        if group && grouped {
            continue;
        }
        grouped |= group;
        ages[n] = (age, group);
        n += 1;
    }
    // cards are the children with the view's data block as user data (the header and the Clear All button have none)
    let count = child_count(cont);
    let mut view: Obj = core::ptr::null_mut();
    let mut k = 0;
    for c in 0..count {
        let card = child(cont, c);
        if card.is_null() || user_data(card) == 0 {
            continue;
        }
        view = user_data(card) as Obj;
        if k >= n {
            break;
        }
        let (age, group) = ages[k];
        if !group {
            card_layout(st, view, card, age);
        }
        k += 1;
    }
    if view.is_null() {
        return;
    }
    st.list_view = view as u32;
    // the cards grow by their new lines: a column, with a spacer that keeps the first card where the stock put it
    let header_h = unsafe { *(view.add(S::L_HEADER_H) as *const i32) };
    let gap = S::LIST_FIRST_Y - ROW_GAP - header_h - 2 * ROW_GAP;
    if gap > 0 && gap < S::LIST_FIRST_Y {
        let spacer = stock!(M.lv_label_create, fn(Obj) -> Obj)(cont);
        stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(spacer, b"\0".as_ptr());
        stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(spacer, 1, gap);
        move_child(cont, child_count(cont) - 1, 1);
    }
    flex(cont, FLEX_CENTER);
    prop(cont, P_PAD_TOP, ROW_GAP as u32);
    prop(cont, P_PAD_ROW, ROW_GAP as u32);
    prop(cont, P_PAD_BOTTOM, 40);
}

fn card_layout(st: &mut State, view: Obj, card: Obj, age: u8) {
    let (Some(i), Some(slot)) = (ext_of_age(st, age), slot_of_age(age)) else { return };
    let row = child(card, 0);
    if row.is_null() || child_count(card) < 2 || child_count(row) < 2 {
        return;
    }
    let (icon, row_label) = (child(row, 0), child(row, 1));
    // the app's icon at the stock icon's size
    let header = unsafe { *(view.add(S::L_CARD_ICON + 12 * (age as usize - 1)) as *const u32) };
    if let Some(dsc) = list_icon(st, st.ext[i].app, header) {
        stock!(M.simple_img_set_src, fn(Obj, *const u32) -> ())(icon, dsc);
    }
    // the row names the app, the title moves under it; without a name the row keeps the title
    card_line(st, i);
    let mut at = 1;
    if st.ext[i].line.len != 0 {
        stock!(S::VLABEL_SET_STATIC, fn(Obj, *const u8) -> ())(row_label, st.ext[i].line.ptr());
        prop(row_label, P_TEXT_COLOR, GREY);
        styled_label(card, view, S::L_STYLE_TITLE, (slot + S::STORE_TITLE) as *const u8, WHITE);
        move_child(card, child_count(card) - 1, at);
        at += 1;
    }
    if st.ext[i].sub.len != 0 {
        styled_label(card, view, S::L_STYLE_TITLE, st.ext[i].sub.ptr(), WHITE);
        move_child(card, child_count(card) - 1, at);
    }
    flex(card, FLEX_START);
    prop(card, P_PAD_TOP, 20);
    prop(card, P_PAD_BOTTOM, 20);
    prop(card, P_PAD_LEFT, 24);
    prop(card, P_PAD_RIGHT, 24);
    prop(card, P_PAD_ROW, 4);
}

/// The list view's close (descriptor word LIST_CLOSE_WORD): the stock close, then the list's icons go.
pub extern "C" fn wp3_notice_list_close(view: *mut u8) {
    stock!(S::LIST_CLOSE, fn(*mut u8) -> ())(view);
    let Some(st) = existing() else { return };
    st.list_view = 0;
    for e in st.list_icons.iter_mut() {
        if e.px != 0 {
            crate::free(e.px as *mut u8);
        }
        e.px = 0;
    }
}

/// Replaces `bl FOCUS(page)` at the end of a card's detail page.
pub extern "C" fn wp3_notice_detail(page: Obj) {
    if let Some(st) = existing() {
        if !page.is_null() {
            detail(st, page);
        }
    }
    stock!(S::FOCUS | 1, fn(Obj) -> ())(page);
}

fn detail(st: &mut State, page: Obj) {
    ensure_service(st);
    let view = user_data(page) as Obj;
    let count = child_count(page);
    if view.is_null() || count < 4 {
        return;
    }
    // children: icon, title, the box (message, date), [the stock reply button], the delete pill (user data: index)
    let delete_pill = child(page, count - 1);
    let index = user_data(delete_pill);
    if index >= S::STORE_SLOTS {
        return;
    }
    let Some(i) = ext_of_age(st, index as u8 + 1) else { return };
    let (icon, boxed) = (child(page, 0), child(page, 2));
    if boxed.is_null() || child_count(boxed) < 1 {
        return;
    }
    let message = child(boxed, 0);
    // pack icon at the stock size
    let header = unsafe { *(view.add(S::L_DETAIL_ICON) as *const u32) };
    if let Some((w, h)) = sized(header) {
        if st.detail_px != 0 {
            crate::free(st.detail_px as *mut u8);
        }
        st.detail_px = crate::alloc((w * h * 2) as u32) as u32;
        if st.detail_px != 0 && read_icon(st.ext[i].app, w, h, st.detail_px as *mut u8) {
            st.detail_dsc = [4 | (w as u32) << 10 | (h as u32) << 21, (w * h * 2) as u32, st.detail_px];
            stock!(M.simple_img_set_src, fn(Obj, *const u32) -> ())(icon, st.detail_dsc.as_ptr());
        }
    }
    // the subtitle above the message
    if st.ext[i].sub.len != 0 {
        styled_label(boxed, view, S::L_STYLE_TITLE, st.ext[i].sub.ptr(), WHITE);
        move_child(boxed, child_count(boxed) - 1, 0);
    }
    flex(boxed, FLEX_START);
    prop(boxed, P_PAD_ROW, 12);
    // the iPhone's action as a pill before the delete pill
    if st.ext[i].flags & notice::FLAG_POSITIVE != 0 && st.ext[i].positive.len != 0 {
        let pill = stock!(M.lv_obj_create, fn(Obj) -> Obj)(page);
        stock!(M.lv_obj_set_size, fn(Obj, i32, i32) -> ())(pill, 0x100, 0x56);
        prop(pill, P_RADIUS, 0x8C);
        prop(pill, P_BG_COLOR, STOCK_PILL);
        prop(pill, P_BG_OPA, 255);
        stock!(M.lv_obj_add_flag, fn(Obj, u32) -> ())(pill, FLAG_CLICKABLE);
        unsafe { *(pill.add(0x10) as *mut u32) = index };
        let l = stock!(M.lv_label_create, fn(Obj) -> Obj)(pill);
        stock!(S::ADD_STYLE, fn(Obj, *mut u8, u32) -> ())(l, unsafe { view.add(S::L_STYLE_PILL) }, 0);
        prop(l, P_TEXT_COLOR, WHITE);
        stock!(M.lv_label_set_text, fn(Obj, *const u8) -> ())(l, st.ext[i].positive.ptr());
        stock!(M.lv_obj_align, fn(Obj, u32, i32, i32) -> ())(l, CENTER, 0, 0);
        stock!(M.lv_obj_add_event_cb, fn(Obj, extern "C" fn(*mut u8), u32, *mut u8) -> *mut u8)(
            pill, detail_action, EVENT_CLICKED, view);
        move_child(page, child_count(page) - 1, count - 1);
    }
    flex(page, FLEX_CENTER);
    prop(page, P_PAD_TOP, 20);
    prop(page, P_PAD_ROW, 16);
    prop(page, P_PAD_BOTTOM, 90);
    // the whole message: ask iOS again (the store kept 180 bytes); `service` puts it in when it lands
    st.detail_msg = message as u32;
    st.detail_ready = 0;
    st.refetch = st.ext[i].uid;
    stock!(S::POST_EVENT, fn(u32, u32) -> ())(S::EV_FETCH, st.ext[i].uid);
    st.detail_up = 1;
    on_delete(page, detail_deleted);
}

// the action pill: PerformNotificationAction (positive), then the stock delete pill's path takes the card away; the
// binding goes first, so that path sends no negative action as well
extern "C" fn detail_action(e: *mut u8) {
    if let Some(st) = existing() {
        let target = stock!(S::EVENT_CURRENT_TARGET, fn(*mut u8) -> Obj)(e);
        let index = user_data(target);
        if index < S::STORE_SLOTS {
            if let Some(i) = ext_of_age(st, index as u8 + 1) {
                let uid = st.ext[i].uid;
                st.ext[i].fp = 0;
                queue_action(st, uid, true);
            }
        }
    }
    stock!(DETAIL_DELETE_CB, fn(*mut u8) -> ())(e);
}

extern "C" fn detail_deleted(_e: *mut u8) {
    let Some(st) = existing() else { return };
    if st.detail_px != 0 {
        crate::free(st.detail_px as *mut u8);
        st.detail_px = 0;
    }
    st.detail_msg = 0;
    st.refetch = 0;
    st.detail_up = 0;
}
