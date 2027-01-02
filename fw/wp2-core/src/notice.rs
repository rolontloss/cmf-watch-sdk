//! iPhone notifications closer to the phone's own (docs/notifications.md): the per-app icon pack the phone installs
//! into `ICON_SLOT`, the list of apps the watch has seen (the phone reads it with `proto::SEEN` to build the pack),
//! and the ANCS Data Source reply: the stub reassembles it, keeps what the stock parser drops (subtitle, the whole
//! message, the action labels) and hands the stock parser a reply it can take.
//!
//! Icon pack, all little-endian:
//!
//! ```text
//! header  "WPIC", u16 version 1, u16 count (1..=128), u16 side 48, u16 format 1 (RGB565 opaque), 4 zero bytes
//! index   count x {u32 fnv1a32(app id), u32 offset from the file start, u8 name length, 31 B UTF-8 name}, by hash
//! pixels  48 * 48 * 2 bytes per icon
//! ```

pub const HEAD: usize = 16;
pub const ENTRY: usize = 40;
pub const SIDE: u16 = 48;
pub const ICON: u32 = SIDE as u32 * SIDE as u32 * 2;
pub const MAX_ICONS: usize = 128;
pub const NAME_MAX: usize = 31;
pub const MAX_PACK: u32 = (HEAD + MAX_ICONS * ENTRY) as u32 + MAX_ICONS as u32 * ICON;
pub const INDEX_MAX: usize = MAX_ICONS * ENTRY;

pub fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

/// The icon count from a pack's header, if the header is one this reader takes and `size` holds the index and
/// every icon.
pub fn pack_count(head: &[u8], size: u32) -> Option<usize> {
    if head.len() < HEAD || &head[0..4] != b"WPIC" || u16_at(head, 4) != 1 || u16_at(head, 8) != SIDE
        || u16_at(head, 10) != 1 || u32_at(head, 12) != 0
    {
        return None;
    }
    let count = u16_at(head, 6) as usize;
    let need = (HEAD + count * ENTRY) as u32 + count as u32 * ICON;
    ((1..=MAX_ICONS).contains(&count) && size >= need && size <= MAX_PACK).then_some(count)
}

/// Checks the index (`count` entries, as read after the header): hashes strictly ascending, names short enough,
/// every icon past the index and inside the file. The stub reads the pack at every popup, so it trusts nothing.
pub fn index_ok(index: &[u8], count: usize, size: u32) -> bool {
    if index.len() < count * ENTRY {
        return false;
    }
    let first = (HEAD + count * ENTRY) as u32;
    let mut prev: Option<u32> = None;
    for e in index[..count * ENTRY].chunks_exact(ENTRY) {
        let (hash, off, len) = (u32_at(e, 0), u32_at(e, 4), e[8] as usize);
        if prev.is_some_and(|p| hash <= p) || len > NAME_MAX || off < first || off.checked_add(ICON).is_none_or(|end| end > size) {
            return false;
        }
        prev = Some(hash);
    }
    true
}

/// One pack entry: where its icon's pixels start and its display name.
#[derive(Debug, PartialEq)]
pub struct Entry<'a> {
    pub offset: u32,
    pub name: &'a [u8],
}

/// The entry for an app id in a checked index (binary search by hash).
pub fn lookup<'a>(index: &'a [u8], count: usize, id: &[u8]) -> Option<Entry<'a>> {
    lookup_hash(index, count, fnv1a32(id))
}

/// `lookup` by the id's hash, for callers that keep only the hash (the list cards).
pub fn lookup_hash(index: &[u8], count: usize, want: u32) -> Option<Entry<'_>> {
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let e = &index[mid * ENTRY..mid * ENTRY + ENTRY];
        match u32_at(e, 0).cmp(&want) {
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
            core::cmp::Ordering::Equal => {
                return Some(Entry { offset: u32_at(e, 4), name: &e[9..9 + (e[8] as usize).min(NAME_MAX)] });
            }
        }
    }
    None
}

/// The apps the watch has seen, as `/NAND:/wp2apps/apps.seen` holds them: u8 count, then count x {u8 length, id}.
/// Ids longer than `SEEN_ID_MAX` are left out (a SEEN reply has room for 62 bytes).
pub const SEEN_MAX: usize = 128;
pub const SEEN_ID_MAX: usize = 62;
pub const SEEN_FILE_MAX: usize = 1 + SEEN_MAX * (1 + SEEN_ID_MAX);

pub struct Seen<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> Seen<'a> {
    /// Over a buffer holding `len` bytes read from the file (0 when there is none); a malformed file reads as empty.
    pub fn new(buf: &'a mut [u8], len: usize) -> Seen<'a> {
        let mut s = Seen { buf, len: len.min(SEEN_FILE_MAX) };
        if s.len == 0 || !s.well_formed() {
            if !s.buf.is_empty() {
                s.buf[0] = 0;
            }
            s.len = 1;
        }
        s
    }

    fn well_formed(&self) -> bool {
        let count = self.buf[0] as usize;
        let mut at = 1;
        for _ in 0..count {
            let Some(&n) = self.buf.get(at) else { return false };
            if n == 0 || n as usize > SEEN_ID_MAX || at + 1 + n as usize > self.len {
                return false;
            }
            at += 1 + n as usize;
        }
        count <= SEEN_MAX && at == self.len
    }

    pub fn count(&self) -> usize {
        self.buf[0] as usize
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    pub fn get(&self, index: usize) -> Option<&[u8]> {
        let mut at = 1;
        for i in 0..self.count() {
            let n = self.buf[at] as usize;
            if i == index {
                return Some(&self.buf[at + 1..at + 1 + n]);
            }
            at += 1 + n;
        }
        None
    }

    /// Adds an id it lacks; true when the list changed (and the file needs writing).
    pub fn add(&mut self, id: &[u8]) -> bool {
        if id.is_empty() || id.len() > SEEN_ID_MAX || self.count() >= SEEN_MAX || (0..self.count()).any(|i| self.get(i) == Some(id)) {
            return false;
        }
        let end = self.len + 1 + id.len();
        if end > self.buf.len() {
            return false;
        }
        self.buf[self.len] = id.len() as u8;
        self.buf[self.len + 1..end].copy_from_slice(id);
        self.buf[0] += 1;
        self.len = end;
        true
    }
}

/// The SEEN reply: status 0, count, length, id.
pub fn seen_reply(seen: &Seen, index: u8, out: &mut [u8]) -> usize {
    out[0] = 0;
    out[1] = seen.count() as u8;
    match seen.get(index as usize) {
        Some(id) if out.len() >= 3 + id.len() => {
            out[2] = id.len() as u8;
            out[3..3 + id.len()].copy_from_slice(id);
            3 + id.len()
        }
        _ => {
            out[2] = 0;
            3
        }
    }
}

// ANCS (Apple's Notification Center Service): attribute ids and the Control Point request the stub sends
pub const APP_ID: u8 = 0;
pub const TITLE: u8 = 1;
pub const SUBTITLE: u8 = 2;
pub const MESSAGE: u8 = 3;
pub const MESSAGE_SIZE: u8 = 4;
pub const DATE: u8 = 5;
pub const POSITIVE: u8 = 6;
pub const NEGATIVE: u8 = 7;

pub const SUBTITLE_MAX: u16 = 64;
pub const MESSAGE_MAX: u16 = 1000;
pub const TITLE_MAX: u16 = 64;

/// GetNotificationAttributes(uid) for everything the stub shows: `[0, uid, 0, 1 max, 2 max, 3 max, 4, 5, 6, 7]`.
pub fn attributes_request(uid: u32, out: &mut [u8; 19]) -> usize {
    out[0] = 0;
    out[1..5].copy_from_slice(&uid.to_le_bytes());
    let mut at = 5;
    for (id, max) in [(APP_ID, 0), (TITLE, TITLE_MAX), (SUBTITLE, SUBTITLE_MAX), (MESSAGE, MESSAGE_MAX), (MESSAGE_SIZE, 0), (DATE, 0), (POSITIVE, 0), (NEGATIVE, 0)] {
        out[at] = id;
        at += 1;
        if max != 0 {
            out[at..at + 2].copy_from_slice(&max.to_le_bytes());
            at += 2;
        }
    }
    at
}

/// PerformNotificationAction(uid, 0 positive / 1 negative).
pub fn action_request(uid: u32, positive: bool) -> [u8; 6] {
    let mut out = [2, 0, 0, 0, 0, if positive { 0 } else { 1 }];
    out[1..5].copy_from_slice(&uid.to_le_bytes());
    out
}

/// A complete GetNotificationAttributes reply, as found by `complete`: the uid and each attribute's value.
#[derive(Default, Debug)]
pub struct Reply<'a> {
    pub uid: u32,
    pub attrs: [&'a [u8]; 8],
}

/// How much of `buf` is one complete command 0 reply that carries every attribute of `attributes_request`, if it
/// is complete yet. Replies come in Data Source fragments with no header of their own, so the stub appends them
/// and asks again after each.
pub fn complete(buf: &[u8]) -> Option<(usize, Reply<'_>)> {
    if buf.len() < 5 || buf[0] != 0 {
        return None;
    }
    let mut r = Reply { uid: u32_at(buf, 1), ..Reply::default() };
    let mut seen = 0u8;
    let mut at = 5;
    while seen != 0xFF {
        let id = *buf.get(at)?;
        let n = u16::from_le_bytes([*buf.get(at + 1)?, *buf.get(at + 2)?]) as usize;
        let value = buf.get(at + 3..at + 3 + n)?;
        if id > NEGATIVE {
            return Some((at, r)); // an attribute nobody asked for: stop at what made sense
        }
        r.attrs[id as usize] = value;
        seen |= 1 << id;
        at += 3 + n;
    }
    Some((at, r))
}

/// How long the GetAppAttributes reply at the start of `buf` is, once it is complete: `[1, app id, 0]`, then
/// `(id, u16 length, value)` for the one attribute the stock asks for (DisplayName).
pub fn app_complete(buf: &[u8]) -> Option<usize> {
    if buf.first() != Some(&1) {
        return None;
    }
    let end = buf.iter().skip(1).position(|&b| b == 0)? + 1;
    let n = u16::from_le_bytes([*buf.get(end + 2)?, *buf.get(end + 3)?]) as usize;
    let total = end + 4 + n;
    (buf.len() >= total).then_some(total)
}

/// The app id of a complete GetAppAttributes reply (`app_complete`).
pub fn app_id(reply: &[u8]) -> &[u8] {
    let end = reply.iter().skip(1).position(|&b| b == 0).map_or(reply.len(), |p| p + 1);
    &reply[1.min(end)..end]
}

/// Writes the reply the stock parser gets: ids 0..=5 only (it gives up at id 6 and later), the title and message cut
/// to `title_max` and `message_max` bytes on a UTF-8 boundary. Returns the length.
pub fn stock_reply(r: &Reply, title_max: usize, message_max: usize, out: &mut [u8]) -> usize {
    out[0] = 0;
    out[1..5].copy_from_slice(&r.uid.to_le_bytes());
    let mut at = 5;
    for id in APP_ID..=DATE {
        let mut v = r.attrs[id as usize];
        let cap = match id {
            TITLE => title_max,
            MESSAGE => message_max,
            _ => usize::MAX,
        };
        v = &v[..utf8_cut(v, cap)];
        if at + 3 + v.len() > out.len() {
            break;
        }
        out[at] = id;
        out[at + 1..at + 3].copy_from_slice(&(v.len() as u16).to_le_bytes());
        out[at + 3..at + 3 + v.len()].copy_from_slice(v);
        at += 3 + v.len();
    }
    at
}

/// The longest prefix of `s` no longer than `max` that does not split a UTF-8 sequence.
pub fn utf8_cut(s: &[u8], max: usize) -> usize {
    if s.len() <= max {
        return s.len();
    }
    let mut n = max;
    while n > 0 && s[n] & 0xC0 == 0x80 {
        n -= 1;
    }
    n
}

/// Notification Source event: Added 0, Modified 1, Removed 2.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Event {
    pub id: u8,
    pub flags: u8,
    pub category: u8,
    pub uid: u32,
}

pub const FLAG_SILENT: u8 = 1;
pub const FLAG_PRE_EXISTING: u8 = 4;
pub const FLAG_POSITIVE: u8 = 8;
pub const FLAG_NEGATIVE: u8 = 16;

pub fn event(data: &[u8]) -> Option<Event> {
    (data.len() >= 8).then(|| Event { id: data[0], flags: data[1], category: data[2], uid: u32_at(data, 4) })
}

/// Watch 3 Pro `jx402_08 1.0.1.77` addresses (docs/notifications.md, "Stock path"; source: own, Ghidra + emulator).
pub mod wp3 {
    /// Notification Source handler `(conn, event)`, called at `NS_CALL`; it drops PreExisting and the first seconds
    /// after a connect, and posts event 7 (fetch the attributes) for Added and Modified
    pub const NS_HANDLER: u32 = 0x1003_92D8;
    pub const NS_CALL: u32 = 0x1003_A83E;
    /// GetNotificationAttributes `(conn, uid)`: AppId, Title, Subtitle, Message (MTU - 3 each), MessageSize, Date
    pub const REQUEST: u32 = 0x1003_AB2C;
    pub const REQUEST_CALL: u32 = 0x1003_B252;
    /// the Data Source parser's mode, u16 (the state block 0x3805E1C8 + 10): 1 while it waits for a GetAppAttributes
    /// reply (set by that request), 0 for notification replies (the stock request clears it after its write); in mode 1
    /// it drops a command 0 reply
    pub const REQUEST_STATE: u32 = 0x3805_E1D2;
    /// the mode 1 parser's own state, u16 (0x3805E1BA + 8): 0 expects the command byte; it is left at 1 (the next
    /// attribute id) after a reply, where a text byte becomes an index into its attribute-name table
    pub const APP_STATE: u32 = 0x3805_E1C2;
    /// the app id of the stock's last GetAppAttributes request, a C string of up to 64 bytes: the mode 1 parser steps
    /// over a reply's app id by this string's length, not by the reply's own terminator
    pub const APP_ASKED: u32 = 0x3806_18D5;
    pub const APP_ASKED_MAX: usize = 64;
    /// Data Source parser `(conn, data, len)`, a streaming state machine fed each fragment; called at `DS_CALL`
    pub const DS_PARSER: u32 = 0x1003_9398;
    pub const DS_CALL: u32 = 0x1003_A854;
    /// Control Point write `(0, buf, len, conn) -> bool`; the buffer must live until the write completes, and a
    /// second write while `CP_BUSY` is set is refused
    pub const CP_WRITE: u32 = 0x1003_AA4D;
    pub const CP_BUSY: u32 = 0x3806_188F;
    /// the message popup: msgbox `POPUP_ID`, whose proc the view registry word `POPUP_PROC_WORD` holds
    pub const POPUP_ID: u32 = 0x128;
    pub const POPUP_PROC: u32 = 0x1005_3FB5;
    pub const POPUP_PROC_WORD: u32 = 0x1000_1478;
    /// msgbox close `(id, 0)`
    pub const POPUP_CLOSE: u32 = 0x100D_13C5;
    /// the popup's events: create, two closes, paint (fills the texts from the newest stored record)
    pub const EV_CREATE: u32 = 0x1A;
    pub const EV_CLOSE: u32 = 0x1B;
    pub const EV_CLOSE2: u32 = 0x1C;
    pub const EV_PAINT: u32 = 0x1D;
    /// the popup's data block (view + 0x10): root, icon (simple img), title (vlabel), body (vlabel in a scroll box),
    /// the font34R font object
    pub const D_ROOT: usize = 0x0C;
    pub const D_ICON: usize = 0x10;
    pub const D_TITLE: usize = 0x14;
    pub const D_BODY: usize = 0x18;
    pub const D_FONT34: usize = 0x48;
    /// stored notifications: 10 slots of 0xFC, +0 age (1 = newest), +8 the title (60 B)
    pub const STORE: u32 = 0x3801_05DC;
    pub const STORE_SLOTS: u32 = 10;
    pub const STORE_STRIDE: u32 = 0xFC;
    pub const STORE_TITLE: u32 = 8;
    /// the longest title the stock keeps whole: at 60 bytes and more it ends the field in "..." (emulator, titles of
    /// 58 to 64 bytes), and the stub could no longer tell whose record it is
    pub const STORE_TITLE_MAX: usize = 59;
    pub const STORE_MESSAGE_MAX: usize = 180;
    /// which notification types show: one bit per type, 0xFF (an app the stock table lacks) is bit 255
    pub const GATE: u32 = 0x3800_B39C;
    /// close of a font opened with font_open_stock
    pub const FONT_CLOSE: u32 = 0x1019_97F5;
    /// vlabel text that keeps the pointer (the prototype's call; the copying one is `vlabel_set_text`)
    pub const VLABEL_SET_STATIC: u32 = 0x1004_2AE5;
    /// the store slot: +1 type (0x29 groups), +4 time, +0x44 the message (180 B); one slot's fingerprint covers +1..+0x44
    pub const STORE_MESSAGE: u32 = 0x44;
    pub const TYPE_GROUP: u8 = 0x29;
    /// post an ANCS state machine event `(code, arg)` (queue message 0x24); code 7 with a uid fetches its attributes
    /// (through `REQUEST`, queued while the Control Point is busy); safe from any thread
    pub const POST_EVENT: u32 = 0x1003_AD85;
    pub const EV_FETCH: u32 = 7;
    /// message list view 0x16 (descriptor 0x10218354): card builder 0x1005F43C, which ends with `bl FOCUS(container)`
    /// at `LIST_DONE_CALL`; the card's detail page (tap, 0x1005FF60) ends with `bl FOCUS(page)` at `DETAIL_DONE_CALL`.
    /// FOCUS (lv group focus for the crown) runs after our hooks change the screens.
    pub const FOCUS: u32 = 0x1013_8C20;
    pub const LIST_DONE_CALL: u32 = 0x1005_F72C;
    pub const DETAIL_DONE_CALL: u32 = 0x1006_03B4;
    /// delete the stored notification of age `index % 10 + 1` (property 0x4C), called by the detail page's delete
    /// pill and the list's two delete paths; Clear All deletes age 1 ten times
    pub const DELETE: u32 = 0x101C_977C;
    pub const DELETE_CALLS: [u32; 3] = [0x1005_F338, 0x1005_FDDA, 0x1005_FE64];
    pub const CLEAR_ALL: u32 = 0x101C_979E;
    pub const CLEAR_ALL_CALL: u32 = 0x1005_F3AA;
    /// the list view's data block (a card's user data): the stock card icon descriptors (12 B per age, from +0x6C), the
    /// detail page's at +0xE4, the header object's height at +0x224, and the styles: time +0x244, title +0x24C,
    /// message +0x254, pill label +0x25C
    pub const L_CARD_ICON: usize = 0x6C;
    pub const L_DETAIL_ICON: usize = 0xE4;
    pub const L_HEADER_H: usize = 0x224;
    pub const L_STYLE_TITLE: usize = 0x24C;
    pub const L_STYLE_PILL: usize = 0x25C;
    /// the list view's close (descriptor 0x10218354 + 0x20) `(view)`; the view's data block is at view + 0x14. It
    /// frees the cards' resources and the view; `LIST_BUILD(data)` builds the cards again (the delete pill's way)
    pub const LIST_CLOSE: u32 = 0x1005_EF8D;
    pub const LIST_CLOSE_WORD: u32 = 0x1021_8374;
    pub const LIST_BUILD: u32 = 0x1005_F43D;
    pub const VIEW_DATA: usize = 0x14;
    /// the list's first card sits this far down (stock 0x78)
    pub const LIST_FIRST_Y: i32 = 0x78;
    /// lv_obj_add_style `(obj, style, selector)` (the card builder's own call; the model lacks it)
    pub const ADD_STYLE: u32 = 0x1013_AA71;
    /// lv_event_get_current_target, as the stock delete pill's callback reads its index (obj + 0x10)
    pub const EVENT_CURRENT_TARGET: u32 = 0x101E_37C3;
    pub const FONT_SMALL: &[u8] = b"/NAND:A/font28R.font\0";
    pub const FONT_TITLE: &[u8] = b"/NAND:A/font36M.font\0";
}

/// The largest stock icon a pack icon is scaled to.
pub const SCALE_MAX: usize = 96;

/// A 48x48 pack icon scaled to the `w` x `h` of the stock icon it replaces (list cards, the detail page): each output
/// pixel is the mean of the source pixels it covers, or the one under it when scaling up. `w`, `h` 1..=SCALE_MAX;
/// `out` holds `w * h` RGB565 pixels.
pub fn scale_icon(src: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let side = SIDE as usize;
    for oy in 0..h {
        let (y0, y1) = (oy * side / h, ((oy + 1) * side / h).max(oy * side / h + 1));
        for ox in 0..w {
            let (x0, x1) = (ox * side / w, ((ox + 1) * side / w).max(ox * side / w + 1));
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = (y * side + x) * 2;
                    let p = u16::from_le_bytes([src[at], src[at + 1]]) as u32;
                    r += p >> 11;
                    g += (p >> 5) & 0x3F;
                    b += p & 0x1F;
                    n += 1;
                }
            }
            let p = ((r / n) << 11 | (g / n) << 5 | (b / n)) as u16;
            out[(oy * w + ox) * 2..(oy * w + ox) * 2 + 2].copy_from_slice(&p.to_le_bytes());
        }
    }
}

/// An LVGL 8 image header's width and height (cf:5, always_zero:3, reserved:2, w:11, h:11).
pub fn img_size(header: u32) -> (usize, usize) {
    (((header >> 10) & 0x7FF) as usize, ((header >> 21) & 0x7FF) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_reply_is_complete_only_with_its_whole_name() {
        let mut r = std::vec![1u8];
        r.extend_from_slice(b"com.apple.mobilemail\0");
        r.extend_from_slice(&[0, 4, 0]);
        r.extend_from_slice(b"Mail");
        assert_eq!(app_complete(&r), Some(r.len()));
        assert_eq!(app_id(&r), b"com.apple.mobilemail");
        for cut in 0..r.len() {
            assert_eq!(app_complete(&r[..cut]), None, "cut {cut}");
        }
        assert_eq!(app_complete(&[0, 1, 2, 3, 4]), None);
    }

    #[test]
    fn a_reply_in_fragments_is_complete_at_its_last_one() {
        let mut r = std::vec![0u8, 72, 0, 0, 0];
        for id in 0..8u8 {
            let v: &[u8] = if id == MESSAGE { &[b's'; 300] } else { b"x" };
            r.push(id);
            r.extend_from_slice(&(v.len() as u16).to_le_bytes());
            r.extend_from_slice(v);
        }
        for cut in [5, 182, 244, r.len() - 1] {
            assert!(complete(&r[..cut]).is_none(), "cut {cut}");
        }
        let (n, reply) = complete(&r).unwrap();
        assert_eq!((n, reply.uid, reply.attrs[MESSAGE as usize].len()), (r.len(), 72, 300));
    }

    fn pack(ids: &[(&str, &str)]) -> std::vec::Vec<u8> {
        let mut entries: std::vec::Vec<(u32, &str)> = ids.iter().map(|(id, name)| (fnv1a32(id.as_bytes()), *name)).collect();
        entries.sort();
        let n = entries.len();
        let mut out = std::vec::Vec::new();
        out.extend_from_slice(b"WPIC");
        for v in [1u16, n as u16, 48, 1] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&[0; 4]);
        for (i, (h, name)) in entries.iter().enumerate() {
            out.extend_from_slice(&h.to_le_bytes());
            out.extend_from_slice(&((HEAD + n * ENTRY) as u32 + i as u32 * ICON).to_le_bytes());
            out.push(name.len() as u8);
            let mut nb = [0u8; 31];
            nb[..name.len()].copy_from_slice(name.as_bytes());
            out.extend_from_slice(&nb);
        }
        for i in 0..n {
            out.extend(core::iter::repeat_n(i as u8, ICON as usize));
        }
        out
    }

    #[test]
    fn scale_icon_averages_blocks() {
        let mut src = [0u8; ICON as usize];
        for y in 0..48 {
            for x in 0..48 {
                let p: u16 = if x < 24 { 0xF800 } else { 0x001F };
                src[(y * 48 + x) * 2..(y * 48 + x) * 2 + 2].copy_from_slice(&p.to_le_bytes());
            }
        }
        let mut out = [0u8; 2 * 2 * 2];
        scale_icon(&src, 2, 2, &mut out);
        assert_eq!(u16::from_le_bytes([out[0], out[1]]), 0xF800);
        assert_eq!(u16::from_le_bytes([out[2], out[3]]), 0x001F);
        let mut same = [0u8; ICON as usize];
        scale_icon(&src, 48, 48, &mut same);
        assert_eq!(same, src);
        let mut big = std::vec![0u8; 96 * 96 * 2];
        scale_icon(&src, 96, 96, &mut big);
        assert_eq!(u16::from_le_bytes([big[0], big[1]]), 0xF800);
        assert_eq!(u16::from_le_bytes([big[95 * 2], big[95 * 2 + 1]]), 0x001F);
        assert_eq!(img_size(4 | 30 << 10 | 28 << 21), (30, 28));
    }

    #[test]
    fn fnv_vectors() {
        assert_eq!(fnv1a32(b""), 0x811C_9DC5);
        assert_eq!(fnv1a32(b"a"), 0xE40C_292C);
        assert_eq!(fnv1a32(b"foobar"), 0xBF9C_F968);
    }

    #[test]
    fn pack_round_trip() {
        let p = pack(&[("com.apple.mobilemail", "Mail"), ("net.whatsapp.WhatsApp", "WhatsApp"), ("org.whispersystems.signal", "Signal")]);
        let size = p.len() as u32;
        let count = pack_count(&p, size).unwrap();
        assert_eq!(count, 3);
        let index = &p[HEAD..HEAD + count * ENTRY];
        assert!(index_ok(index, count, size));
        let e = lookup(index, count, b"net.whatsapp.WhatsApp").unwrap();
        assert_eq!(e.name, b"WhatsApp");
        assert!(p[e.offset as usize..(e.offset + ICON) as usize].iter().all(|&b| b == p[e.offset as usize]));
        assert!(lookup(index, count, b"com.example.none").is_none());
    }

    #[test]
    fn pack_refusals() {
        let p = pack(&[("a", "A"), ("b", "B")]);
        let size = p.len() as u32;
        assert!(pack_count(&p, size - 1).is_none(), "short file");
        let mut bad = p.clone();
        bad[0] = b'X';
        assert!(pack_count(&bad, size).is_none());
        let mut bad = p.clone();
        bad[8] = 47;
        assert!(pack_count(&bad, size).is_none(), "side");
        // swapped entries: not ascending
        let mut bad = p.clone();
        let (a, b) = bad[HEAD..HEAD + 2 * ENTRY].split_at_mut(ENTRY);
        a.swap_with_slice(b);
        assert!(!index_ok(&bad[HEAD..], 2, size));
        // an icon past the end
        let mut bad = p.clone();
        bad[HEAD + ENTRY + 4..HEAD + ENTRY + 8].copy_from_slice(&size.to_le_bytes());
        assert!(!index_ok(&bad[HEAD..], 2, size));
        // a name too long
        let mut bad = p.clone();
        bad[HEAD + 8] = 32;
        assert!(!index_ok(&bad[HEAD..], 2, size));
    }

    #[test]
    fn seen_list() {
        let mut buf = [0u8; SEEN_FILE_MAX];
        let mut s = Seen::new(&mut buf, 0);
        assert_eq!(s.count(), 0);
        assert!(s.add(b"com.apple.mobilemail"));
        assert!(!s.add(b"com.apple.mobilemail"));
        assert!(s.add(b"net.whatsapp.WhatsApp"));
        assert!(!s.add(&[b'x'; 63]));
        assert_eq!(s.get(1), Some(&b"net.whatsapp.WhatsApp"[..]));
        let len = s.bytes().len();
        let mut copy = buf;
        let again = Seen::new(&mut copy, len);
        assert_eq!(again.count(), 2);
        let mut out = [0u8; 65];
        assert_eq!(seen_reply(&again, 0, &mut out), 3 + 20);
        assert_eq!(&out[..3], &[0, 2, 20]);
        assert_eq!(seen_reply(&again, 5, &mut out), 3);
        assert_eq!(&out[..3], &[0, 2, 0]);
        // a broken file reads as empty
        let mut junk = [9u8; 10];
        assert_eq!(Seen::new(&mut junk, 10).count(), 0);
    }

    #[test]
    fn seen_list_fills_up() {
        let mut buf = [0u8; SEEN_FILE_MAX];
        let mut s = Seen::new(&mut buf, 0);
        for i in 0..SEEN_MAX {
            let mut id = [b'a'; SEEN_ID_MAX];
            id[..3].copy_from_slice(&[b'0' + (i / 100) as u8, b'0' + (i / 10 % 10) as u8, b'0' + (i % 10) as u8]);
            assert!(s.add(&id), "{i}");
        }
        assert!(!s.add(b"one.more"));
        assert_eq!(s.bytes().len(), SEEN_FILE_MAX);
    }

    fn reply_bytes(uid: u32, attrs: &[(u8, &[u8])]) -> std::vec::Vec<u8> {
        let mut out = std::vec![0u8];
        out.extend_from_slice(&uid.to_le_bytes());
        for (id, v) in attrs {
            out.push(*id);
            out.extend_from_slice(&(v.len() as u16).to_le_bytes());
            out.extend_from_slice(v);
        }
        out
    }

    #[test]
    fn request_layout() {
        let mut out = [0u8; 19];
        let n = attributes_request(7, &mut out);
        assert_eq!(n, 19);
        assert_eq!(out, [0, 7, 0, 0, 0, 0, 1, 64, 0, 2, 64, 0, 3, 0xE8, 3, 4, 5, 6, 7]);
        assert_eq!(action_request(7, false), [2, 7, 0, 0, 0, 1]);
    }

    #[test]
    fn reply_reassembly_and_stock_copy() {
        let message = "Booth is up. Bring the extra tablecloth and the card reader charger when you come.".repeat(4);
        let full = reply_bytes(7, &[(0, b"net.whatsapp.WhatsApp"), (1, b"Sam Ortiz"), (2, b"Market crew"), (3, message.as_bytes()),
            (4, b"332"), (5, b"20261222T091500"), (6, b"Reply"), (7, b"Clear")]);
        for cut in [1, 5, 30, full.len() - 1] {
            assert!(complete(&full[..cut]).is_none(), "{cut}");
        }
        let (used, r) = complete(&full).unwrap();
        assert_eq!(used, full.len());
        assert_eq!(r.uid, 7);
        assert_eq!(r.attrs[SUBTITLE as usize], b"Market crew");
        assert_eq!(r.attrs[POSITIVE as usize], b"Reply");
        assert_eq!(r.attrs[MESSAGE as usize].len(), message.len());
        let mut out = [0u8; 400];
        let n = stock_reply(&r, 60, 180, &mut out);
        let (_, back) = complete_prefix(&out[..n]);
        assert_eq!(back.attrs[MESSAGE as usize].len(), 180);
        assert_eq!(back.attrs[APP_ID as usize], b"net.whatsapp.WhatsApp");
    }

    #[test]
    fn a_long_title_fits_the_stock_field_with_its_nul() {
        let long = "ABCDEFGHIJ".repeat(7);
        for n in [58, 59, 60, 61, 64] {
            let full = reply_bytes(7, &[(0, b"a.b"), (1, &long.as_bytes()[..n]), (2, b""), (3, b"text"), (4, b"4"), (5, b""), (6, b""), (7, b"")]);
            let mut out = [0u8; 400];
            let n = stock_reply(&complete(&full).unwrap().1, wp3::STORE_TITLE_MAX, wp3::STORE_MESSAGE_MAX, &mut out);
            let (_, back) = complete_prefix(&out[..n]);
            // the field runs up to the message: 60 bytes, the last one a NUL
            assert!(back.attrs[TITLE as usize].len() < (wp3::STORE_MESSAGE - wp3::STORE_TITLE) as usize);
        }
    }

    // a stock copy has no ids 6/7, so `complete` would wait for more: walk it by hand
    fn complete_prefix(buf: &[u8]) -> (usize, Reply<'_>) {
        let mut r = Reply { uid: u32_at(buf, 1), ..Reply::default() };
        let mut at = 5;
        let mut ids = std::vec::Vec::new();
        while at < buf.len() {
            let n = u16_at(buf, at + 1) as usize;
            ids.push(buf[at]);
            r.attrs[buf[at] as usize] = &buf[at + 3..at + 3 + n];
            at += 3 + n;
        }
        assert_eq!(ids, [0, 1, 2, 3, 4, 5]);
        (at, r)
    }

    #[test]
    fn utf8_cuts_on_boundaries() {
        let s = "ab\u{e9}\u{1F600}".as_bytes(); // a b é (2) 😀 (4)
        assert_eq!(utf8_cut(s, 3), 2);
        assert_eq!(utf8_cut(s, 4), 4);
        assert_eq!(utf8_cut(s, 7), 4);
        assert_eq!(utf8_cut(s, 8), 8);
    }

    #[test]
    fn source_events() {
        assert_eq!(event(&[2, 0, 4, 1, 7, 0, 0, 0]), Some(Event { id: 2, flags: 0, category: 4, uid: 7 }));
        assert!(event(&[0; 7]).is_none());
    }
}
