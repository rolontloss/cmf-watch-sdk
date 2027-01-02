// How installed apps are named and ordered wherever they are listed: the loader's Apps menu and the Watch 3 Pro's
// stock app list (docs/app-order.md).
//
// The phone's order is a table of package name fields, NUL-padded as in the header; the first all-zero field ends the
// list. It lives in the loader image behind ORDER_MAGIC: the phone patches it into the loader package and installs
// that. The loader reads its own copy; the stub finds it in the loader package on NAND (`Scan`). The table has a
// field per app slot of the loader's model (`Model::app_slots`): 16 in every loader before stub 26 (29 on the Watch
// Pro 2), 24 after, layout::SLOTS_MAX in a Watch 3 Pro loader from stub 71. A table longer than ORDER_SHORT is followed by ORDER_END,
// so a host (and the stub) can tell it from 16 fields followed by code, and a longer reader a 24-field table.

pub const ORDER_MAGIC: &[u8; 8] = b"WP2ORDER";
pub const ORDER_END: &[u8; 8] = b"ORDEREND";
/// fields of the table every loader before stub 26 has
pub const ORDER_SHORT: usize = 16;
/// fields of the Watch Pro 2's table from stub 29 and the Watch 3 Pro's of stubs 26..70, ORDER_END after them
pub const ORDER_MID: usize = 24;
pub type Order<const N: usize> = [[u8; 24]; N];

/// The name's place in `order`; names not in it come after all of those (`order.len()`).
pub fn place(name: &[u8; 24], order: &[[u8; 24]]) -> usize {
    order.iter().take_while(|n| n[0] != 0).position(|n| n == name).unwrap_or(order.len())
}

/// A store app's package name is its folder name: "word-guess" shows as "Word Guess". A name of anything but
/// lowercase letters, digits, `-` and `_` stays as it is.
pub fn title(name: &mut [u8]) {
    if !name.iter().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_')) {
        return;
    }
    let mut start = true;
    for b in name {
        if matches!(*b, b'-' | b'_') {
            *b = b' ';
        } else if start {
            *b = b.to_ascii_uppercase();
        }
        start = *b == b' ';
    }
}

/// Finds the order table of N fields in a loader package read in chunks: the bytes after the first ORDER_MAGIC (and,
/// for N > ORDER_SHORT, the ORDER_END marker after them).
pub struct Scan<const N: usize> {
    matched: usize,
    got: usize,
    table: Order<N>,
    end: [u8; 8],
}

impl<const N: usize> Default for Scan<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Scan<N> {
    const END_LEN: usize = if N > ORDER_SHORT { ORDER_END.len() } else { 0 };
    const LEN: usize = 24 * N + Self::END_LEN;

    pub const fn new() -> Self {
        Scan { matched: 0, got: 0, table: [[0; 24]; N], end: [0; 8] }
    }

    /// Takes the next chunk; true once the whole table is in.
    pub fn feed(&mut self, chunk: &[u8]) -> bool {
        for &b in chunk {
            if self.matched < ORDER_MAGIC.len() {
                self.matched = if b == ORDER_MAGIC[self.matched] {
                    self.matched + 1
                } else if b == ORDER_MAGIC[0] {
                    1
                } else {
                    0
                };
            } else if self.got < 24 * N {
                self.table[self.got / 24][self.got % 24] = b;
                self.got += 1;
            } else if self.got < Self::LEN {
                self.end[self.got - 24 * N] = b;
                self.got += 1;
            }
        }
        self.done()
    }

    pub fn done(&self) -> bool {
        self.got == Self::LEN
    }

    /// The fields of the table found that count; none (slot order) when the package ended before it. Without
    /// ORDER_END after N fields the loader is an older one: ORDER_MID fields when the marker follows those, else
    /// ORDER_SHORT.
    pub fn fields(&self) -> &[[u8; 24]] {
        if !self.done() {
            return &[];
        }
        let mid_end = N > ORDER_MID && &self.table[ORDER_MID][..ORDER_END.len()] == ORDER_END;
        let n = match () {
            _ if Self::END_LEN == 0 || &self.end == ORDER_END => N,
            _ if mid_end => ORDER_MID,
            _ => ORDER_SHORT,
        };
        &self.table[..n]
    }

    /// `fields` as a whole table, the rest empty.
    pub fn order(&self) -> Order<N> {
        let mut order = [[0u8; 24]; N];
        let f = self.fields();
        order[..f.len()].copy_from_slice(f);
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &[u8]) -> [u8; 24] {
        let mut f = [0; 24];
        f[..name.len()].copy_from_slice(name);
        f
    }

    #[test]
    fn places_listed_names_first() {
        let mut order: Order<16> = [[0; 24]; 16];
        (order[0], order[1], order[2]) = (field(b"c"), field(b"gone"), field(b"a"));
        order[4] = field(b"b"); // after the end of the list: ignored
        assert_eq!(place(&field(b"c"), &order), 0);
        assert_eq!(place(&field(b"a"), &order), 2);
        assert_eq!(place(&field(b"b"), &order), 16);
        assert_eq!(place(&field(b"a"), &[[0; 24]; 24]), 24);
        let mut long: Order<24> = [[0; 24]; 24];
        long[..23].fill(field(b"x"));
        long[23] = field(b"last");
        assert_eq!(place(&field(b"last"), &long), 23);
    }

    #[test]
    fn store_names_become_titles() {
        let shown = |name: &str| {
            let mut b = name.as_bytes().to_vec();
            title(&mut b);
            String::from_utf8(b).unwrap()
        };
        for (name, want) in [
            ("word-guess", "Word Guess"), ("tic-tac-toe", "Tic Tac Toe"), ("my_app", "My App"), ("snake", "Snake"),
            ("twenty48", "Twenty48"), ("Live Apps", "Live Apps"), ("Wi-Fi", "Wi-Fi"), ("did i?", "did i?"),
            ("\u{e9}t\u{e9}", "\u{e9}t\u{e9}"), ("guitar-chords", "Guitar Chords"),
        ] {
            assert_eq!(shown(name), want);
        }
    }

    #[test]
    fn scan_finds_the_table_across_chunks() {
        let mut pkg = vec![0x57u8; 100]; // 'W' noise right before the magic
        pkg.extend_from_slice(b"WP2ORDWP2ORDER");
        let mut table = [0u8; 24 * 16];
        table[..13].copy_from_slice(b"guitar-chords");
        table[24..34].copy_from_slice(b"word-guess");
        pkg.extend_from_slice(&table);
        pkg.extend_from_slice(b"WP2ORDER after");
        for size in [1, 7, 64, 512] {
            let mut s = Scan::<16>::new();
            let done = pkg.chunks(size).any(|c| s.feed(c));
            assert!(done, "chunk {size}");
            let o = s.order();
            assert_eq!(o[0], field(b"guitar-chords"));
            assert_eq!(o[1], field(b"word-guess"));
            assert_eq!(o[2], [0; 24]);
        }
        let mut s = Scan::<16>::new();
        assert!(!s.feed(&pkg[..120]));
        assert_eq!(s.order(), [[0; 24]; 16], "cut short: slot order");
    }

    // a 24-field table ends in ORDER_END; read from an older loader (16 fields, then code) only 16 count
    #[test]
    fn long_table_needs_its_end_marker() {
        let names: Vec<[u8; 24]> = (0..24u8).map(|i| field(&[b'a' + i])).collect();
        let mut long = b"xxWP2ORDER".to_vec();
        names.iter().for_each(|n| long.extend_from_slice(n));
        long.extend_from_slice(ORDER_END);
        long.extend_from_slice(&[0xAA; 40]);
        for size in [1, 5, 512] {
            let mut s = Scan::<24>::new();
            assert!(long.chunks(size).any(|c| s.feed(c)), "chunk {size}");
            assert_eq!(s.order().to_vec(), names);
        }
        let mut old = b"WP2ORDER".to_vec();
        names[..16].iter().for_each(|n| old.extend_from_slice(n));
        old.extend_from_slice(&[0x5A; 24 * 8 + 8 + 40]); // the older loader's code
        let mut s = Scan::<24>::new();
        assert!(s.feed(&old));
        let o = s.order();
        assert_eq!(o[..16].to_vec(), names[..16].to_vec());
        assert!(o[16..].iter().all(|f| f == &[0; 24]));
        // the long table read as a short one: its first 16 fields
        let mut s = Scan::<16>::new();
        assert!(s.feed(&long));
        assert_eq!(s.order().to_vec(), names[..16].to_vec());
    }

    // stub 71: a 128-field reader takes a 24-field table (ORDER_END after field 24) whole and an older 16 as 16; a
    // 24-field reader takes the 128-field table's first 16 (no marker after 24)
    #[test]
    fn long_table_reads_24_and_its_own() {
        const N: usize = crate::layout::SLOTS_MAX as usize;
        let names: Vec<[u8; 24]> = (0..N as u8).map(|i| field(&[b'a' + i / 26, b'a' + i % 26])).collect();
        let table = |n: usize, end: bool| {
            let mut t = b"..WP2ORDER".to_vec();
            names[..n].iter().for_each(|f| t.extend_from_slice(f));
            if end {
                t.extend_from_slice(ORDER_END);
            }
            t.extend_from_slice(&[0x5A; 24 * N]); // the code after it
            t
        };
        let read = |t: &[u8]| {
            let mut s = Scan::<N>::new();
            assert!(t.chunks(9).any(|c| s.feed(c)));
            s.fields().to_vec()
        };
        assert_eq!(read(&table(N, true)), names);
        assert_eq!(read(&table(24, true)), names[..24].to_vec());
        assert_eq!(read(&table(16, false)), names[..16].to_vec());
        let mut s = Scan::<24>::new();
        assert!(s.feed(&table(N, true)));
        assert_eq!(s.fields().to_vec(), names[..16].to_vec());
        assert_eq!(place(&names[N - 1], &read(&table(N, true))), N - 1);
        assert_eq!(place(&names[N - 1], &read(&table(24, true))), 24, "not in it: after all of them");
    }
}
