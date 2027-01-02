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

/// The Watch Pro 2's face colors, the stock's one table for every face and the editor's dots (0x101FF59C, read by
/// 0x100DAC8C). Index 1..=10 at `i - 1`.
pub const FACE_WP2: [u16; 10] = [0xFA23, 0x429E, 0x5AEC, 0xFFFF, 0xD0C4, 0xFE20, 0x1D8B, 0x351E, 0x621C, 0xEA4F];
/// The Watch 3 Pro's, the stock's one table too (0x10235316, read by 0x100D2C74; found by rolontloss, PR #105). Only
/// the faces with a Colour page ([`ATT_COLOUR`]) have a color.
pub const FACE_WP3: [u16; 7] = [0xFA23, 0x5AEC, 0xD0C4, 0xFE20, 0x1D8B, 0xF719, 0xD73A];
/// Their names, as the SDK's `PALETTE_WP3` has them (the stock shows none).
pub const FACE_WP3_NAMES: [&str; 7] = ["Orange", "Grey", "Red", "Yellow", "Green", "Cream", "Mint"];
/// Bit of a Watch 3 Pro face list entry's attributes when the face has a Colour page.
pub const ATT_COLOUR: u8 = 0x02;

/// Where the source of the effective accent is the user's setting, the face's color, or the stock accent (the
/// face's color is not known: a face nobody sampled, or none set).
pub const SOURCE_USER: u8 = 1;
pub const SOURCE_FACE: u8 = 2;
pub const SOURCE_STOCK: u8 = 3;

/// RGB565 of the face's color, when its palette is known: every Watch Pro 2 face (the SDK reads them all with
/// [`PALETTE`]), the Watch 3 Pro's with a Colour page. `model` 0 Watch Pro 2, 1 Watch 3 Pro.
pub fn face_rgb(model: u8, face: &Face) -> Option<u16> {
    let palette: &[u16] = match model {
        0 => &FACE_WP2,
        1 if face.att & ATT_COLOUR != 0 => &FACE_WP3,
        _ => return None,
    };
    palette.get(usize::from(face.color).checked_sub(1)?).copied()
}

/// CIELAB (D65) of an RGB565 color, as the panel shows it (each channel widened to 8 bits).
pub fn lab(c: u16) -> [f32; 3] {
    fn lin(v: u32, max: u32) -> f32 {
        let x = (v * 255 / max) as f32 / 255.0;
        if x <= 0.04045 { x / 12.92 } else { pow24((x + 0.055) / 1.055) }
    }
    // x^2.4 without libm: x^2 * x^0.4, x^0.4 = cbrt(x^1.2) = cbrt(x * x^0.2), x^0.2 by Newton on y^5 = x
    fn root(x: f32, n: i32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        let mut y = if x < 1.0 { 0.5 + x / 2.0 } else { x };
        for _ in 0..30 {
            let mut p = 1.0;
            for _ in 0..n - 1 {
                p *= y;
            }
            y -= (p * y - x) / (n as f32 * p);
        }
        y
    }
    fn pow24(x: f32) -> f32 {
        x * x * root(x * root(x, 5), 3)
    }
    let (r, g, b) = (lin(u32::from(c >> 11) & 31, 31), lin(u32::from(c >> 5) & 63, 63), lin(u32::from(c) & 31, 31));
    let xyz = [
        (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047,
        0.2126 * r + 0.7152 * g + 0.0722 * b,
        (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883,
    ];
    let f = |t: f32| if t > 0.008856 { root(t, 3) } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(xyz[0]), f(xyz[1]), f(xyz[2]));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Squared CIE76 distance (ΔE²) between two RGB565 colors.
pub fn distance(a: u16, b: u16) -> f32 {
    let (p, q) = (lab(a), lab(b));
    (p[0] - q[0]) * (p[0] - q[0]) + (p[1] - q[1]) * (p[1] - q[1]) + (p[2] - q[2]) * (p[2] - q[2])
}

/// The Watch 3 Pro face color (index 1..=7, the value of entry `+7`) nearest to `rgb`: what the Accent app writes to
/// the active face, so the face follows the accent as closely as its seven colors allow. Ties go to the lower index.
pub fn nearest_face_wp3(rgb: u16) -> u8 {
    let mut best = (f32::MAX, 0);
    for (i, &c) in FACE_WP3.iter().enumerate() {
        let d = distance(rgb, c);
        if d < best.0 {
            best = (d, i as u8 + 1);
        }
    }
    best.1
}

/// The setting file, `/NAND:/wp2apps/accent.cfg`. Version 2, 10 bytes: `"WPAC"`, 2, the choice, its complement,
/// 1 when a custom color is saved (else 0), the custom RGB565 (LE). Version 1 (the first loader with the setting)
/// is the first 8 bytes with version 1 and a 0 in place of the flag; it still reads.
pub const SETTING_PATH: &[u8] = b"/NAND:/wp2apps/accent.cfg\0";
pub const SETTING_NEW: &[u8] = b"/NAND:/wp2apps/accent.new\0";
pub const SETTING_BYTES: usize = 10;

/// The setting on NAND through the model's stock fs calls, shared by the loader and the FMC Watch 3 Pro stub (its face
/// editor hook, stub 68).
#[cfg(target_os = "none")]
pub mod nand {
    use super::{decode_setting, encode_setting, Saved, SETTING_BYTES, SETTING_NEW, SETTING_PATH};
    use crate::model::Model;
    use crate::port::{self, File, CREATE, READ, WRITE};

    /// The saved setting: follow the face, nothing custom, when there is no file or it is damaged.
    pub fn load(m: &Model) -> Saved {
        let mut f: File = [0; 0x2C];
        // one byte more than a version 2 file, so a longer (foreign) file reads as damaged
        let mut raw = [0u8; SETTING_BYTES + 1];
        let mut s = Saved::default();
        if port::open(m, &mut f, SETTING_PATH, READ) >= 0 {
            let n = port::read(m, &mut f, &mut raw);
            if n > 0 {
                s = decode_setting(&raw[..n as usize]);
            }
            port::close(m, &mut f);
        }
        s
    }

    /// Saves the setting: a new file, then renamed over the old one, so a cut write leaves the old file. Following
    /// the face with no custom color saved deletes the file. 0, or -5 when NAND refused.
    pub fn save(m: &Model, s: Saved) -> i32 {
        port::unlink(m, SETTING_NEW);
        if s == Saved::default() {
            port::unlink(m, SETTING_PATH);
            return 0;
        }
        let mut f: File = [0; 0x2C];
        if port::open(m, &mut f, SETTING_NEW, WRITE | CREATE) < 0 {
            return -5;
        }
        let ok = port::write(m, &mut f, &encode_setting(s)) == SETTING_BYTES as i32;
        if port::close(m, &mut f) < 0 || !ok {
            port::unlink(m, SETTING_NEW);
            return -5;
        }
        port::unlink(m, SETTING_PATH);
        if port::rename(m, SETTING_NEW, SETTING_PATH) < 0 {
            return -5;
        }
        0
    }
}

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

    /// The accent as Ember draws it, and what goes on a fill of it: a color the user chose is drawn as it is, the
    /// face's (or the stock's) [`soft`].
    pub fn ember(&self) -> (u16, u16) {
        if self.source == SOURCE_USER { (self.rgb, ink(self.rgb)) } else { soft(self.rgb) }
    }

    /// The answer to apps on Ember: the accent as [`Effective::ember`] has it, the face's color [`soft`].
    pub fn softened(self) -> Effective {
        let face_rgb = if self.face_rgb == 0 { 0 } else { soft(self.face_rgb).0 };
        Effective { rgb: self.ember().0, face_rgb, ..self }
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

// ---------------------------------------------------------------------------------------------------------------
// Ember: the stock UI in the user's accent (fw/wp2-stub/src/accent.rs, docs/accent-color.md "Ember: the whole system").

fn rgb888(c: u16) -> [i32; 3] {
    let c = i32::from(c);
    [(c >> 11) * 255 / 31, (c >> 5 & 63) * 255 / 63, (c & 31) * 255 / 31]
}

fn rgb565(c: [i32; 3]) -> u16 {
    let [r, g, b] = c.map(|v| v.clamp(0, 255));
    ((r * 31 + 127) / 255 << 11 | (g * 63 + 127) / 255 << 5 | (b * 31 + 127) / 255) as u16
}

/// figOS's soft schemes (components/figos/core/theme.c, VIVID): the hue of the seed, the color drawn and the one on it.
/// Orange and red are a little stronger than there, and indigo is new: the ten face colors must be told apart.
const SOFT: [(i32, u32, u32); 10] = [
    (15, 0xFFB787, 0x542313),  // orange
    (42, 0xFDD186, 0x4C3400),  // amber
    (46, 0xF4D889, 0x483800),  // yellow
    (143, 0xB6F0C9, 0x0F492D), // green
    (186, 0xA9EEF9, 0x00474F), // cyan
    (208, 0xAAD6FE, 0x003756), // blue
    (235, 0xB9C6FF, 0x1C2F60), // indigo
    (258, 0xD6C5FF, 0x372A58), // violet
    (336, 0xFFBBD5, 0x512137), // pink
    (354, 0xFFA9A6, 0x532021), // red
];
/// and its neutral one, for a white accent, and a darker one for a grey or black one
const NEUTRAL: (u32, u32) = (0xE7DFF2, 0x423D4B);
const GREY: (u32, u32) = (0xB5AFBD, 0x322E39);

/// Each model's pointer to its face colors and the stock's value of it.
pub const FACE_TABLE: [(usize, u32); 2] = [(0x100D_AC9C, 0x101F_F59C), (0x100D_2C84, 0x1023_5316)];

/// [`FACE_WP2`] as Ember has it: each color [`soft`], so the editor's dot, the face and the system are one color.
/// Its table goes into [`FACE_TABLE`] (`ACCENT_FACES`, `WP3_ACCENT_FACES` of src/wp2apps/firmware.py).
pub const FACE_SOFT: [u16; 10] = [0xFDB0, 0xB63F, 0xB577, 0xE6FD, 0xFD54, 0xF6B1, 0xB778, 0xAEBF, 0xD63F, 0xFDDA];
/// [`FACE_WP3`] the same way.
pub const FACE_SOFT_WP3: [u16; 7] = [0xFDB0, 0xB577, 0xFD54, 0xF6B1, 0xB778, 0xFE90, 0xE6FD];

/// What goes on a fill of a color the user chose: a dark shade of it, on a dark one white.
fn ink(rgb: u16) -> u16 {
    let [r, g, b] = rgb888(rgb);
    // the luminance (gamma 2) at which white and black contrast the same, 0.18
    if 2126 * r * r + 7152 * g * g + 722 * b * b < 1800 * 255 * 255 { 0xFFFF } else { rgb565([r / 4, g / 4, b / 4]) }
}

/// A face's color as the system draws it, and what goes on a fill of it: as in figOS the color gives the hue only,
/// and the scheme nearest to it the light, soft color and its dark ink.
pub fn soft(rgb: u16) -> (u16, u16) {
    let [r, g, b] = rgb888(rgb);
    let (max, d) = (r.max(g).max(b), r.max(g).max(b) - r.min(g).min(b));
    let (color, ink) = if d * 10 < max || d == 0 {
        if max < 128 { GREY } else { NEUTRAL }
    } else {
        let hue = match max {
            _ if max == r => 60 * (g - b) / d,
            _ if max == g => 120 + 60 * (b - r) / d,
            _ => 240 + 60 * (r - g) / d,
        };
        let far = |h: i32| {
            let d = (hue - h).rem_euclid(360);
            d.min(360 - d)
        };
        let s = SOFT.iter().min_by_key(|s| far(s.0)).unwrap();
        (s.1, s.2)
    };
    let pack = |c: u32| rgb565([c >> 16, c >> 8 & 255, c & 255].map(|v| v as i32));
    (pack(color), pack(ink))
}

/// Redraws a decoded stock picture (RGB565, or RGB565 + alpha with `bpp` 3) from the stock accent to `to`, a color and its ink ([`soft`]). A pixel
/// that mixes the accent with white and black (an edge, a tick on a button) keeps its shares; any other color stays,
/// the stock's danger red (0xD0C4) with them. A picture with no pixel of the exact accent is left as it is, and
/// `to` not asked. On a
/// filled button (more than half accent) white becomes the ink.
pub fn repaint(px: &mut [u8], bpp: usize, to: impl FnOnce() -> (u16, u16)) {
    if !(2..=3).contains(&bpp) {
        return;
    }
    let at = |p: &[u8]| u16::from_le_bytes([p[0], p[1]]);
    let exact = px.chunks_exact(bpp).filter(|p| at(p) == STOCK).count();
    if exact == 0 {
        return;
    }
    let to = to();
    let white = if exact * 2 > px.len() / bpp { rgb888(to.1) } else { [255; 3] };
    let (from, new) = (rgb888(STOCK), rgb888(to.0));
    let mut last = (0, 0); // black stays black; runs of one color are most of a picture
    for p in px.chunks_exact_mut(bpp) {
        let c = at(p);
        if c != last.0 {
            let [r, g, b] = rgb888(c);
            // c = a * accent + w * white, by red and blue; green tells whether that is what it is
            let a = ((r - b) * 255 / (from[0] - from[2])).max(0);
            let w = r - a * from[0] / 255;
            let ours = b <= r + 16 && (g - a * from[1] / 255 - w).abs() <= 24;
            last = (c, if ours { rgb565([0, 1, 2].map(|i| (a * new[i] + w * white[i]) / 255)) } else { c });
        }
        p[..2].copy_from_slice(&last.1.to_le_bytes());
    }
}

/// The white of a decoded RGB565 + alpha picture in one color; its shape (the alpha) and what is dark stay.
pub fn tint(px: &mut [u8], to: u16) {
    for p in px.chunks_exact_mut(3).filter(|p| p[1] >= 0x80) {
        p[..2].copy_from_slice(&to.to_le_bytes());
    }
}

/// The activity rings' icons, calories, exercise and stand: the colors of RINGS in src/wp2apps/firmware.py, which
/// sets the rings.
pub const RINGS: [u16; 3] = [0xF889, 0xA7E0, 0x07FE];
/// The stock's own, for the rings in the accent: that, white and grey.
pub const RINGS_STOCK: [u16; 3] = [STOCK, 0xE71C, 0xAD55];

/// A decoded one-color icon (RGB565, with alpha if `bpp` is 3) in `to`: its brightest pixel is `to`, black stays.
pub fn recolor(px: &mut [u8], bpp: usize, to: u16) {
    if !(2..=3).contains(&bpp) {
        return;
    }
    let light = |p: &[u8]| rgb888(u16::from_le_bytes([p[0], p[1]])).into_iter().max().unwrap_or(0);
    let top = px.chunks_exact(bpp).map(light).max().unwrap_or(0).max(1);
    let to = rgb888(to);
    for p in px.chunks_exact_mut(bpp) {
        let l = light(p);
        p[..2].copy_from_slice(&rgb565(to.map(|c| c * l / top)).to_le_bytes());
    }
}

/// The values of an icon of scripts/icon-bake, 0..15, a pixel each.
fn runs(icon: &[u8]) -> impl Iterator<Item = u8> + '_ {
    icon.iter().flat_map(|run| core::iter::repeat_n(run >> 4, usize::from(run & 15) + 1))
}

/// An app's icon in place of the colors of a decoded picture (RGB565 and alpha); its alpha, the disc, stays.
pub fn paint(px: &mut [u8], icon: &[u8]) {
    let Some((colors, icon)) = icon.split_at_checked(32) else { return };
    for (p, c) in px.chunks_exact_mut(3).zip(runs(icon)) {
        p[..2].copy_from_slice(&colors[usize::from(c) * 2..][..2]);
    }
}

/// The baked disc of Ember's Hugeicons icons (fw/icons/mine): RGB565 `0x2966`, the stock circle's grey. The
/// runtime disc is [`icon_disc`] of it in the accent's hue; this stays the palette's index 0 the bake measures
/// each step from.
pub const ICON_GREY: u16 = 0x2966;

/// `hsl` of an RGB565 color: hue 0..360, saturation and lightness 0..255 (the integer twins of `soft`'s hue math).
fn hsl(rgb: u16) -> (i32, i32, i32) {
    let [r, g, b] = rgb888(rgb);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let l = (max + min) / 2;
    if d == 0 {
        return (0, 0, l);
    }
    let s = if l <= 127 { 255 * d / (max + min).max(1) } else { 255 * d / (510 - max - min).max(1) };
    let h = match max {
        _ if max == r => 60 * (g - b) / d,
        _ if max == g => 120 + 60 * (b - r) / d,
        _ => 240 + 60 * (r - g) / d,
    }
    .rem_euclid(360);
    (h, s, l)
}

/// RGB565 of `hsl`: hue 0..360, saturation and lightness 0..255. Chroma and the lightness offset in the same
/// 0..255 units (at lightness 255 or 0 there is no chroma; at mid lightness there is all the saturation).
fn from_hsl(h: i32, s: i32, l: i32) -> u16 {
    let (h, s, l) = (h.rem_euclid(360), s.clamp(0, 255), l.clamp(0, 255));
    let c = (255 - (2 * l - 255).abs()) * s / 255;
    let x = c * (60 - ((h % 120) - 60).abs()) / 60;
    let m = l - c / 2;
    let (r, g, b) = match h / 60 {
        0 => (c, x, 0),
        1 => (x, c, 0),
        2 => (0, c, x),
        3 => (0, x, c),
        4 => (x, 0, c),
        _ => (c, 0, x),
    };
    rgb565([r + m, g + m, b + m])
}

/// The disc of a Hugeicons icon in the accent: the accent's hue much desaturated and darkened, so the disc reads
/// as the accent's shadow rather than a grey. An achromatic accent (a white or grey face color) has no hue to
/// borrow: the stock grey it replaces.
pub fn icon_disc(accent: u16) -> u16 {
    let (h, s, _) = hsl(accent);
    if s < 26 {
        return ICON_GREY;
    }
    from_hsl(h, 46, 33)
}

/// The stroke of a Hugeicons icon in the accent: the accent's hue pushed saturated and light, so it stands vivid
/// on its disc. An achromatic accent keeps the system's own soft tone's ink path (white on the grey disc).
pub fn icon_stroke(accent: u16) -> u16 {
    let (h, s, _) = hsl(accent);
    if s < 26 {
        return accent;
    }
    from_hsl(h, 214, 196)
}

/// An app's Hugeicons icon (fw/icons/mine) in place of the colors of a decoded picture (RGB565 and alpha); its
/// alpha, the disc, stays. The icon's palette is baked from the stock grey disc (`ICON_GREY` at index 0) to a
/// white ink (index 1 onward, as `scripts/icon-bake` bakes them): drawn with each step's share of ink re-blended
/// from the accent's disc ([`icon_disc`]) to its stroke ([`icon_stroke`]), so disc and glyph are one hue, the disc
/// dull and dark, the stroke saturated and light. Index 0 is the disc.
pub fn paint_accent(px: &mut [u8], icon: &[u8], accent: u16) {
    let Some((colors, icon)) = icon.split_at_checked(32) else { return };
    let ink_at = |i: usize| u16::from_le_bytes([colors[i * 2], colors[i * 2 + 1]]);
    // the palette's ink is its farthest entry from the grey (baked from white, index 1..): find it by distance
    let grey = rgb888(ICON_GREY);
    let ink = {
        let mut far = (0usize, -1i32);
        for i in 1..16 {
            let c = rgb888(ink_at(i));
            let d: i32 = c.iter().zip(&grey).map(|(a, b)| (a - b) * (a - b)).sum();
            if d > far.1 {
                far = (i, d);
            }
        }
        rgb888(ink_at(far.0))
    };
    let (disc, stroke) = (rgb888(icon_disc(accent)), rgb888(icon_stroke(accent)));
    let mut table = [0u16; 16];
    for (i, slot) in table.iter_mut().enumerate() {
        if i == 0 {
            *slot = icon_disc(accent);
            continue;
        }
        let c = rgb888(ink_at(i));
        // c sits on the grey->ink line: its share of ink by the widest channel, then disc->stroke at that share
        let share = (0..3)
            .map(|k| (c[k] - grey[k]).clamp(0, 255))
            .zip((0..3).map(|k| (ink[k] - grey[k]).clamp(0, 255)))
            .filter(|&(_, d)| d > 0)
            .map(|(n, d)| n * 255 / d)
            .max()
            .unwrap_or(0);
        *slot = rgb565([0, 1, 2].map(|k| (disc[k] * (255 - share) + stroke[k] * share) / 255));
    }
    for (p, c) in px.chunks_exact_mut(3).zip(runs(icon)) {
        p[..2].copy_from_slice(&table[usize::from(c)].to_le_bytes());
    }
}

/// A one-color icon in `color` in place of a decoded picture (RGB565 and alpha).
pub fn stencil(px: &mut [u8], color: u16, icon: &[u8]) {
    for (p, a) in px.chunks_exact_mut(3).zip(runs(icon)) {
        p[..2].copy_from_slice(&color.to_le_bytes());
        p[2] = a * 17;
    }
}

/// `from` to `to` after `gone` of `time` ms, on a cubic that starts fast and lands softly.
pub fn ease_out(from: i32, to: i32, gone: i32, time: i32) -> i32 {
    let left = 256 - gone.clamp(0, time) * 256 / time.max(1);
    to - (to - from) * (left * left * left >> 16) / 256
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_runs_from_end_to_end() {
        let at = |t| ease_out(23, 116, t, 250);
        assert_eq!((at(0), at(250), at(999)), (23, 116, 116));
        assert!((0..250).all(|t| at(t) <= at(t + 1)) && at(80) > 80);
        assert_eq!(ease_out(116, 23, 250, 250), 23);
    }

    #[test]
    fn a_face_color_is_soft() {
        for c in (0..=0xFFFF).step_by(7) {
            let (color, ink) = soft(c);
            assert!(contrast_on_black(color) >= 9.0 && contrast_on_black(ink) <= 3.0, "{c:#x}");
        }
        assert_eq!(soft(STOCK).0, rgb565([0xFF, 0xB7, 0x87]));
        // the ten of the face editor stay ten, and none is the stock accent, which the setters' hook looks for
        assert_eq!(FACE_SOFT.map(|c| format!("{c:#06X}")), FACE_WP2.map(|c| format!("{:#06X}", soft(c).0)));
        let mut faces = FACE_SOFT.to_vec();
        faces.sort();
        faces.dedup();
        assert!(faces.len() == 10 && !faces.contains(&STOCK));
        assert_eq!(FACE_SOFT_WP3.map(|c| format!("{c:#06X}")), FACE_WP3.map(|c| format!("{:#06X}", soft(c).0)));
        let mut faces = FACE_SOFT_WP3.to_vec();
        faces.sort();
        faces.dedup();
        assert!(faces.len() == 7 && !faces.contains(&STOCK));
    }

    #[test]
    fn a_chosen_color_is_drawn_as_it_is() {
        let face = Face { color: 2, ..Face::default() };
        let ember = |choice, custom| Effective::new(Saved { choice, custom }, 0, Some(&face)).ember();
        for (i, (name, rgb)) in COLORS.iter().enumerate() {
            assert_eq!(ember(i as u8 + 1, None).0, *rgb, "{name}");
        }
        for c in 0..=0xFFFF {
            let (color, ink) = ember(CUSTOM, Some(c));
            assert_eq!(color, c);
            let (a, b) = (contrast_on_black(color), contrast_on_black(ink));
            assert!(a.max(b) / a.min(b) >= 3.0, "{c:#x} {ink:#x}");
        }
        assert_eq!(ember(FOLLOW_FACE, Some(0x07E0)), soft(FACE_WP2[1]));
        assert_eq!(Effective::new(Saved::default(), 0, None).ember(), soft(STOCK));
    }

    #[test]
    fn tint_keeps_the_knob() {
        let mut px = [0xFF, 0xFF, 9, 0x9E, 0xF7, 255, 0, 0, 255, 0xA6, 0x31, 8];
        tint(&mut px, 0x267C);
        assert_eq!(px, [0x7C, 0x26, 9, 0x7C, 0x26, 255, 0, 0, 255, 0xA6, 0x31, 8]);
    }

    #[test]
    fn recolor_keeps_the_shape() {
        let mut px = [0x55, 0xAD, 0, 0, 0xA6, 0x52]; // grey, black, half grey
        recolor(&mut px, 2, RINGS[0]);
        assert_eq!(px[..4], [0x89, 0xF8, 0, 0]);
        let [r, g, b] = rgb888(u16::from_le_bytes([px[4], px[5]]));
        assert!((115..135).contains(&r) && g < 20 && (30..50).contains(&b), "{r} {g} {b}");
        let mut px = [0x23, 0xFA, 7, 0, 0, 9];
        recolor(&mut px, 3, RINGS[2]);
        assert_eq!(px, [0xFE, 0x07, 7, 0, 0, 9]);
    }

    #[test]
    fn icons_unpack() {
        let mut icon = [0u8; 34];
        icon[..4].copy_from_slice(&[1, 2, 3, 4]);
        icon[30..32].copy_from_slice(&[5, 6]);
        icon[32..].copy_from_slice(&[0x11, 0xF0]); // two of value 1, one of 15
        let mut px = [9u8; 12];
        paint(&mut px, &icon);
        assert_eq!(px, [3, 4, 9, 3, 4, 9, 5, 6, 9, 9, 9, 9]);
        stencil(&mut px, 0x0807, &icon[32..]);
        assert_eq!(px, [7, 8, 17, 7, 8, 17, 7, 8, 255, 9, 9, 9]);
        paint(&mut px[..3], &icon); // a longer icon ends with the picture
        paint(&mut px, &[]);
        assert_eq!(px[..6], [3, 4, 17, 7, 8, 17]);
    }

    #[test]
    fn paint_accent_tints_disc_and_stroke_from_the_accent() {
        // grey disc (index 0, 0x2966) and a white ink with one halfway step, as icon-bake bakes fw/icons/mine
        let mut icon = [0u8; 34];
        let put = |icon: &mut [u8], i: usize, c: u16| icon[i * 2..i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        put(&mut icon, 0, ICON_GREY);
        put(&mut icon, 1, rgb565([255, 255, 255]));
        put(&mut icon, 2, rgb565([150, 150, 150]));
        icon[32] = 0x00; // one pixel of index 0 (the disc)
        icon[33] = 0x11; // one pixel of index 1 (the ink)
        let mut px = [9u8; 6]; // two pixels, RGB565 + alpha
        paint_accent(&mut px, &icon, 0x267C); // teal
        assert_eq!(u16::from_le_bytes([px[0], px[1]]), icon_disc(0x267C), "the disc is the accent, dulled");
        assert_eq!(u16::from_le_bytes([px[3], px[4]]), icon_stroke(0x267C), "the ink is the accent, vivid");
        assert_ne!(icon_disc(0x267C), ICON_GREY);
        assert_ne!(icon_stroke(0x267C), 0x267C);
        // the disc is desaturated and dark, the stroke saturated and light, both in the accent's hue family
        let (_, sd, ld) = hsl(icon_disc(0x267C));
        let (_, ss, ls) = hsl(icon_stroke(0x267C));
        let (_, sa, _) = hsl(0x267C);
        assert!(sd < sa && ss > sa, "disc duller, stroke more saturated than the accent");
        assert!(ld < ls && ld <= 40 && ls >= 160, "disc dark, stroke light");
        // an achromatic accent keeps the stock grey disc and draws its own color as the stroke
        assert_eq!(icon_disc(0xFFFF), ICON_GREY);
        assert_eq!(icon_stroke(0xFFFF), 0xFFFF);
        // a mid step lands between the disc and the stroke, and a short icon ends with the picture
        icon[33] = 0x22;
        paint_accent(&mut px, &icon, 0x267C);
        let mid = u16::from_le_bytes([px[3], px[4]]);
        let [r, g, b] = rgb888(mid);
        let [dr, dg, db] = rgb888(icon_disc(0x267C));
        let [sr, sg, sb] = rgb888(icon_stroke(0x267C));
        let between = |v: i32, a: i32, b: i32| (a.min(b)..=a.max(b)).contains(&v);
        assert!(between(r, dr, sr) && between(g, dg, sg) && between(b, db, sb), "{mid:#x}");
        assert_ne!(mid, icon_disc(0x267C));
        assert_ne!(mid, icon_stroke(0x267C));
        paint_accent(&mut px[..3], &icon, 0x267C);
        paint_accent(&mut px, &[], 0x267C);
    }

    #[test]
    fn repaint_moves_the_accent_only() {
        let teal = COLORS[4].1;
        let run = |px: &[u16], to| {
            let mut raw: Vec<u8> = px.iter().flat_map(|c| c.to_le_bytes()).collect();
            repaint(&mut raw, 2, || (to, 0x0841));
            raw.chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect::<Vec<_>>()
        };
        // white, black, grey, the danger red, a heart, a photo's blue stay
        let other = [0xFFFF, 0, 0x2966, 0xD0C4, 0xF929, 0x2993];
        let mut px = vec![STOCK];
        px.extend(other);
        let out = run(&px, teal);
        assert_eq!(out[0], teal);
        for (o, n) in other.iter().zip(&out[1..]) {
            assert!(rgb888(*o).iter().zip(rgb888(*n)).all(|(a, b)| (a - b).abs() <= 9), "{o:#x} {n:#x}");
        }
        // no exact accent: not a stock accent picture
        assert_eq!(run(&[0xF9E0, 0xFA24], teal), [0xF9E0, 0xFA24]);
        // a button's white tick takes the ink, a white beside a small mark does not
        assert_eq!(run(&[STOCK, STOCK, STOCK, 0xFFFF], 0xFFFF), [0xFFFF, 0xFFFF, 0xFFFF, 0x0841]);
        assert_eq!(run(&[STOCK, 0, 0, 0xFFFF], 0xFFFF)[3], 0xFFFF);
        // half accent on black: half teal; alpha is not touched
        let mut raw = [0x23, 0xFA, 7, 0x01, 0x79, 9]; // 0x7901 is about STOCK / 2
        repaint(&mut raw, 3, || (teal, 0));
        assert_eq!((raw[2], raw[5]), (7, 9));
        let [r, g, _] = rgb888(u16::from_le_bytes([raw[3], raw[4]]));
        assert!(r < 40 && (85..125).contains(&g), "{r} {g}");
    }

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
        // a Watch 3 Pro face with no Colour page: stock
        let e = Effective::new(saved(FOLLOW_FACE), 1, Some(&Face { att: 0, ..f }));
        assert_eq!((e.source, e.rgb, e.face_rgb), (SOURCE_STOCK, STOCK, 0));
        let e = Effective::new(saved(FOLLOW_FACE), 1, Some(&f));
        assert_eq!((e.source, e.rgb, e.face_rgb), (SOURCE_FACE, 0xFA23, 0xFA23));
        let mut dusk = f;
        dusk.att = ATT_COLOUR;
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
    fn nearest_face_color() {
        // each face color maps to itself, the stock accent to Orange
        for (i, &c) in FACE_WP3.iter().enumerate() {
            assert_eq!(nearest_face_wp3(c), i as u8 + 1);
        }
        assert_eq!(nearest_face_wp3(STOCK), 1);
        let pick = |name: &str| nearest_face_wp3(COLORS.iter().find(|c| c.0 == name).unwrap().1);
        let face = |i: u8| FACE_WP3_NAMES[usize::from(i) - 1];
        assert_eq!(face(pick("Orange")), "Orange");
        assert_eq!(face(pick("Red")), "Red");
        assert_eq!(face(pick("Amber")), "Yellow");
        assert_eq!(face(pick("Green")), "Green");
        assert_eq!(face(nearest_face_wp3(0xFFFF)), "Mint");
        assert_eq!(face(nearest_face_wp3(0x0000)), "Grey");
        assert_eq!(distance(0x1234, 0x1234), 0.0);
        // Lab of white and black
        let w = lab(0xFFFF);
        assert!((w[0] - 100.0).abs() < 0.5 && w[1].abs() < 0.5 && w[2].abs() < 0.5, "{w:?}");
        assert!(lab(0)[0].abs() < 0.01);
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
        // Ember: the face's color in its soft tone, the user's as it is
        let face = Face { color: 2, ..Face::default() };
        let e = Effective::new(Saved { choice: CUSTOM, custom: Some(0x07E0) }, 0, Some(&face)).softened();
        assert_eq!((e.rgb, e.face_rgb, e.custom), (0x07E0, FACE_SOFT[1], Some(0x07E0)));
        assert_eq!(Effective::new(Saved::default(), 0, None).softened().face_rgb, 0);
    }

    #[test]
    fn the_sdk_has_the_same_palette() {
        let sdk = include_str!("../../../sdk/cmf-wp2-app/src/accent.rs");
        for (name, rgb) in COLORS {
            assert!(sdk.contains(&format!("(\"{name}\", 0x{rgb:04X})")), "{name}");
        }
        assert!(sdk.contains(&format!("STOCK: u16 = 0x{STOCK:04X}")));
        for (i, (name, rgb)) in FACE_WP3_NAMES.iter().zip(FACE_WP3).enumerate() {
            assert!(sdk.contains(&format!("({}, \"{name}\", 0x{rgb:04X})", i + 1)), "{name}");
        }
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
