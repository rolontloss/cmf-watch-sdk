// How installed apps are named and ordered wherever they are listed: the loader's Apps menu and the Watch 3 Pro's
// stock app list (docs/app-order.md).
//
// The phone's order is a table of package name fields, NUL-padded as in the header; the first all-zero field ends the
// list. It lives in the loader image behind ORDER_MAGIC: the phone patches it into the loader package and installs
// that. The loader reads its own copy; the stub finds it in the loader package on NAND (`Scan`).

pub const ORDER_MAX: usize = 16;
pub const ORDER_MAGIC: &[u8; 8] = b"WP2ORDER";
pub type Order = [[u8; 24]; ORDER_MAX];
pub const ORDER_BYTES: usize = 24 * ORDER_MAX;

/// The name's place in `order`; names not in it come after all of those (ORDER_MAX).
pub fn place(name: &[u8; 24], order: &Order) -> usize {
    order.iter().take_while(|n| n[0] != 0).position(|n| n == name).unwrap_or(ORDER_MAX)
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

/// Finds the order table in a loader package read in chunks: the bytes after the first ORDER_MAGIC.
pub struct Scan {
    matched: usize,
    got: usize,
    table: [u8; ORDER_BYTES],
}

impl Default for Scan {
    fn default() -> Self {
        Self::new()
    }
}

impl Scan {
    pub const fn new() -> Self {
        Scan { matched: 0, got: 0, table: [0; ORDER_BYTES] }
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
            } else if self.got < ORDER_BYTES {
                self.table[self.got] = b;
                self.got += 1;
            }
        }
        self.done()
    }

    pub fn done(&self) -> bool {
        self.got == ORDER_BYTES
    }

    /// The table found, or no order (slot order) when the package ended before it.
    pub fn order(&self) -> Order {
        let mut order = [[0u8; 24]; ORDER_MAX];
        if self.done() {
            for (field, raw) in order.iter_mut().zip(self.table.chunks_exact(24)) {
                field.copy_from_slice(raw);
            }
        }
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
        let mut order: Order = [[0; 24]; ORDER_MAX];
        (order[0], order[1], order[2]) = (field(b"c"), field(b"gone"), field(b"a"));
        order[4] = field(b"b"); // after the end of the list: ignored
        assert_eq!(place(&field(b"c"), &order), 0);
        assert_eq!(place(&field(b"a"), &order), 2);
        assert_eq!(place(&field(b"b"), &order), ORDER_MAX);
        assert_eq!(place(&field(b"a"), &[[0; 24]; ORDER_MAX]), ORDER_MAX);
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
        let mut table = [0u8; ORDER_BYTES];
        table[..13].copy_from_slice(b"guitar-chords");
        table[24..34].copy_from_slice(b"word-guess");
        pkg.extend_from_slice(&table);
        pkg.extend_from_slice(b"WP2ORDER after");
        for size in [1, 7, 64, 512] {
            let mut s = Scan::new();
            let done = pkg.chunks(size).any(|c| s.feed(c));
            assert!(done, "chunk {size}");
            let o = s.order();
            assert_eq!(o[0], field(b"guitar-chords"));
            assert_eq!(o[1], field(b"word-guess"));
            assert_eq!(o[2], [0; 24]);
        }
        let mut s = Scan::new();
        assert!(!s.feed(&pkg[..120]));
        assert_eq!(s.order(), [[0; 24]; ORDER_MAX], "cut short: slot order");
    }
}
