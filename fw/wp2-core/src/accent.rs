//! The stock watch-face configuration: the active face and its accent color. See `docs/abi-1.4.md`,
//! "Accent color". The color is a per-face index, not an RGB value: the face's own palette maps it
//! (the face editor swipes through it), so the app shows the index and names the known stock ones.

/// WfmPara, the face list in RAM (docs/recon.md, "Watch face boot guard").
pub const PARA_SIZE: usize = 0x80;
pub const MAGIC: u32 = 0x3DAF_B58D;
/// Style entries after the 12-byte header: 16 bytes each (u32 id, then the per-style bytes).
pub const ENTRIES: usize = 0xC;
pub const ENTRY: usize = 16;
/// The active style's entry field holding its accent color index (entry +7).
pub const COLOR: usize = 7;

/// The fields of the face list this service reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// Faces listed (byte 4).
    pub count: u8,
    /// Active entry (byte 5).
    pub active: u8,
    /// Active entry's attributes (byte 6).
    pub att: u8,
    /// Active entry's kind (byte 7; 0 built-in, 1 photo, 2 download).
    pub kind: u8,
    /// Active face id (u32 at 8).
    pub id: u32,
    /// The active style's accent color index (entry 0, +7).
    pub color: u8,
}

/// The face editor's colors (WP2 1.0.0.73, Activity Mood), as the emulator renders them: index -> name, RGB565.
/// Sampled from the panel after setting each index; the emulator dims every color, so a shade may read darker
/// than on the watch. 0 is not offered, 1..=10 are (the editor says "Already the last colour" at 10).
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

/// Name of an accent color index, if the palette has it.
pub fn color_name(index: u8) -> Option<&'static str> {
    PALETTE.iter().find(|(i, ..)| *i == index).map(|(_, n, _)| *n)
}

/// RGB565 of an accent color index, if the palette has it.
pub fn color_rgb(index: u8) -> Option<u16> {
    PALETTE.iter().find(|(i, ..)| *i == index).map(|(.., c)| *c)
}

impl Face {
    /// The header of a WfmPara dump: `None` without the magic or with an impossible size.
    pub fn parse(raw: &[u8]) -> Option<Face> {
        if raw.len() < PARA_SIZE || u32::from_le_bytes(raw[..4].try_into().unwrap()) != MAGIC {
            return None;
        }
        let count = raw[4] as usize;
        let active = raw[5];
        // the active entry's accent index: entries are 16 B from 0xC, color at +7
        let color_at = ENTRIES + usize::from(active) * ENTRY + COLOR;
        let color = if usize::from(active) < count && color_at < raw.len() { raw[color_at] } else { 0 };
        Some(Face {
            count: raw[4],
            active,
            att: raw[6],
            kind: raw[7],
            id: u32::from_le_bytes(raw[8..12].try_into().unwrap()),
            color,
        })
    }

    /// Fills the response: magic u32, count, active, att, kind, color, 0, id u32, then zeros.
    pub fn response(&self, out: &mut [u8]) {
        out.fill(0);
        out[..4].copy_from_slice(&MAGIC.to_le_bytes());
        (out[4], out[5], out[6], out[7], out[8]) = (self.count, self.active, self.att, self.kind, self.color);
        out[12..16].copy_from_slice(&self.id.to_le_bytes());
    }
}

/// ACCENT record (`lv_submit` op 0x1E), alone in a batch, the same shape as the STORAGE one: `[0x1E, 128, 0, 0]`,
/// then 128 bytes: operation, index `u16`, zero, then 124 bytes of response space the loader fills.
/// (0x1D is the memory arena's; the first free opcode after it is 0x1E.)
pub const OP: u8 = 0x1E;
pub const RECORD: usize = 132;
pub const RESPONSE: usize = 124;

/// Response byte with the watch that answers: 0 Watch Pro 2, 1 Watch 3 Pro (the color indices differ).
pub const MODEL: usize = 9;

/// Operation 0: the active face and its accent color index.
pub const OP_FACE: u8 = 0;

/// The request in `buf`: `(operation, index)`, or `None` if it is not a well-formed ACCENT record.
pub fn request(buf: &[u8]) -> Option<(u8, u16)> {
    match buf {
        [OP, 128, 0, 0, op, i0, i1, 0, rest @ ..] if buf.len() == RECORD && rest.len() == RESPONSE => {
            Some((*op, u16::from_le_bytes([*i0, *i1])))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The user's accent (loader of 2026-12-18): a watch-wide setting on NAND, "follow the face" (0, the default) or a
// color of [`COLORS`]. Ops 1 to 3 of the same record; op 0 above keeps its meaning. docs/accent-color.md, "Setting".

/// Op 1: the effective accent, see [`Effective::response`].
pub const OP_GET: u8 = 1;
/// Op 2: set the choice (`index` 0 = follow the face, 1..=[`COUNT`] a color), saved to NAND; answers as op 1.
pub const OP_SET: u8 = 2;
/// Op 3: color `index` (1..=[`COUNT`]) of the palette: RGB565 and its name, see [`color_response`].
pub const OP_COLOR: u8 = 3;
/// Op 4: the user's own color, `index` = RGB565 (from a hex value on the phone), saved and chosen; answers as op 1.
pub const OP_CUSTOM: u8 = 4;

/// The choice that draws the user's own color (op 4). `OP_SET` with it goes back to the saved one.
pub const CUSTOM: u8 = 0x80;

/// The choice that follows the face (the default, and the behavior before the setting).
pub const FOLLOW_FACE: u8 = 0;

/// The stock accent, read off the stock Settings title (fw/wp2-loader/src/menu.rs); what an app draws when no
/// color is known.
pub const STOCK: u16 = 0xFA23;

/// The user's palette: name, RGB565. Every color reads at least 6:1 on black, as the stock accent does (6.1:1), so
/// a title in any of them reads as well as the stock one; no two are closer than 29 (CIE76) after RGB565. Orange is
/// the stock accent itself. docs/accent-color.md, "The palette", has the numbers and the reasons.
pub const COLORS: [(&str, u16); 8] = [
    ("Orange", 0xFA23), // #FF4419  6.1:1
    ("Red", 0xFA6D),    // #FF4F6A  6.5:1
    ("Amber", 0xFD80),  // #FFB000 11.6:1
    ("Green", 0x3EB1),  // #3DD68C 11.2:1
    ("Teal", 0x267C),   // #22CFE0 11.1:1
    ("Blue", 0x6D1F),   // #6AA2FF  8.2:1
    ("Violet", 0xBC9F), // #B892FF  8.7:1
    ("Pink", 0xFBFA),   // #FF7FD0  9.2:1
];
pub const COUNT: u8 = COLORS.len() as u8;

/// The Watch Pro 2's face colors as the panel shows them: [`PALETTE`] with the emulator's dimming undone (its white
/// reads 160 of 255, so every channel times 255/160, capped). Index 1..=10 at `i - 1`.
pub const FACE_WP2: [u16; 10] = [0xFA01, 0x427F, 0x5ACB, 0xFFFF, 0xD083, 0xFE40, 0x0DAB, 0x251F, 0x5A1D, 0xEA2E];
/// The Watch 3 Pro's Duskscape face (id [`DUSKSCAPE`]), sampled from its editor's color dots (docs/accent-color.md).
pub const FACE_WP3: [u16; 7] = [0xF202, 0x52CB, 0xC8A3, 0xF5E0, 0x154A, 0xEED8, 0xCEF9];
pub const DUSKSCAPE: u32 = 0x112;

/// Where the source of the effective accent is the user's setting, the face's color, or the stock accent (the
/// face's color is not known: a face nobody sampled, or none set).
pub const SOURCE_USER: u8 = 1;
pub const SOURCE_FACE: u8 = 2;
pub const SOURCE_STOCK: u8 = 3;

/// RGB565 of the face's color, when its palette is known: every Watch Pro 2 face (the SDK reads them all with
/// [`PALETTE`]), the Watch 3 Pro's Duskscape. `model` 0 Watch Pro 2, 1 Watch 3 Pro.
pub fn face_rgb(model: u8, face: &Face) -> Option<u16> {
    let palette: &[u16] = match (model, face.id) {
        (0, _) => &FACE_WP2,
        (1, DUSKSCAPE) => &FACE_WP3,
        _ => return None,
    };
    palette.get(usize::from(face.color).checked_sub(1)?).copied()
}

/// The setting file, `/NAND:/wp2apps/accent.cfg`. Version 2, 10 bytes: `"WPAC"`, 2, the choice, its complement,
/// 1 when a custom color is saved (else 0), the custom RGB565 (LE). Version 1 (the first loader with the setting)
/// is the first 8 bytes with version 1 and a 0 in place of the flag; it still reads.
pub const SETTING_PATH: &[u8] = b"/NAND:/wp2apps/accent.cfg\0";
pub const SETTING_NEW: &[u8] = b"/NAND:/wp2apps/accent.new\0";
pub const SETTING_BYTES: usize = 10;

/// What the file holds: the choice, and the user's own color when one was ever set (it stays when they pick
/// another, so the Custom stop keeps it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub choice: u8,
    pub custom: Option<u16>,
}

fn choice_ok(c: u8) -> bool {
    c <= COUNT || c == CUSTOM
}

pub fn encode_setting(s: Saved) -> [u8; SETTING_BYTES] {
    let rgb = s.custom.unwrap_or(0).to_le_bytes();
    [b'W', b'P', b'A', b'C', 2, s.choice, !s.choice, s.custom.is_some() as u8, rgb[0], rgb[1]]
}

/// The setting in a file; the default (follow the face, nothing custom) for a missing, short, foreign or
/// out-of-range one. Custom without a saved color reads as follow the face.
pub fn decode_setting(raw: &[u8]) -> Saved {
    let s = match *raw {
        [b'W', b'P', b'A', b'C', 1, c, n, 0] if n == !c && c <= COUNT => Saved { choice: c, custom: None },
        [b'W', b'P', b'A', b'C', 2, c, n, f, lo, hi] if n == !c && choice_ok(c) && f <= 1 => {
            Saved { choice: c, custom: (f == 1).then(|| u16::from_le_bytes([lo, hi])) }
        }
        _ => return Saved::default(),
    };
    if s.choice == CUSTOM && s.custom.is_none() { Saved { choice: FOLLOW_FACE, ..s } } else { s }
}

/// The accent an app should draw, and where it comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effective {
    /// The user's choice: [`FOLLOW_FACE`], 1..=[`COUNT`] or [`CUSTOM`].
    pub choice: u8,
    /// [`SOURCE_USER`], [`SOURCE_FACE`] or [`SOURCE_STOCK`].
    pub source: u8,
    /// RGB565 to draw.
    pub rgb: u16,
    /// The face's color index (op 0's), 0 when not set or the face list is not ready.
    pub face_color: u8,
    /// The face color's RGB565, 0 when unknown.
    pub face_rgb: u16,
    /// 0 Watch Pro 2, 1 Watch 3 Pro.
    pub model: u8,
    /// The user's own color, when one is saved.
    pub custom: Option<u16>,
}

impl Effective {
    /// The user's choice wins; following the face, its color if known, else the stock accent.
    pub fn new(saved: Saved, model: u8, face: Option<&Face>) -> Effective {
        let custom = saved.custom;
        let choice = match (saved.choice, custom) {
            (CUSTOM, Some(_)) => CUSTOM,
            (c, _) if c <= COUNT => c,
            _ => FOLLOW_FACE,
        };
        let face_color = face.map_or(0, |f| f.color);
        let known = face.and_then(|f| face_rgb(model, f));
        let (source, rgb) = match (choice, known) {
            (FOLLOW_FACE, Some(c)) => (SOURCE_FACE, c),
            (FOLLOW_FACE, None) => (SOURCE_STOCK, STOCK),
            (CUSTOM, _) => (SOURCE_USER, custom.unwrap_or(STOCK)),
            (c, _) => (SOURCE_USER, COLORS[usize::from(c) - 1].1),
        };
        Effective { choice, source, rgb, face_color, face_rgb: known.unwrap_or(0), model, custom }
    }

    /// Ops 1, 2 and 4: magic u32, choice, source, rgb u16, count, model, face rgb u16, face color, 1 when a custom
    /// color is saved, custom rgb u16, then zeros.
    pub fn response(&self, out: &mut [u8]) {
        out.fill(0);
        out[..4].copy_from_slice(&MAGIC.to_le_bytes());
        (out[4], out[5]) = (self.choice, self.source);
        out[6..8].copy_from_slice(&self.rgb.to_le_bytes());
        (out[8], out[9]) = (COUNT, self.model);
        out[10..12].copy_from_slice(&self.face_rgb.to_le_bytes());
        out[12] = self.face_color;
        out[13] = self.custom.is_some() as u8;
        out[14..16].copy_from_slice(&self.custom.unwrap_or(0).to_le_bytes());
    }
}

/// Op 3: magic u32, rgb u16, name length, 0, name (ASCII), then zeros. `false` for an index outside 1..=COUNT.
pub fn color_response(index: u16, out: &mut [u8]) -> bool {
    let Some(&(name, rgb)) = usize::from(index).checked_sub(1).and_then(|i| COLORS.get(i)) else { return false };
    out.fill(0);
    out[..4].copy_from_slice(&MAGIC.to_le_bytes());
    out[4..6].copy_from_slice(&rgb.to_le_bytes());
    out[6] = name.len() as u8;
    out[8..8 + name.len()].copy_from_slice(name.as_bytes());
    true
}

/// Whether `(op, index)` is a request this service answers (the loader and lvcmd's dry run share it).
pub fn valid(op: u8, index: u16) -> bool {
    match op {
        OP_FACE | OP_GET => index == 0,
        OP_SET => index <= u16::from(COUNT) || index == u16::from(CUSTOM),
        OP_COLOR => (1..=u16::from(COUNT)).contains(&index),
        OP_CUSTOM => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para() -> Vec<u8> {
        let mut p = vec![0u8; PARA_SIZE];
        p[..4].copy_from_slice(&MAGIC.to_le_bytes());
        p[4] = 6;
        p[5] = 0;
        p[6] = 6;
        p[7] = 0;
        p[8..12].copy_from_slice(&0x111u32.to_le_bytes());
        p[ENTRIES..ENTRIES + 4].copy_from_slice(&0x111u32.to_le_bytes());
        p[ENTRIES + COLOR] = 1;
        p
    }

    #[test]
    fn parses_the_face_list() {
        let f = Face::parse(&para()).unwrap();
        assert_eq!((f.count, f.active, f.att, f.kind, f.id, f.color), (6, 0, 6, 0, 0x111, 1));
        assert_eq!(color_name(f.color), Some("Red"));
    }

    #[test]
    fn color_comes_from_the_active_entry() {
        let mut p = para();
        // entry 2 (not the active one) has a different color; entry 0's must win
        p[5] = 2;
        p[ENTRIES + 2 * ENTRY + COLOR] = 7;
        let f = Face::parse(&p).unwrap();
        assert_eq!(f.color, 7);
        // an out-of-range active index reads no color
        p[5] = 99;
        assert_eq!(Face::parse(&p).unwrap().color, 0);
    }

    #[test]
    fn palette_covers_the_editor() {
        // the editor offers 1..=10, each with a name and a color
        for i in 1..=10 {
            assert!(color_name(i).is_some(), "index {i}");
            assert!(color_rgb(i).is_some(), "index {i}");
        }
        assert_eq!(color_name(0), None);
        assert_eq!(color_rgb(11), None);
        assert_eq!(PALETTE.len(), 10);
    }

    #[test]
    fn refuses_a_short_or_wrong_dump() {
        let p = para();
        assert_eq!(Face::parse(&p[..PARA_SIZE - 1]), None);
        let mut bad = p;
        bad[0] ^= 0xFF;
        assert_eq!(Face::parse(&bad), None);
    }

    #[test]
    fn response_round_trips() {
        let f = Face::parse(&para()).unwrap();
        let mut out = [0xFFu8; RESPONSE];
        f.response(&mut out);
        assert_eq!(u32::from_le_bytes(out[..4].try_into().unwrap()), MAGIC);
        assert_eq!((out[4], out[5], out[6], out[7], out[8]), (6, 0, 6, 0, 1));
        assert_eq!(u32::from_le_bytes(out[12..16].try_into().unwrap()), 0x111);
        assert!(out[16..].iter().all(|&b| b == 0));
    }

    #[test]
    fn request_shape() {
        let mut r = [0u8; RECORD];
        r[..4].copy_from_slice(&[OP, 128, 0, 0]);
        r[4] = OP_FACE;
        assert_eq!(request(&r), Some((OP_FACE, 0)));
        assert_eq!(request(&r[..RECORD - 1]), None);
        r[7] = 1;
        assert_eq!(request(&r), None);
    }

    // --- the user's setting

    fn lin(c: u16, bits: u32) -> f64 {
        let v = f64::from(c) / f64::from((1u32 << bits) - 1);
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }

    fn contrast_on_black(rgb: u16) -> f64 {
        let l = 0.2126 * lin(rgb >> 11, 5) + 0.7152 * lin(rgb >> 5 & 63, 6) + 0.0722 * lin(rgb & 31, 5);
        (l + 0.05) / 0.05
    }

    #[test]
    fn palette_reads_on_black_like_the_stock_accent() {
        let stock = contrast_on_black(STOCK);
        assert!(stock > 6.0, "{stock}");
        for (name, rgb) in COLORS {
            assert!(contrast_on_black(rgb) >= 6.0, "{name} {:.2}", contrast_on_black(rgb));
        }
        assert_eq!(COLORS[0].1, STOCK);
        let mut names: Vec<_> = COLORS.iter().map(|c| c.0).collect();
        names.dedup();
        assert_eq!(names.len(), COLORS.len());
    }

    #[test]
    fn setting_round_trips_and_refuses_junk() {
        let none = Saved::default();
        for c in 0..=COUNT {
            for custom in [None, Some(0x1234)] {
                let s = Saved { choice: c, custom };
                assert_eq!(decode_setting(&encode_setting(s)), s);
            }
        }
        let own = Saved { choice: CUSTOM, custom: Some(0x8010) };
        assert_eq!(decode_setting(&encode_setting(own)), own);
        // custom chosen but no color: follow the face
        assert_eq!(decode_setting(&encode_setting(Saved { choice: CUSTOM, custom: None })), none);
        assert_eq!(decode_setting(&encode_setting(Saved { choice: COUNT + 1, custom: None })), none);
        let mut b = encode_setting(Saved { choice: 3, custom: None });
        b[6] ^= 1;
        assert_eq!(decode_setting(&b), none);
        b = encode_setting(Saved { choice: 3, custom: Some(1) });
        b[7] = 2;
        assert_eq!(decode_setting(&b), none);
        assert_eq!(decode_setting(&encode_setting(Saved { choice: 3, custom: None })[..9]), none);
        assert_eq!(decode_setting(&[]), none);
        // the first loader's file (version 1, 8 bytes) still reads
        assert_eq!(decode_setting(&[b'W', b'P', b'A', b'C', 1, 5, !5, 0]), Saved { choice: 5, custom: None });
        assert_eq!(decode_setting(&[b'W', b'P', b'A', b'C', 1, CUSTOM, !CUSTOM, 0]), none);
    }

    fn saved(choice: u8) -> Saved {
        Saved { choice, custom: None }
    }

    #[test]
    fn custom_color() {
        let own = Saved { choice: CUSTOM, custom: Some(0x8010) };
        let e = Effective::new(own, 0, None);
        assert_eq!((e.choice, e.source, e.rgb, e.custom), (CUSTOM, SOURCE_USER, 0x8010, Some(0x8010)));
        let mut out = [0xFFu8; RESPONSE];
        e.response(&mut out);
        assert_eq!((out[4], out[13], u16::from_le_bytes([out[14], out[15]])), (CUSTOM, 1, 0x8010));
        assert_eq!(u16::from_le_bytes([out[6], out[7]]), 0x8010);
        // a palette color keeps the custom one saved
        let e = Effective::new(Saved { choice: 2, ..own }, 0, None);
        assert_eq!((e.rgb, e.custom), (COLORS[1].1, Some(0x8010)));
        // Custom without a color falls back to following the face
        assert_eq!(Effective::new(Saved { choice: CUSTOM, custom: None }, 0, None).choice, FOLLOW_FACE);
    }

    #[test]
    fn effective_prefers_the_user_then_the_face_then_stock() {
        let f = Face::parse(&para()).unwrap(); // color 1, id 0x111
        let e = Effective::new(saved(FOLLOW_FACE), 0, Some(&f));
        assert_eq!((e.source, e.rgb, e.face_color, e.face_rgb), (SOURCE_FACE, FACE_WP2[0], 1, FACE_WP2[0]));
        let e = Effective::new(saved(5), 0, Some(&f));
        assert_eq!((e.choice, e.source, e.rgb, e.face_rgb), (5, SOURCE_USER, COLORS[4].1, FACE_WP2[0]));
        // a Watch 3 Pro face nobody sampled: stock
        let e = Effective::new(saved(FOLLOW_FACE), 1, Some(&f));
        assert_eq!((e.source, e.rgb, e.face_rgb), (SOURCE_STOCK, STOCK, 0));
        let mut dusk = f;
        dusk.id = DUSKSCAPE;
        dusk.color = 4;
        assert_eq!(Effective::new(saved(FOLLOW_FACE), 1, Some(&dusk)).rgb, FACE_WP3[3]);
        // no face list yet, color 0, or an index past the palette
        assert_eq!(Effective::new(saved(FOLLOW_FACE), 0, None).source, SOURCE_STOCK);
        dusk.color = 0;
        assert_eq!(Effective::new(saved(FOLLOW_FACE), 1, Some(&dusk)).source, SOURCE_STOCK);
        dusk.color = 8;
        assert_eq!(Effective::new(saved(FOLLOW_FACE), 1, Some(&dusk)).source, SOURCE_STOCK);
        assert_eq!(Effective::new(saved(COUNT + 1), 0, None).choice, FOLLOW_FACE);
    }

    #[test]
    fn get_and_color_responses() {
        let e = Effective::new(saved(6), 1, None);
        let mut out = [0xFFu8; RESPONSE];
        e.response(&mut out);
        assert_eq!(u32::from_le_bytes(out[..4].try_into().unwrap()), MAGIC);
        assert_eq!((out[4], out[5], u16::from_le_bytes([out[6], out[7]]), out[8], out[9]), (6, SOURCE_USER, 0x6D1F, COUNT, 1));
        assert!(out[10..].iter().all(|&b| b == 0));
        assert!(color_response(2, &mut out));
        assert_eq!((u16::from_le_bytes([out[4], out[5]]), out[6]), (0xFA6D, 3));
        assert_eq!(&out[8..11], b"Red");
        assert!(out[11..].iter().all(|&b| b == 0));
        assert!(!color_response(0, &mut out) && !color_response(u16::from(COUNT) + 1, &mut out));
    }

    #[test]
    fn the_sdk_has_the_same_palette() {
        let sdk = include_str!("../../../sdk/cmf-wp2-app/src/accent.rs");
        for (name, rgb) in COLORS {
            assert!(sdk.contains(&format!("(\"{name}\", 0x{rgb:04X})")), "{name}");
        }
        assert!(sdk.contains(&format!("STOCK: u16 = 0x{STOCK:04X}")));
    }

    #[test]
    fn valid_ops() {
        assert!(valid(OP_FACE, 0) && valid(OP_GET, 0) && valid(OP_SET, 0) && valid(OP_SET, 8) && valid(OP_COLOR, 1));
        assert!(!valid(OP_FACE, 1) && !valid(OP_GET, 1) && !valid(OP_SET, 9) && !valid(OP_COLOR, 0) && !valid(OP_COLOR, 9));
        assert!(valid(OP_SET, u16::from(CUSTOM)) && !valid(OP_SET, u16::from(CUSTOM) + 1));
        assert!(valid(OP_CUSTOM, 0) && valid(OP_CUSTOM, 0xFFFF));
        assert!(!valid(5, 0));
    }
}
