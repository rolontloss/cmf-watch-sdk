//! The active watch face and its accent color (ACCENT). See `docs/accent-color.md`.
//! Calls run synchronously on the app thread. An older loader returns `UNSUPPORTED`.
use crate::Api;
use core::sync::atomic::{AtomicBool, Ordering};

pub const UNSUPPORTED: i32 = -95;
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

/// The Watch 3 Pro's, sampled from the color dots of the Duskscape face (id 0x112) in the emulator.
pub const PALETTE_WP3: [(u8, &str, u16); 7] = [
    (1, "Orange", 0xF202),
    (2, "Grey", 0x52CB),
    (3, "Red", 0xC8A3),
    (4, "Yellow", 0xF5E0),
    (5, "Green", 0x154A),
    (6, "Cream", 0xEED8),
    (7, "Mint", 0xCEF9),
];
const DUSKSCAPE: u32 = 0x112;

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
    /// Name and RGB565 of the color index: [`PALETTE`] on the Watch Pro 2, [`PALETTE_WP3`] on the Watch 3 Pro's
    /// Duskscape face. `None` on its other faces, whose colors nobody has sampled.
    pub fn color(&self) -> Option<(&'static str, u16)> {
        let palette: &[(u8, &'static str, u16)] = match (self.model, self.id) {
            (0, _) => &PALETTE,
            (1, DUSKSCAPE) => &PALETTE_WP3,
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
        assert_eq!(Face::parse(&b).color(), Some(("Red", 0xC8A3)));
        b[12] = 0x14; // another face of the Watch 3 Pro
        assert_eq!(Face::parse(&b).color(), None);
        assert_eq!(Face::parse(&[0; RESPONSE]), Face::default());
        assert_eq!(Face::default().color(), None);
    }
}
