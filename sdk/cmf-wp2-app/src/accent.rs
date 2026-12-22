//! The active watch face and its accent color, and the user's watch-wide accent (ACCENT). See `docs/accent-color.md`.
//! Calls run synchronously on the app thread. An older loader returns `UNSUPPORTED`; [`Accent::get`] on a loader
//! with the face op but before the setting returns `UNSUPPORTED` too, and [`accent_or_stock`] falls back for you.
use crate::Api;
use core::sync::atomic::{AtomicBool, Ordering};

pub const UNSUPPORTED: i32 = crate::E_UNSUPPORTED;
pub const RESPONSE: usize = 124;
static BUSY: AtomicBool = AtomicBool::new(false);
static mut REQUEST: [u8; 132] = [0; 132];

/// The color indices of the Watch Pro 2's Activity Mood face: index, name, RGB565 (`wp2_core::accent::PALETTE`).
/// The palette belongs to the face, so another face may show other colors for the same index.
pub const PALETTE: [(u8, &str, u16); 10] = [
    (1, "Red", 0xA141),
    (2, "Blue", 0x2993),
    (3, "Grey", 0x39C7),
    (4, "White", 0xA514),
    (5, "Dark Red", 0x8062),
    (6, "Amber", 0xA3E0),
    (7, "Green", 0x0B87),
    (8, "Steel", 0x1B33),
    (9, "Purple", 0x3952),
    (10, "Pink", 0x9169),
];

/// The Watch 3 Pro's: one firmware table for every stock face with a Colour page (`wp2_core::accent::FACE_WP3`, read
/// from the firmware, not sampled). Orange is the stock accent.
pub const PALETTE_WP3: [(u8, &str, u16); 7] = [
    (1, "Orange", 0xFA23),
    (2, "Grey", 0x5AEC),
    (3, "Red", 0xD0C4),
    (4, "Yellow", 0xFE20),
    (5, "Green", 0x1D8B),
    (6, "Cream", 0xF719),
    (7, "Mint", 0xD73A),
];
/// Bit of [`Face::att`] on the Watch 3 Pro when the face has a Colour page.
pub const ATT_COLOUR: u8 = 0x02;

/// The active face. All zero while the watch has no face list yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// Faces listed.
    pub count: u8,
    /// Position of the active face in the list.
    pub active: u8,
    pub att: u8,
    /// 0 built-in, 1 album, 2 download.
    pub kind: u8,
    /// The accent color index the user picked, 0 when not set.
    pub color: u8,
    pub id: u32,
    /// The watch that answered: 0 Watch Pro 2, 1 Watch 3 Pro.
    pub model: u8,
}

impl Face {
    /// Name and RGB565 of the color index: [`PALETTE`] on the Watch Pro 2, [`PALETTE_WP3`] on a Watch 3 Pro face with
    /// a Colour page (`att & ATT_COLOUR`). `None` on a Watch 3 Pro face without one, or with no color set.
    pub fn color(&self) -> Option<(&'static str, u16)> {
        let palette: &[(u8, &'static str, u16)] = match self.model {
            0 => &PALETTE,
            _ if self.att & ATT_COLOUR != 0 => &PALETTE_WP3,
            _ => return None,
        };
        palette.iter().find(|(i, ..)| *i == self.color).map(|(_, name, rgb)| (*name, *rgb))
    }

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            0 => "Built-in",
            1 => "Album",
            2 => "Download",
            _ => "Unknown",
        }
    }

    // magic u32, count, active, att, kind, color, model, two zeros, id u32
    fn parse(b: &[u8; RESPONSE]) -> Face {
        Face {
            count: b[4],
            active: b[5],
            att: b[6],
            kind: b[7],
            color: b[8],
            model: b[9],
            id: u32::from_le_bytes([b[12], b[13], b[14], b[15]]),
        }
    }
}

/// The ACCENT service.
pub struct Accent<'a>(&'a Api);

impl<'a> Accent<'a> {
    /// Probes the service: `Err(UNSUPPORTED)` on a loader without it.
    pub fn open(api: &'a Api) -> Result<Self, i32> {
        if api.abi_minor < 2 {
            return Err(UNSUPPORTED);
        }
        let a = Self(api);
        a.face().map(|_| a).map_err(|e| if e == -22 { UNSUPPORTED } else { e })
    }

    fn call(&self, op: u8, index: u16) -> Result<[u8; RESPONSE], i32> {
        if BUSY.swap(true, Ordering::Acquire) {
            return Err(-16);
        }
        let p = core::ptr::addr_of_mut!(REQUEST);
        unsafe {
            p.write([0; 132]);
            let b = &mut *p;
            b[..4].copy_from_slice(&[0x1E, 128, 0, 0]);
            b[4] = op;
            b[5..7].copy_from_slice(&index.to_le_bytes());
        }
        let rc = (self.0.lv_submit)(p.cast(), 132);
        let mut out = [0u8; RESPONSE];
        if rc >= 0 {
            unsafe {
                out.copy_from_slice(&(&*p)[8..]);
            }
        }
        BUSY.store(false, Ordering::Release);
        if rc < 0 { Err(rc) } else { Ok(out) }
    }

    /// The active face and its accent color index; `count` is 0 while the face list is not ready.
    pub fn face(&self) -> Result<Face, i32> {
        Ok(Face::parse(&self.call(0, 0)?))
    }

    /// The accent to draw and where it comes from (loader of 2026-12-18). `Err(UNSUPPORTED)` on an older loader.
    pub fn get(&self) -> Result<Setting, i32> {
        Setting::parse(&self.call(OP_GET, 0).map_err(older)?)
    }

    /// Saves the user's choice on the watch: [`FOLLOW_FACE`], 1..=[`COLORS`]`.len()` or [`CUSTOM`] (back to the
    /// saved custom color). Answers the new state. `-22` for an index outside the palette, `-2` for [`CUSTOM`] with
    /// no custom color saved, `-5` when NAND refused the write.
    pub fn set(&self, choice: u8) -> Result<Setting, i32> {
        Setting::parse(&self.call(OP_SET, choice.into()).map_err(older)?)
    }

    /// Saves the user's own color (RGB565, see [`rgb565`]) and chooses it. Answers the new state. `UNSUPPORTED` on a
    /// loader whose setting has the palette only (the first one, 2026-12-18): fall back to [`Accent::set`].
    pub fn set_rgb(&self, rgb: u16) -> Result<Setting, i32> {
        Setting::parse(&self.call(OP_CUSTOM, rgb).map_err(older)?)
    }

    /// Color `index` (1-based) of the loader's palette: name and RGB565, from the loader itself (so a newer loader's
    /// palette shows without an app update). `None` outside it or on an older loader.
    pub fn color(&self, index: u8) -> Option<(heapless_name::Name, u16)> {
        let b = self.call(OP_COLOR, index.into()).ok()?;
        let len = usize::from(b[6]).min(heapless_name::MAX);
        Some((heapless_name::Name::new(&b[8..8 + len]), u16::from_le_bytes([b[4], b[5]])))
    }
}

// a loader that knows op 0 but not ops 1 to 3 answers -22 to them
fn older(e: i32) -> i32 {
    if e == -22 { UNSUPPORTED } else { e }
}

pub const OP_GET: u8 = 1;
pub const OP_SET: u8 = 2;
pub const OP_COLOR: u8 = 3;
pub const OP_CUSTOM: u8 = 4;
/// The choice that follows the watch face (the default).
pub const FOLLOW_FACE: u8 = 0;
/// The choice that draws the user's own color ([`Accent::set_rgb`]).
pub const CUSTOM: u8 = 0x80;
/// The stock accent ([`crate::stock::ACCENT`]), what [`accent_or_stock`] answers without the setting.
pub const STOCK: u16 = 0xFA23;

/// The user's palette, as the loader of 2026-12-18 has it (`wp2_core::accent::COLORS`): name, RGB565. Each reads at
/// least 6:1 on black. [`Accent::color`] asks the loader instead.
pub const COLORS: [(&str, u16); 8] = [
    ("Orange", 0xFA23),
    ("Red", 0xFA6D),
    ("Amber", 0xFD80),
    ("Green", 0x3EB1),
    ("Teal", 0x267C),
    ("Blue", 0x6D1F),
    ("Violet", 0xBC9F),
    ("Pink", 0xFBFA),
];

/// Where [`Setting::rgb`] comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// The user picked it (Accent app, or the phone).
    User,
    /// The user follows the face, and the face's color is known.
    Face,
    /// The user follows the face, whose color nobody has sampled (or none is set): the stock accent.
    #[default]
    Stock,
}

/// The effective accent (ops 1 and 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Setting {
    /// [`FOLLOW_FACE`], the 1-based index into the palette, or [`CUSTOM`].
    pub choice: u8,
    pub source: Source,
    /// RGB565 to draw.
    pub rgb: u16,
    /// Colors in the loader's palette.
    pub count: u8,
    /// 0 Watch Pro 2, 1 Watch 3 Pro.
    pub model: u8,
    /// The face's color index, and its RGB565 (0 when unknown): what Follow face shows.
    pub face_color: u8,
    pub face_rgb: u16,
    /// The user's own color, when one is saved (it stays while another choice is active). Always `None` on the
    /// first loader with the setting.
    pub custom: Option<u16>,
}

impl Setting {
    // magic u32, choice, source, rgb u16, count, model, face rgb u16, face color, custom flag, custom rgb u16
    fn parse(b: &[u8; RESPONSE]) -> Result<Setting, i32> {
        if b[..4] != [0x8D, 0xB5, 0xAF, 0x3D] {
            return Err(UNSUPPORTED);
        }
        let source = match b[5] {
            1 => Source::User,
            2 => Source::Face,
            _ => Source::Stock,
        };
        Ok(Setting {
            choice: b[4],
            source,
            rgb: u16::from_le_bytes([b[6], b[7]]),
            count: b[8],
            model: b[9],
            face_rgb: u16::from_le_bytes([b[10], b[11]]),
            face_color: b[12],
            custom: (b[13] == 1).then(|| u16::from_le_bytes([b[14], b[15]])),
        })
    }

    /// The color's name in [`COLORS`], `None` when following the face or on [`CUSTOM`].
    pub fn name(&self) -> Option<&'static str> {
        COLORS.get(usize::from(self.choice).checked_sub(1)?).map(|c| c.0)
    }
}

/// RGB565 of a 24-bit color (`0xRRGGBB`): the top 5, 6 and 5 bits, as the palette's values were made.
pub const fn rgb565(rgb: u32) -> u16 {
    ((rgb >> 8 & 0xF800) | (rgb >> 5 & 0x07E0) | (rgb >> 3 & 0x001F)) as u16
}

/// A hex color as a phone or a person writes it: `#22CFE0`, `22cfe0`, `#2CE` (three digits double up). `None` for
/// anything else.
pub fn parse_hex(text: &str) -> Option<u32> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    if !t.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(t, 16).ok()?;
    match t.len() {
        6 => Some(v),
        3 => Some((v >> 8 & 0xF) * 0x110000 | (v >> 4 & 0xF) * 0x1100 | (v & 0xF) * 0x11),
        _ => None,
    }
}

/// `0xRRGGBB` of an RGB565 color (each channel scaled back to 0..=255), for showing it as hex.
pub const fn rgb888(c: u16) -> u32 {
    let (r, g, b) = ((c >> 11) as u32, (c >> 5 & 63) as u32, (c & 31) as u32);
    ((r * 255 + 15) / 31) << 16 | ((g * 255 + 31) / 63) << 8 | (b * 255 + 15) / 31
}

/// The accent to draw, as an LVGL color (`i32`, RGB565): the user's setting, else the face's color when known, else
/// [`crate::stock::ACCENT`]. Works on every loader: an older one, or an error, gives the stock accent. Call it once
/// per screen or on `RESUME`.
pub fn accent_or_stock(api: &Api) -> i32 {
    Accent::open(api).and_then(|a| a.get()).map_or(crate::stock::ACCENT, |s| i32::from(s.rgb))
}

/// Text color on an accent fill: black or white, whichever contrasts more with it (WCAG relative luminance). Every
/// color of [`COLORS`] takes black.
pub fn on_accent(rgb: u16) -> i32 {
    // sRGB to linear for a 6-bit channel, times 65535 (a 5-bit channel v reads as (v << 1) | (v >> 4))
    const LIN: [u32; 64] = [
        0, 81, 161, 244, 345, 466, 609, 776,
        965, 1180, 1420, 1687, 1980, 2301, 2651, 3030,
        3439, 3879, 4349, 4851, 5386, 5953, 6554, 7189,
        7858, 8562, 9302, 10078, 10890, 11739, 12626, 13551,
        14513, 15515, 16556, 17636, 18757, 19918, 21120, 22363,
        23648, 24974, 26344, 27756, 29211, 30710, 32253, 33840,
        35471, 37148, 38870, 40638, 42452, 44312, 46219, 48173,
        50174, 52223, 54320, 56465, 58659, 60901, 63193, 65535,
    ];
    let five = |v: u16| LIN[usize::from(v << 1 | v >> 4)];
    // luminance times 65535 * 10000
    let l = 2126 * five(rgb >> 11) + 7152 * LIN[usize::from(rgb >> 5 & 63)] + 722 * five(rgb & 31);
    // black wins when (l + 0.05) / 0.05 > 1.05 / (l + 0.05), that is l > 0.17913
    if u64::from(l) * 100_000 > 17_913 * 65_535 * 10_000 { crate::stock::BLACK } else { crate::stock::WHITE }
}

/// A color name from the loader, at most [`heapless_name::MAX`] ASCII bytes, without an allocator.
pub mod heapless_name {
    pub const MAX: usize = 16;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Name {
        buf: [u8; MAX],
        len: u8,
    }
    impl Name {
        pub fn new(b: &[u8]) -> Name {
            let mut buf = [0; MAX];
            let len = b.len().min(MAX);
            buf[..len].copy_from_slice(&b[..len]);
            Name { buf, len: len as u8 }
        }
        pub fn as_str(&self) -> &str {
            core::str::from_utf8(&self.buf[..usize::from(self.len)]).unwrap_or("")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the bytes the loader writes (wp2_core::accent::Face::response): face 1 of 6, built-in 0x112, color 3
    #[test]
    fn reads_the_loaders_response() {
        let mut b = [0u8; RESPONSE];
        b[..16].copy_from_slice(&[0x8D, 0xB5, 0xAF, 0x3D, 6, 1, 6, 0, 3, 0, 0, 0, 0x12, 0x01, 0, 0]);
        let f = Face::parse(&b);
        assert_eq!(f, Face { count: 6, active: 1, att: 6, kind: 0, color: 3, id: 0x112, model: 0 });
        assert_eq!(f.color(), Some(("Grey", 0x39C7)));
        assert_eq!(f.kind_name(), "Built-in");
        b[9] = 1;
        assert_eq!(Face::parse(&b).color(), Some(("Red", 0xD0C4)));
        b[12] = 0x14; // another face of the Watch 3 Pro with a Colour page: the same table
        assert_eq!(Face::parse(&b).color(), Some(("Red", 0xD0C4)));
        b[6] = 0x08; // one without
        assert_eq!(Face::parse(&b).color(), None);
        assert_eq!(Face::parse(&[0; RESPONSE]), Face::default());
        assert_eq!(Face::default().color(), None);
    }

    // the bytes the loader writes for ops 1 and 2 (wp2_core::accent::Effective::response)
    #[test]
    fn reads_the_setting() {
        let mut b = [0u8; RESPONSE];
        b[..13].copy_from_slice(&[0x8D, 0xB5, 0xAF, 0x3D, 6, 1, 0x1F, 0x6D, 8, 1, 0, 0, 0]);
        let s = Setting::parse(&b).unwrap();
        assert_eq!((s.choice, s.source, s.rgb, s.count, s.model, s.face_rgb, s.face_color), (6, Source::User, 0x6D1F, 8, 1, 0, 0));
        assert_eq!(s.name(), Some("Blue"));
        b[4] = 0;
        b[5] = 2;
        b[6..8].copy_from_slice(&0xFA23u16.to_le_bytes());
        b[10..13].copy_from_slice(&[0x23, 0xFA, 1]);
        let s = Setting::parse(&b).unwrap();
        assert_eq!((s.source, s.rgb, s.face_rgb, s.face_color, s.name()), (Source::Face, 0xFA23, 0xFA23, 1, None));
        b[5] = 3;
        assert_eq!(Setting::parse(&b).unwrap().source, Source::Stock);
        assert_eq!(Setting::parse(&[0; RESPONSE]), Err(UNSUPPORTED));
    }

    #[test]
    fn text_on_an_accent() {
        for (name, rgb) in COLORS {
            assert_eq!(on_accent(rgb), crate::stock::BLACK, "{name}");
        }
        assert_eq!(on_accent(0x0000), crate::stock::WHITE);
        assert_eq!(on_accent(0xFFFF), crate::stock::BLACK);
        // the Watch Pro 2 face's Blue (#424DF9) and Purple take white
        assert_eq!(on_accent(0x427F), crate::stock::WHITE);
        assert_eq!(on_accent(0x5A1D), crate::stock::WHITE);
    }

    #[test]
    fn hex_colors() {
        assert_eq!(parse_hex("#22CFE0"), Some(0x22CFE0));
        assert_eq!(parse_hex(" 22cfe0 "), Some(0x22CFE0));
        assert_eq!(parse_hex("0x22CFE0"), Some(0x22CFE0));
        assert_eq!(parse_hex("#2CE"), Some(0x22CCEE));
        for bad in ["", "#", "#12345", "#1234567", "#GG0000", "+12345", "teal"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
        // the palette's hex values land on its RGB565
        assert_eq!(rgb565(0x22CFE0), 0x267C);
        assert_eq!(rgb565(0xFF4419), 0xFA23);
        assert_eq!(rgb565(0xFFFFFF), 0xFFFF);
        assert_eq!(rgb565(0), 0);
        assert_eq!(rgb888(0xFFFF), 0xFFFFFF);
        for (_, c) in COLORS {
            assert_eq!(rgb565(rgb888(c)), c);
        }
    }

    #[test]
    fn reads_a_custom_color() {
        let mut b = [0u8; RESPONSE];
        b[..16].copy_from_slice(&[0x8D, 0xB5, 0xAF, 0x3D, CUSTOM, 1, 0x10, 0x80, 8, 0, 0, 0, 0, 1, 0x10, 0x80]);
        let s = Setting::parse(&b).unwrap();
        assert_eq!((s.choice, s.rgb, s.custom, s.name()), (CUSTOM, 0x8010, Some(0x8010), None));
        b[13] = 0;
        assert_eq!(Setting::parse(&b).unwrap().custom, None);
    }

    #[test]
    fn names_fit() {
        let n = heapless_name::Name::new(b"Violet");
        assert_eq!(n.as_str(), "Violet");
        assert_eq!(heapless_name::Name::new(&[b'a'; 40]).as_str().len(), heapless_name::MAX);
    }
}
