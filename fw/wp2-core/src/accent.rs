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
}
