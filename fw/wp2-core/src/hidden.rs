//! Apps the user hid from the app list (stub 43 the stock ones, 48 the installed ones too; Cinder and Ember,
//! docs/firmwares.md "Hidden apps"): a u64, little-endian, in PATH; no file = none. Bit i < ROWS is a stock row
//! (docs/firmwares.md "Stock app list"), bit `slot(n)` the app in slot n; stubs 43..47 know only the first four bytes. Written
//! by the loader (the sheet of a long press, the "Hidden apps" screen) and, when the slot's app goes, by the stub; read by the
//! stub at every layout of the list.
#[cfg(any(target_os = "none", test))]
use crate::fs;
/// the slots it covers: the Watch Pro 2's (the Watch 3 Pro hides no apps), bits SLOT0.. of the u64
use crate::layout::SLOTS_24 as SLOTS_MAX;

pub const PATH: &[u8] = b"/NAND:/wp2apps/hide.cfg\0";
pub const ROWS: u8 = 25;
/// Settings has the way back ("Hidden apps"), so it always shows
pub const SETTINGS: u8 = 24;
const SLOT0: u8 = 32;
/// The most apps that can be hidden: every slot's and every stock row but Settings
pub const MOST: usize = (SLOTS_MAX + ROWS - 1) as usize;

/// The bit of the app in slot `n`; for the loader's and the other special slots one that cannot be hidden.
pub fn slot(n: u8) -> u8 {
    n.saturating_add(SLOT0)
}

pub fn can_hide(bit: u8) -> bool {
    (bit < ROWS && bit != SETTINGS) || (SLOT0..SLOT0 + SLOTS_MAX).contains(&bit)
}

pub fn is_hidden(mask: u64, bit: u8) -> bool {
    can_hide(bit) && mask >> bit & 1 != 0
}

/// The mask in the file's bytes, without the bits that cannot be hidden.
pub fn mask(raw: [u8; 8]) -> u64 {
    let stock = ((1 << ROWS) - 1) & !(1 << SETTINGS);
    u64::from_le_bytes(raw) & (stock | ((1 << SLOTS_MAX) - 1) << SLOT0)
}

/// `mask` with `bit` hidden or shown
pub fn with(mask: u64, bit: u8, hide: bool) -> u64 {
    match (can_hide(bit), hide) {
        (false, _) => mask,
        (_, true) => mask | 1 << bit,
        (_, false) => mask & !(1 << bit),
    }
}

/// "None", "1 app", "12 apps": the Settings row's subtitle, NUL-terminated (n <= MOST)
pub const fn count_text(n: usize) -> [u8; 8] {
    if n == 0 {
        return *b"None\0\0\0\0";
    }
    let mut t = [0; 8];
    let mut at = 0;
    if n >= 10 {
        t[0] = b'0' + (n / 10) as u8;
        at = 1;
    }
    t[at] = b'0' + (n % 10) as u8;
    let word = b" apps";
    let len = if n == 1 { 4 } else { 5 };
    let mut i = 0;
    while i < len {
        t[at + 1 + i] = word[i];
        i += 1;
    }
    t
}

#[cfg(any(target_os = "none", test))]
/// Watch Pro 2 only, as `fs`. A file of four bytes is a stub 43..47 one: stock rows alone; a shorter one (a reset in
/// the write) hides nothing.
pub fn read() -> u64 {
    let mut f: fs::File = [0; 0x2C];
    if fs::open(&mut f, PATH, fs::READ) < 0 {
        return 0;
    }
    let mut raw = [0u8; 8];
    let n = fs::read(&mut f, &mut raw);
    fs::close(&mut f);
    if n >= 4 { mask(raw) } else { 0 }
}

#[cfg(any(target_os = "none", test))]
/// Hides or shows `bit`; no write when it is so already.
pub fn set(bit: u8, hide: bool) {
    let was = read();
    let now = with(was, bit, hide);
    let mut f: fs::File = [0; 0x2C];
    if now != was && fs::open(&mut f, PATH, fs::WRITE | fs::CREATE) >= 0 {
        fs::write(&mut f, &now.to_le_bytes());
        fs::close(&mut f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_never_hides() {
        assert_eq!(mask([0xFF; 8]), 0x00FF_FFFF_00FF_FFFF);
        assert_eq!(mask([0xFF; 8]).count_ones() as usize, MOST);
        let m = with(with(0, 12, true), 3, true);
        assert_eq!(m, 1 << 12 | 1 << 3);
        assert_eq!(mask(m.to_le_bytes()), m);
        assert_eq!(with(m, 12, false), 1 << 3);
        assert_eq!((with(m, SETTINGS, true), with(m, 200, true)), (m, m));
    }

    #[test]
    fn slots_beside_the_stock_rows() {
        let m = with(with(0, 3, true), slot(0), true);
        assert_eq!(m.to_le_bytes(), [8, 0, 0, 0, 1, 0, 0, 0], "stubs 43..47 read the first four bytes");
        assert!(is_hidden(m, slot(0)) && is_hidden(m, 3) && !is_hidden(m, slot(3)) && !is_hidden(m, 0));
        assert!(can_hide(slot(SLOTS_MAX - 1)) && !can_hide(slot(SLOTS_MAX)));
        for special in 0xF0..=0xFF {
            assert!(!can_hide(slot(special)), "{special:#x}");
        }
        assert_eq!(with(m, slot(0), false), 8);
    }

    #[test]
    fn counts() {
        let text = |n| { let t = count_text(n); String::from_utf8(t[..t.iter().position(|&b| b == 0).unwrap()].to_vec()).unwrap() };
        assert_eq!([0, 1, 2, 9, 10, MOST].map(text), ["None", "1 app", "2 apps", "9 apps", "10 apps", "48 apps"]);
    }
}
