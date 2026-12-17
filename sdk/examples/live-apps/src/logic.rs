//! The Live Apps app's wire format and its stroke rasteriser (pure, host-tested).
//!
//! Phone to watch, one app message of up to 128 bytes: `s1` then drawing operations, back to back. Numbers are
//! little-endian, coordinates are u16 panel pixels, colours RGB565. The watch draws into its frame as the
//! operations arrive and puts the frame on the panel at SHOW, so a screen may span any number of messages.
//!
//! | op | bytes after it | |
//! |----|----------------|-|
//! | 01 CLEAR | c | the whole frame |
//! | 02 RECT  | x y w h c | |
//! | 03 TEXT  | x y k align max c n text[n] | Inter at k x 20 px; align 0 left of x, 1 centred on x, 2 right; cut with an ellipsis at max px (0: no limit) |
//! | 04 PATH  | w c n (x y)[n] | round stroke w px wide through n <= 16 points, drawn as one shape; n = 1 is a dot |
//! | 05 RING  | x y r w c | circle outline, w px wide, centred on radius r |
//! | 06 SHOW  | | frame to the panel |
//! | 07 BUZZ  | p | 0 tick, 1 double, 2 alert, 3 done |
//! | 08 AWAKE | s | hold the screen on for s seconds (0: release) |
//! | 09 ARC   | x y r w c ax ay bx by big | part of a ring with round ends, clockwise from direction a to direction b; each direction is a unit vector times 1024 (i16, y down); big = 1 when the sweep is over 180 degrees |
//!
//! | 0A CODE  | x y n k c bits | a square code of n x n modules, k px each; bits are rows, high bit first |
//! | 0B KEEP  | | store this frame on the watch: shown again when the app opens and no phone answers |
//! | 0C PROGRAM | hash:u32 len:u16 | a script's program follows (`vm.rs`); alone in its message |
//! | 0D DATA  | n bytes[n] | the next part of it; alone in its message |
//! | 0E RUN   | | all sent: if it adds up to len and hash, store it and run it on the watch from now on |
//! | 0F INPUT | n:i32 len text[len] | the phone's screen for the app sent a number and a word: the program's `input`; alone in its message |
//!
//! k, align, w (PATH, RING, ARC), n, p, s and big are one byte. Strokes and rings blend their edges towards black.
//!
//! Watch to phone: `s1` then `H ver w:u16 hash:u32` (the app is up or was uncovered and needs its screen; repeated
//! until the phone speaks; hash is that of the program it runs by itself, 0 for none), `T x:u16 y:u16` (tap), `C delta:i8` (crown), `X` (the app is closing), `S klen key vlen value` (a value the
//! program stored, sent after the hello and when it changes, so the phone's copy of the app follows the watch's).

pub const MAGIC: &[u8; 2] = b"s1";
pub const VERSION: u8 = 2;
pub const PATH_MAX: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op<'a> {
    Clear { c: u16 },
    Rect { x: i32, y: i32, w: i32, h: i32, c: u16 },
    Text { x: i32, y: i32, k: i32, align: u8, max: i32, c: u16, text: &'a str },
    /// `pts`: n pairs of u16 LE
    Path { w: i32, c: u16, pts: &'a [u8] },
    Ring { x: i32, y: i32, r: i32, w: i32, c: u16 },
    Arc { x: i32, y: i32, r: i32, w: i32, c: u16, a: (i32, i32), b: (i32, i32), big: bool },
    Show,
    Buzz(u8),
    Awake(u8),
    /// A square code of `n` by `n` modules, `k` pixels each: the set bits of `bits` (rows, high bit first) in `c`
    Code { x: i32, y: i32, n: i32, k: i32, c: u16, bits: &'a [u8] },
    /// Store the frame this message belongs to on the watch: it is shown again when no phone answers
    Keep,
}

/// A message that carries part of a program instead of drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Load<'a> {
    Begin { hash: u32, len: usize },
    Data(&'a [u8]),
    Run,
    Input { n: i32, text: &'a [u8] },
}

pub fn load(msg: &[u8]) -> Option<Load<'_>> {
    match *msg.strip_prefix(MAGIC)? {
        [12, a, b, c, d, lo, hi] => Some(Load::Begin { hash: u32::from_le_bytes([a, b, c, d]), len: usize::from(u16::from_le_bytes([lo, hi])) }),
        [13, n, ref rest @ ..] if rest.len() == usize::from(n) => Some(Load::Data(rest)),
        [14] => Some(Load::Run),
        [15, a, b, c, d, n, ref text @ ..] if text.len() == usize::from(n) => Some(Load::Input { n: i32::from_le_bytes([a, b, c, d]), text }),
        _ => None,
    }
}

/// FNV-1a, to tell one program or frame from another.
pub fn fnv(d: &[u8]) -> u32 {
    d.iter().fold(0x811C_9DC5u32, |h, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

/// Operations without the message header, as the program runner emits them.
pub fn raw(d: &[u8]) -> Ops<'_> {
    Ops { d }
}

/// The operations of one message; stops at the first one that is cut short or unknown.
pub struct Ops<'a> {
    d: &'a [u8],
}

pub fn ops(msg: &[u8]) -> Option<Ops<'_>> {
    msg.strip_prefix(MAGIC).map(|d| Ops { d })
}

impl<'a> Ops<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.d.len() < n {
            self.d = &[];
            return None;
        }
        let (head, rest) = self.d.split_at(n);
        self.d = rest;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn px(&mut self) -> Option<i32> {
        self.u16().map(i32::from)
    }

    fn dir(&mut self) -> Option<(i32, i32)> {
        Some((i32::from(self.u16()? as i16), i32::from(self.u16()? as i16)))
    }
}

impl<'a> Iterator for Ops<'a> {
    type Item = Op<'a>;

    fn next(&mut self) -> Option<Op<'a>> {
        let op = match self.u8()? {
            1 => Op::Clear { c: self.u16()? },
            2 => Op::Rect { x: self.px()?, y: self.px()?, w: self.px()?, h: self.px()?, c: self.u16()? },
            3 => {
                let (x, y) = (self.px()?, self.px()?);
                let (k, align) = (i32::from(self.u8()?).clamp(1, 6), self.u8()?);
                let (max, c) = (self.px()?, self.u16()?);
                let n = usize::from(self.u8()?);
                let text = core::str::from_utf8(self.take(n)?).unwrap_or("");
                Op::Text { x, y, k, align, max, c, text }
            }
            4 => {
                let (w, c) = (i32::from(self.u8()?), self.u16()?);
                let n = usize::from(self.u8()?);
                let pts = self.take(4 * n)?;
                Op::Path { w, c, pts: &pts[..4 * n.min(PATH_MAX)] }
            }
            5 => Op::Ring { x: self.px()?, y: self.px()?, r: self.px()?, w: i32::from(self.u8()?), c: self.u16()? },
            6 => Op::Show,
            7 => Op::Buzz(self.u8()?),
            8 => Op::Awake(self.u8()?),
            9 => {
                let (x, y, r) = (self.px()?, self.px()?, self.px()?);
                let (w, c) = (i32::from(self.u8()?), self.u16()?);
                Op::Arc { x, y, r, w, c, a: self.dir()?, b: self.dir()?, big: self.u8()? != 0 }
            }
            10 => {
                let (x, y) = (self.px()?, self.px()?);
                let (n, k, c) = (usize::from(self.u8()?), i32::from(self.u8()?), self.u16()?);
                let bits = self.take((n * n).div_ceil(8))?;
                Op::Code { x, y, n: n as i32, k, c, bits }
            }
            11 => Op::Keep,
            _ => {
                self.d = &[];
                return None;
            }
        };
        Some(op)
    }
}

/// The points of a PATH, and how many.
pub fn points(pts: &[u8], out: &mut [(i32, i32); PATH_MAX]) -> usize {
    let n = (pts.len() / 4).min(PATH_MAX);
    for (i, p) in pts.chunks_exact(4).take(n).enumerate() {
        out[i] = (i32::from(u16::from_le_bytes([p[0], p[1]])), i32::from(u16::from_le_bytes([p[2], p[3]])));
    }
    n
}

/// (x0, y0, x1, y1), ends excluded: the pixels a stroke of `w` px through `pts` can touch, cut to `size`.
pub fn bounds(pts: &[(i32, i32)], w: i32, size: i32) -> (i32, i32, i32, i32) {
    let pad = w / 2 + 2;
    let mut b = (size, size, 0, 0);
    for &(x, y) in pts {
        b = (b.0.min(x - pad), b.1.min(y - pad), b.2.max(x + pad + 1), b.3.max(y + pad + 1));
    }
    (b.0.max(0), b.1.max(0), b.2.min(size), b.3.min(size))
}

/// Integer square root, rounded down.
pub fn isqrt(n: i64) -> i32 {
    if n <= 0 {
        return 0;
    }
    let (mut x, mut r, mut bit) = (n as u64, 0u64, 1u64 << 62);
    while bit > x {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r as i32
}

/// Squared distance from `p` to the segment a-b, in 1/16 px.
fn seg_d2(p: (i32, i32), a: (i32, i32), b: (i32, i32)) -> i64 {
    let (abx, aby) = (i64::from(b.0 - a.0), i64::from(b.1 - a.1));
    let (apx, apy) = (i64::from(p.0 - a.0), i64::from(p.1 - a.1));
    let len2 = (abx * abx + aby * aby).max(1);
    let t = (apx * abx + apy * aby).clamp(0, len2);
    let (dx, dy) = (apx * 16 - abx * 16 * t / len2, apy * 16 - aby * 16 * t / len2);
    dx * dx + dy * dy
}

/// 0..=16: how much of a pixel `d` (1/16 px) from a centre line lies within `half16` (1/16 px) of it.
fn cover(d: i32, half16: i32) -> i32 {
    (half16 + 8 - d).clamp(0, 16)
}

/// Coverage 0..=16 of the pixel (x, y) by a round stroke `w` px wide through `pts`: one value per pixel, so the
/// joints of a path leave no seams.
pub fn stroke(pts: &[(i32, i32)], x: i32, y: i32, w: i32) -> i32 {
    let (half16, reach) = (w * 8, i64::from(w * 8 + 8));
    let mut best = i64::MAX;
    if pts.len() == 1 {
        best = seg_d2((x, y), pts[0], pts[0]);
    }
    for s in pts.windows(2) {
        best = best.min(seg_d2((x, y), s[0], s[1]));
    }
    if best >= reach * reach { 0 } else { cover(isqrt(best), half16) }
}

/// Coverage 0..=16 of the pixel (dx, dy) from the centre by a ring of radius `r`, `w` px wide.
pub fn ring(dx: i32, dy: i32, r: i32, w: i32) -> i32 {
    let d = isqrt(i64::from(dx * dx + dy * dy) * 256);
    cover((d - r * 16).abs(), w * 8)
}

/// Coverage 0..=16 of the pixel (dx, dy) from the centre by the part of that ring that runs clockwise (y down)
/// from direction `a` to direction `b` (unit vectors times 1024), with round ends. `big`: the sweep is over 180°.
pub fn arc(dx: i32, dy: i32, r: i32, w: i32, a: (i32, i32), b: (i32, i32), big: bool) -> i32 {
    // p is clockwise of u when u x p > 0
    let cw = |u: (i32, i32), v: (i32, i32)| u.0 * v.1 - u.1 * v.0 >= 0;
    let p = (dx, dy);
    // the short way between two directions also lies on their side of the centre
    let short = |u: (i32, i32), v: (i32, i32)| cw(u, p) && cw(p, v) && dx * (u.0 + v.0) + dy * (u.1 + v.1) >= 0;
    let within = if big { !short(b, a) } else { short(a, b) };
    let mut best = if within { ring(dx, dy, r, w) } else { 0 };
    for end in [a, b] {
        let (ex, ey) = (dx * 16 - end.0 * r / 64, dy * 16 - end.1 * r / 64);
        best = best.max(cover(isqrt(i64::from(ex * ex + ey * ey)), w * 8));
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le(v: &[u16]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    #[test]
    fn a_message_of_every_op() {
        let mut m = b"s1".to_vec();
        m.extend([1, 0x34, 0x12]);
        m.push(2);
        m.extend(le(&[10, 20, 30, 40, 0xF800]));
        m.push(3);
        m.extend(le(&[233, 100]));
        m.extend([2, 1]);
        m.extend(le(&[300, 0xFFFF]));
        m.extend([2, b'H', b'i']);
        m.push(4);
        m.push(20);
        m.extend(le(&[0x07E0]));
        m.push(2);
        m.extend(le(&[1, 2, 3, 4]));
        m.push(5);
        m.extend(le(&[233, 233, 50]));
        m.push(6);
        m.extend(le(&[0x001F]));
        m.extend([7, 2, 8, 12, 6, 9]);
        m.extend(le(&[233, 233, 170]));
        m.push(14);
        m.extend(le(&[0xFCA5, 0, (-1024i16) as u16, 1024, 0]));
        m.push(1);
        let got: Vec<Op> = ops(&m).unwrap().collect();
        assert_eq!(got.len(), 9);
        assert_eq!(got[8], Op::Arc { x: 233, y: 233, r: 170, w: 14, c: 0xFCA5, a: (0, -1024), b: (1024, 0), big: true });
        assert_eq!(got[0], Op::Clear { c: 0x1234 });
        assert_eq!(got[1], Op::Rect { x: 10, y: 20, w: 30, h: 40, c: 0xF800 });
        assert_eq!(got[2], Op::Text { x: 233, y: 100, k: 2, align: 1, max: 300, c: 0xFFFF, text: "Hi" });
        let Op::Path { w: 20, c: 0x07E0, pts } = got[3] else { panic!() };
        let mut p = [(0, 0); PATH_MAX];
        assert_eq!(points(pts, &mut p), 2);
        assert_eq!(&p[..2], &[(1, 2), (3, 4)]);
        assert_eq!(got[4], Op::Ring { x: 233, y: 233, r: 50, w: 6, c: 0x001F });
        assert_eq!(&got[5..8], &[Op::Buzz(2), Op::Awake(12), Op::Show]);
    }

    #[test]
    fn bad_input_ends_the_message() {
        assert!(ops(b"n1T").is_none());
        assert_eq!(ops(b"s1").unwrap().count(), 0);
        assert_eq!(ops(b"s1\x06\x63\x06").unwrap().count(), 1); // unknown op 0x63
        assert_eq!(ops(b"s1\x06\x02\x01\x00").unwrap().count(), 1); // RECT cut short
        assert_eq!(ops(b"s1\x03\x01\x00\x01\x00\x01\x00\x00\x00\xff\xff\x09ab").unwrap().count(), 0); // text too long
        // more points than fit in the message
        assert_eq!(ops(b"s1\x04\x08\xff\xff\x03\x01\x00\x01\x00").unwrap().count(), 0);
        // invalid UTF-8 draws nothing but does not stop the rest
        let got: Vec<Op> = ops(b"s1\x03\x01\x00\x01\x00\x01\x00\x00\x00\xff\xff\x01\xff\x06").unwrap().collect();
        assert_eq!(got.len(), 2);
        assert!(matches!(got[0], Op::Text { text: "", .. }));
    }

    #[test]
    fn program_messages() {
        assert_eq!(load(b"s1\x0c\x01\x02\x03\x04\x10\x01"), Some(Load::Begin { hash: 0x0403_0201, len: 272 }));
        assert_eq!(load(b"s1\x0d\x02ab"), Some(Load::Data(b"ab")));
        assert_eq!(load(b"s1\x0d\x03ab"), None);
        assert_eq!(load(b"s1\x0e"), Some(Load::Run));
        assert_eq!(load(b"s1\x0f\xff\xff\xff\xff\x02ok"), Some(Load::Input { n: -1, text: b"ok" }));
        assert_eq!(load(b"s1\x01\x00\x00"), None);
        assert_eq!(fnv(b""), 0x811C_9DC5);
        assert_eq!(fnv(b"a"), 0xE40C_292C);
        assert_eq!(raw(&[6, 6]).count(), 2);
    }

    #[test]
    fn square_roots() {
        for n in [0i64, 1, 2, 3, 4, 15, 16, 17, 99, 100, 65_535, 20_000_000, 3_000_000_000_000] {
            let r = i64::from(isqrt(n));
            assert!(r * r <= n && (r + 1) * (r + 1) > n, "{n}");
        }
    }

    #[test]
    fn strokes() {
        let line = [(100, 100), (100, 200)];
        assert_eq!(stroke(&line, 100, 150, 20), 16);
        assert_eq!(stroke(&line, 109, 150, 20), 16);
        let edge = stroke(&line, 110, 150, 20);
        assert!(edge > 0 && edge < 16);
        assert_eq!(stroke(&line, 112, 150, 20), 0);
        assert_eq!(stroke(&line, 100, 209, 20), 16); // round cap
        assert_eq!(stroke(&line, 100, 212, 20), 0);
        // a corner is solid all the way through
        let bend = [(100, 200), (100, 100), (200, 100)];
        for (x, y) in [(100, 100), (95, 95), (105, 105), (107, 93)] {
            assert_eq!(stroke(&bend, x, y, 20), 16, "{x} {y}");
        }
        // one point is a dot
        assert_eq!(stroke(&[(50, 50)], 55, 50, 12), 16);
        assert_eq!(stroke(&[(50, 50)], 58, 50, 12), 0);
        // far corners of the panel do not overflow
        assert_eq!(stroke(&[(0, 0), (465, 465)], 465, 0, 40), 0);
        assert_eq!(stroke(&[(0, 0), (465, 465)], 300, 300, 40), 16);
    }

    #[test]
    fn rings() {
        assert_eq!(ring(50, 0, 50, 6), 16);
        assert_eq!(ring(0, 52, 50, 6), 16);
        assert_eq!(ring(0, 0, 50, 6), 0);
        assert_eq!(ring(56, 0, 50, 6), 0);
        let e = ring(53, 0, 50, 6);
        assert!(e > 0 && e < 16);
    }

    #[test]
    fn arcs() {
        let (up, right, down, left) = ((0, -1024), (1024, 0), (0, 1024), (-1024, 0));
        // a quarter from 12 to 3 o'clock
        let q = |dx, dy| arc(dx, dy, 100, 10, up, right, false);
        assert_eq!(q(71, -71), 16);
        assert_eq!(q(0, -100), 16);
        assert_eq!(q(100, 0), 16);
        assert_eq!(q(-3, -100), 16); // round end reaches past the start
        assert_eq!(q(-8, -100), 0);
        assert_eq!(q(-71, -71), 0);
        assert_eq!(q(0, 100), 0);
        assert_eq!(q(0, 0), 0);
        // three quarters from 12 round to 9 o'clock
        let t = |dx, dy| arc(dx, dy, 100, 10, up, left, true);
        assert_eq!(t(100, 0), 16);
        assert_eq!(t(0, 100), 16);
        assert_eq!(t(-100, 0), 16);
        assert_eq!(t(-71, -71), 0);
        // half
        assert_eq!(arc(100, 0, 100, 10, up, down, false), 16);
        assert_eq!(arc(-100, 0, 100, 10, up, down, false), 0);
        // nothing swept: the two ends make one dot
        assert_eq!(arc(0, -100, 100, 10, up, up, false), 16);
        assert_eq!(arc(100, 0, 100, 10, up, up, false), 0);
        assert_eq!(arc(0, 100, 100, 10, up, up, false), 0); // nor the point opposite
    }

    #[test]
    fn stroke_bounds() {
        assert_eq!(bounds(&[(100, 100), (200, 150)], 20, 466), (88, 88, 213, 163));
        assert_eq!(bounds(&[(0, 0), (465, 465)], 20, 466), (0, 0, 466, 466));
    }
}
