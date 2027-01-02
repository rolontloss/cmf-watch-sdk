//! Stub 70 (Watch 3 Pro): the app pages next to the face, kept by the stub apart from the stock card list. The stock
//! list (`cards`, property 0x32) holds 8 cards and the watch's own take 6 of them, so pages kept there ran out at two.
//! The stub keeps them here instead, one per app slot at most, in `Wp3Ram::pages` and `PATH`, and its card-list hook
//! (firmwares/fmc/wp3-stub pager.rs) adds them after the stock entries when the pager is laid out, so they sit next to
//! the face. The stock list keeps its own format: a stock firmware, an older stub and the phone's 0x906D see only the
//! stock cards. Pages an older stub kept in the stock list still show (`order`), and the first change of the list here
//! moves them over (`strip_stock`). The phone reads and sets the list with proto PAGES.

use crate::cards::{self, Fmt};
use crate::layout::SLOTS_MAX;

/// Pages at most: one per app slot of stub 70's 24 (`cards::WP3.slots` is 128 from stub 71). The size of `List` and the
/// file, which the loader reads in Wp3Ram as the stub does, so it stays; a page's slot may be any app slot.
pub const MAX: usize = 24;
pub const PATH: &[u8] = b"/NAND:/wp2apps/pages\0";
/// the file: `n`, then MAX slots (the first `n` used), always this size
pub const FILE_BYTES: usize = 1 + MAX;

/// The pages, nearest the face first.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct List {
    pub n: u8,
    pub slots: [u8; MAX],
}

impl List {
    pub const EMPTY: List = List { n: 0, slots: [0; MAX] };

    pub fn as_slice(&self) -> &[u8] {
        &self.slots[..usize::from(self.n).min(MAX)]
    }

    /// How far `slot`'s page is from the face among these: 0 is the page a swipe from the face shows first.
    pub fn rank(&self, slot: u8) -> Option<usize> {
        self.as_slice().iter().position(|&s| s == slot)
    }

    pub fn has(&self, slot: u8) -> bool {
        self.rank(slot).is_some()
    }

    /// The list from these slots in this order; repeats and slots past `slots` are left out.
    pub fn from_slots(wanted: &[u8], slots: u8) -> List {
        let mut l = List::EMPTY;
        for &s in wanted {
            if s < slots && s < SLOTS_MAX && !l.has(s) && usize::from(l.n) < MAX {
                l.slots[usize::from(l.n)] = s;
                l.n += 1;
            }
        }
        l
    }

    /// Takes `slot`'s page out (the later ones move up). True if it was there.
    pub fn remove(&mut self, slot: u8) -> bool {
        let Some(i) = self.rank(slot) else { return false };
        let n = usize::from(self.n);
        self.slots.copy_within(i + 1..n, i);
        self.slots[n - 1] = 0;
        self.n -= 1;
        true
    }

    /// Adds `slot`'s page after the others, farthest from the face (the phone reorders them), or takes it out.
    /// True = now shown.
    pub fn toggle(&mut self, slot: u8) -> bool {
        if self.remove(slot) {
            return false;
        }
        if usize::from(self.n) < MAX && slot < SLOTS_MAX {
            self.slots[usize::from(self.n)] = slot;
            self.n += 1;
        }
        self.has(slot)
    }

    pub fn encode(&self) -> [u8; FILE_BYTES] {
        let mut b = [0u8; FILE_BYTES];
        b[0] = self.n;
        b[1..].copy_from_slice(&self.slots);
        b
    }

    /// A list read back from `PATH`; a short or damaged file is an empty list.
    pub fn decode(b: &[u8], slots: u8) -> List {
        if b.len() < FILE_BYTES || usize::from(b[0]) > MAX {
            return List::EMPTY;
        }
        List::from_slots(&b[1..1 + usize::from(b[0])], slots)
    }
}

/// Every page the pager shows, nearest the face first: this list's (appended after the stock entries, so next to the
/// face), then any an older stub left in the stock list `c` that this list does not hold. (count, slots)
pub fn order(f: &Fmt, list: &List, c: &[u8]) -> (usize, [u8; MAX + 8]) {
    let mut out = [0u8; MAX + 8];
    let mut n = 0;
    for &s in list.as_slice() {
        out[n] = s;
        n += 1;
    }
    let (k, stock) = cards::pages(f, c);
    for &s in &stock[..k] {
        if !list.has(s) {
            out[n] = s;
            n += 1;
        }
    }
    (n, out)
}

/// The pager's view ids after the stock's: `ids[..n]` came from the stock list; a page there that this list also
/// holds goes (the list places it), then the list's pages follow, farthest from the face first, so its first page is
/// the last id, the one next to the face. Returns the new count; `ids` has room for `n + list.n`.
pub fn append(f: &Fmt, list: &List, ids: &mut [u16], n: usize) -> usize {
    let mut k = 0;
    for i in 0..n {
        let v = ids[i];
        if cards::page_slot(f, v.into()).is_some_and(|s| list.has(s)) {
            continue;
        }
        ids[k] = v;
        k += 1;
    }
    for &s in list.as_slice().iter().rev() {
        if k < ids.len() {
            ids[k] = f.page_view + u16::from(s);
            k += 1;
        }
    }
    k
}

/// Takes every app page out of the stock list (an older stub's), keeping the rest in order. True if any went.
pub fn strip_stock(f: &Fmt, c: &mut [u8]) -> bool {
    let (k, stock) = cards::pages(f, c);
    for &s in &stock[..k] {
        cards::forget_page(f, c, s);
    }
    k > 0
}

/// The list in Wp3Ram, read from `PATH` the first time (stub 70). `ram` gives the app slots of the running stub.
#[cfg(target_os = "none")]
pub fn get(m: &crate::model::Model, ram: &crate::layout::StubRam) -> &'static mut List {
    let pages = crate::layout::wp3_ram(m.stub_ram);
    if pages.pages_loaded == 0 {
        let mut b = [0u8; FILE_BYTES];
        let mut file: crate::port::File = [0; core::mem::size_of::<crate::port::File>()];
        if crate::port::open(m, &mut file, PATH, crate::port::READ) >= 0 {
            let ok = crate::port::read_exact(m, &mut file, &mut b);
            crate::port::close(m, &mut file);
            if !ok {
                b = [0; FILE_BYTES];
            }
        }
        pages.pages = List::decode(&b, ram.slots(m));
        pages.pages_loaded = 1;
    }
    &mut pages.pages
}

/// Changes the list with `f` (true = changed): saves it to `PATH`, moves the pages an older stub kept in the stock list
/// out of it, and lays the pager out again (cards::edit stores the stock list as the phone's 0x906D set does).
#[cfg(target_os = "none")]
pub fn edit(m: &crate::model::Model, ram: &crate::layout::StubRam, f: impl FnOnce(&mut List) -> bool) -> bool {
    let list = get(m, ram);
    let before = *list;
    // the legacy pages first, at the end (farthest from the face), so none drops off the pager when the list changes
    let c = cards::stored(m);
    let (k, stock) = cards::pages(cards::fmt(m), &c[..cards::fmt(m).bytes]);
    for &s in &stock[..k] {
        if !list.has(s) && usize::from(list.n) < MAX {
            list.slots[usize::from(list.n)] = s;
            list.n += 1;
        }
    }
    if !f(list) && *list == before {
        return false;
    }
    let b = list.encode();
    let mut file: crate::port::File = [0; core::mem::size_of::<crate::port::File>()];
    if crate::port::open(m, &mut file, PATH, crate::port::WRITE | crate::port::CREATE) >= 0 {
        crate::port::write(m, &mut file, &b);
        crate::port::sync(m, &mut file);
        crate::port::close(m, &mut file);
    }
    cards::edit(m, |f, c| {
        strip_stock(f, c);
        true
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::WP3;

    fn page(slot: u8) -> u16 {
        WP3.page_view + u16::from(slot)
    }

    #[test]
    fn toggle_adds_farthest_and_removes() {
        let mut l = List::EMPTY;
        assert!(l.toggle(3));
        assert!(l.toggle(1));
        assert!(l.toggle(7));
        assert_eq!(l.as_slice(), &[3, 1, 7]);
        assert_eq!((l.rank(3), l.rank(7), l.rank(2)), (Some(0), Some(2), None));
        assert!(!l.toggle(1));
        assert_eq!(l.as_slice(), &[3, 7]);
        assert!(!l.toggle(SLOTS_MAX), "no slot past the last");
        assert_eq!(l.as_slice(), &[3, 7]);
    }

    #[test]
    fn a_page_for_every_slot() {
        let mut l = List::EMPTY;
        for s in 0..MAX as u8 {
            assert!(l.toggle(s));
        }
        assert_eq!(usize::from(l.n), MAX);
        let all: [u8; MAX] = core::array::from_fn(|i| i as u8);
        assert_eq!(l.as_slice(), &all);
    }

    #[test]
    fn from_slots_drops_repeats_and_unknown_slots() {
        let l = List::from_slots(&[5, 2, 5, 30, 23, 2], 24);
        assert_eq!(l.as_slice(), &[5, 2, 23]);
        assert_eq!(List::from_slots(&[20, 3], 16).as_slice(), &[3]);
    }

    #[test]
    fn file_round_trip() {
        let l = List::from_slots(&[4, 0, 9], 24);
        let b = l.encode();
        assert_eq!(b.len(), FILE_BYTES);
        assert_eq!(&b[..4], &[3, 4, 0, 9]);
        assert_eq!(List::decode(&b, 24), l);
        assert_eq!(List::decode(&b[..3], 24), List::EMPTY, "short file");
        let mut bad = b;
        bad[0] = 25;
        assert_eq!(List::decode(&bad, 24), List::EMPTY, "count past MAX");
    }

    // the stock list as the 3 Pro ships it: six mapped cards
    fn stock() -> [u8; 0x122] {
        let mut c = [0u8; 0x122];
        for (i, v) in [33u16, 25, 26, 27, 28, 29].iter().enumerate() {
            c[i * 36] = 3;
            c[i * 36 + 2..i * 36 + 4].copy_from_slice(&v.to_le_bytes());
        }
        c
    }

    fn with_view(c: &mut [u8], i: usize, view: u16) {
        c[i * 36] = 2;
        c[i * 36 + 2..i * 36 + 4].copy_from_slice(&view.to_le_bytes());
    }

    #[test]
    fn six_pages_after_six_stock_cards_and_a_widget() {
        let l = List::from_slots(&[1, 2, 3, 4, 5, 6], 24);
        // face, then the stock's 6 mapped cards (their views) and one widget card, as CardList fills them
        let mut ids = [0u16; 1 + 8 + MAX];
        let stock_ids = [0x10u16, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x1A0];
        ids[..8].copy_from_slice(&stock_ids);
        let n = 1 + append(&WP3, &l, &mut ids[1..], 7);
        assert_eq!(n, 14);
        assert_eq!(&ids[..8], &stock_ids);
        // farthest first: the list's first page is the last id, next to the face
        assert_eq!(&ids[8..14], &[page(6), page(5), page(4), page(3), page(2), page(1)]);
    }

    #[test]
    fn a_page_in_both_lists_shows_once_where_this_list_puts_it() {
        let l = List::from_slots(&[2, 9], 24);
        let mut ids = [0u16; 1 + 8 + MAX];
        ids[..4].copy_from_slice(&[0x2F, page(9), 0x30, page(4)]);
        let n = append(&WP3, &l, &mut ids, 4);
        assert_eq!(&ids[..n], &[0x2F, 0x30, page(4), page(9), page(2)]);
        let mut c = stock();
        with_view(&mut c, 6, page(4));
        with_view(&mut c, 7, page(9));
        // nearest the face first: the list's, then the stock list's page 4 (9 is the list's)
        let (k, o) = order(&WP3, &l, &c);
        assert_eq!(&o[..k], &[2, 9, 4]);
    }

    #[test]
    fn strip_takes_only_pages_out_of_the_stock_list() {
        let mut c = stock();
        with_view(&mut c, 6, page(4));
        with_view(&mut c, 7, page(9));
        assert!(strip_stock(&WP3, &mut c));
        assert_eq!(c, stock());
        assert!(!strip_stock(&WP3, &mut c));
    }
}
