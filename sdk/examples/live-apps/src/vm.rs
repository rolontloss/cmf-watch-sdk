//! Runs a script app's program on the watch, so a pinned copy works with the phone out of reach (pure, host-tested).
//!
//! The phone compiles the script; this is the machine its output runs on. A program body:
//!
//! ```text
//! globals u8 | funcs u8 | entry[7] (function of: top level, draw, tap, crown, tick, update, input; 0xFF none)
//! funcs x (params u8, locals u8, code offset u16)
//! numbers u8, then f64 LE each | strings u8, then (len u8, bytes) each | code
//! ```
//!
//! Code is one byte per operation, operands after it (`k`, `i`, `f`, `n`, `id` one byte; jumps i16 LE from the
//! byte after the operand):
//!
//! | | | | |
//! |-|-|-|-|
//! | 01 NUM k | 02 INT i8 | 03 INT16 | 04 STR k |
//! | 05 TRUE | 06 FALSE | 07 NULL | 08 LOADG i |
//! | 09 STOREG i | 0A LOADL i | 0B STOREL i | 0C ADD |
//! | 0D SUB | 0E MUL | 0F DIV | 10 MOD |
//! | 11 NEG | 12 NOT | 13 LT | 14 LE |
//! | 15 GT | 16 GE | 17 EQ | 18 NE |
//! | 19 JMP | 1A JF (pops) | 1B JFK (jumps keeping a falsy value, else pops) | 1C JTK |
//! | 1D POP | 1E DUP | 1F CALL f n | 20 RET |
//! | 21 SYS id n | | | |
//!
//! Stores pop. Every call and SYS leaves one value. SYS ids are the `sys` constants below; the drawing ones emit
//! the same operations the phone would send (`logic.rs`), so a script looks the same either way.

pub const GLOBALS: usize = 32;
const STACK: usize = 96;
const FRAMES: usize = 12;
const ARENA: usize = 768;
const KEYS: usize = 6;
const KEY_MAX: usize = 12;
const VALUE_MAX: usize = 40;
const STEPS: u32 = 400_000;

pub const INIT: usize = 0;
pub const DRAW: usize = 1;
pub const TAP: usize = 2;
pub const CROWN: usize = 3;
pub const TICK: usize = 4;
/// Draws over the frame that is up, without clearing it; runs when the script asks to `refresh()`
pub const UPDATE: usize = 5;
/// The phone's screen for this app sent a number and a word
pub const INPUT: usize = 6;
const ENTRIES: usize = 7;

pub mod sys {
    pub const FLOOR: u8 = 0;
    pub const CEIL: u8 = 1;
    pub const ROUND: u8 = 2;
    pub const ABS: u8 = 3;
    pub const MIN: u8 = 4;
    pub const MAX: u8 = 5;
    pub const RANDOM: u8 = 6;
    pub const STRING: u8 = 7;
    pub const NUMBER: u8 = 8;
    pub const REDRAW: u8 = 9;
    pub const BUZZ: u8 = 10;
    pub const AWAKE: u8 = 11;
    pub const EVERY: u8 = 12;
    pub const KEEP: u8 = 13;
    pub const GET: u8 = 14;
    pub const SET: u8 = 15;
    /// x y w h color
    pub const RECT: u8 = 16;
    /// text y x scale align max color
    pub const TEXT: u8 = 17;
    /// radius width color x y
    pub const RING: u8 = 18;
    /// radius width start sweep color
    pub const ARC: u8 = 19;
    /// x0 y0 ... width color
    pub const LINE: u8 = 20;
    pub const RGB: u8 = 21;
    pub const NOW: u8 = 22;
    pub const SQRT: u8 = 23;
    pub const SIN: u8 = 24;
    pub const COS: u8 = 25;
    pub const REFRESH: u8 = 26;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// The program is damaged or was built for another version
    Bad,
    /// Calls or values nested too deep
    Deep,
    /// Too much text in play at once
    Memory,
    /// One event ran too long (a loop that never ends)
    Stuck,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Val {
    Null,
    Bool(bool),
    Num(f64),
    /// Text in the program body: offset, length
    Konst(u16, u16),
    /// Text in the arena: offset, length
    Text(u16, u16),
}

pub struct Prog<'a> {
    body: &'a [u8],
    funcs: usize,
    numbers: usize,
    strings: usize,
    code: &'a [u8],
}

impl<'a> Prog<'a> {
    pub fn new(body: &'a [u8]) -> Option<Self> {
        let funcs = usize::from(*body.get(1)?);
        let numbers = 2 + ENTRIES + 4 * funcs;
        let strings = numbers + 1 + 8 * usize::from(*body.get(numbers)?);
        let mut at = strings + 1;
        for _ in 0..*body.get(strings)? {
            at += 1 + usize::from(*body.get(at)?);
        }
        let p = Prog { body, funcs, numbers, strings, code: body.get(at..)? };
        (usize::from(body[0]) <= GLOBALS).then_some(p)
    }

    /// The function behind an entry point, if the script has it.
    pub fn entry(&self, which: usize) -> Option<u8> {
        let f = *self.body.get(2 + which).filter(|_| which < ENTRIES)?;
        (usize::from(f) < self.funcs).then_some(f)
    }

    /// (params, locals, code offset)
    fn func(&self, f: u8) -> Option<(usize, usize, usize)> {
        let d = self.body.get(2 + ENTRIES + 4 * usize::from(f)..)?.get(..4)?;
        (usize::from(f) < self.funcs).then_some((d[0].into(), d[1].max(d[0]).into(), u16::from_le_bytes([d[2], d[3]]).into()))
    }

    fn number(&self, k: u8) -> Option<f64> {
        let d = self.body.get(self.numbers + 1 + 8 * usize::from(k)..)?.get(..8)?;
        (k < self.body[self.numbers]).then(|| f64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]))
    }

    fn string(&self, k: u8) -> Option<Val> {
        if k >= self.body[self.strings] {
            return None;
        }
        let mut at = self.strings + 1;
        for _ in 0..k {
            at += 1 + usize::from(self.body[at]);
        }
        Some(Val::Konst(at as u16 + 1, self.body[at].into()))
    }
}

#[derive(Clone, Copy)]
struct Key {
    k: [u8; KEY_MAX],
    kl: u8,
    v: [u8; VALUE_MAX],
    vl: u8,
}

pub struct Vm {
    g: [Val; GLOBALS],
    st: [Val; STACK],
    sp: usize,
    arena: [u8; ARENA],
    used: usize,
    keys: [Key; KEYS],
    rng: u32,
    /// Milliseconds, set by the host before a call
    pub now: f64,
    /// What the script asked for during the last call
    pub redraw: bool,
    /// It asked for its `update` to draw over the frame
    pub refresh: bool,
    pub buzz: Option<u8>,
    pub awake: Option<u8>,
    /// Milliseconds between ticks (0: none)
    pub every: u32,
    /// The stored values changed
    pub dirty: bool,
}

fn floor(v: f64) -> f64 {
    if !(v.abs() < 9.0e15) {
        return v;
    }
    let t = v as i64 as f64;
    if t > v { t - 1.0 } else { t }
}

fn sqrt(v: f64) -> f64 {
    if !(v >= 0.0) {
        return f64::NAN;
    }
    if v == 0.0 || v > 1.0e300 {
        return v;
    }
    let mut x = if v > 1.0 { v / 2.0 } else { 1.0 };
    for _ in 0..80 {
        x = (x + v / x) / 2.0;
    }
    x
}

fn sin(v: f64) -> f64 {
    use core::f64::consts::PI;
    if !(v.abs() < 1.0e9) {
        return f64::NAN;
    }
    let mut x = v - 2.0 * PI * floor(v / (2.0 * PI) + 0.5);
    if x > PI / 2.0 {
        x = PI - x;
    } else if x < -PI / 2.0 {
        x = -PI - x;
    }
    let (x2, mut term, mut sum) = (x * x, x, x);
    for n in 1..9 {
        term *= -x2 / ((2 * n) * (2 * n + 1)) as f64;
        sum += term;
    }
    sum
}

/// `v` as a script prints it: whole numbers plain, others to six places.
fn print(v: f64, out: &mut [u8; 24]) -> usize {
    let put = |out: &mut [u8; 24], n: &mut usize, s: &[u8]| {
        out[*n..*n + s.len()].copy_from_slice(s);
        *n += s.len();
    };
    let mut n = 0;
    if v.is_nan() {
        put(out, &mut n, b"NaN");
        return n;
    }
    let a = v.abs();
    if a > 9.0e15 {
        put(out, &mut n, if v < 0.0 { b"-Infinity" } else { b"Infinity" });
        return n;
    }
    let mut whole = a as u64;
    let mut part = ((a - whole as f64) * 1.0e6 + 0.5) as u64;
    if part >= 1_000_000 {
        whole += 1;
        part = 0;
    }
    if v < 0.0 && (whole > 0 || part > 0) {
        put(out, &mut n, b"-");
    }
    let mut digits = [0u8; 20];
    let mut d = 0;
    loop {
        digits[d] = b'0' + (whole % 10) as u8;
        d += 1;
        whole /= 10;
        if whole == 0 {
            break;
        }
    }
    while d > 0 {
        d -= 1;
        put(out, &mut n, &digits[d..=d]);
    }
    if part > 0 {
        put(out, &mut n, b".");
        let mut places = 6;
        while part % 10 == 0 {
            part /= 10;
            places -= 1;
        }
        for i in (0..places).rev() {
            let mut p = part;
            for _ in 0..i {
                p /= 10;
            }
            put(out, &mut n, &[b'0' + (p % 10) as u8]);
        }
    }
    n
}

fn parse(s: &[u8]) -> f64 {
    let s = core::str::from_utf8(s).unwrap_or("").trim().as_bytes();
    let (neg, s) = match s.first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if s.is_empty() {
        return if neg { f64::NAN } else { 0.0 };
    }
    let (mut v, mut scale, mut seen) = (0.0f64, 0.0f64, false);
    for &b in s {
        match b {
            b'0'..=b'9' if scale == 0.0 => v = v * 10.0 + f64::from(b - b'0'),
            b'0'..=b'9' => {
                v += f64::from(b - b'0') * scale;
                scale /= 10.0;
            }
            b'.' if scale == 0.0 => scale = 0.1,
            _ => return f64::NAN,
        }
        seen |= b != b'.';
    }
    if !seen {
        return f64::NAN;
    }
    if neg { -v } else { v }
}

fn rgb565(r: f64, g: f64, b: f64) -> u16 {
    let c = |v: f64| if v >= 255.0 { 255u16 } else if v > 0.0 { v as u16 } else { 0 };
    (c(r) >> 3) << 11 | (c(g) >> 2) << 5 | c(b) >> 3
}

fn px(v: f64) -> [u8; 2] {
    let r = floor(v + 0.5);
    (if r >= 65535.0 { 65535u16 } else if r > 0.0 { r as u16 } else { 0 }).to_le_bytes()
}

fn byte(v: f64) -> u8 {
    let r = floor(v + 0.5);
    if r >= 255.0 { 255 } else if r > 0.0 { r as u8 } else { 0 }
}

/// A direction for an ARC: the unit vector at `degrees` clockwise from 12 o'clock, times 1024.
fn direction(degrees: f64) -> [u8; 4] {
    let a = degrees * core::f64::consts::PI / 180.0;
    let (x, y) = (floor(1024.0 * sin(a) + 0.5) as i16, floor(-1024.0 * sin(a + core::f64::consts::PI / 2.0) + 0.5) as i16);
    let (x, y) = (x.to_le_bytes(), y.to_le_bytes());
    [x[0], x[1], y[0], y[1]]
}

impl Vm {
    pub const fn new() -> Self {
        Vm {
            g: [Val::Null; GLOBALS],
            st: [Val::Null; STACK],
            sp: 0,
            arena: [0; ARENA],
            used: 0,
            keys: [Key { k: [0; KEY_MAX], kl: 0, v: [0; VALUE_MAX], vl: 0 }; KEYS],
            rng: 0x2545_F491,
            now: 0.0,
            redraw: false,
            refresh: false,
            buzz: None,
            awake: None,
            every: 0,
            dirty: false,
        }
    }

    /// Back to nothing, for a new program. `seed` varies the dice.
    pub fn reset(&mut self, seed: u32) {
        // field by field: a whole new Vm would pass through the app's 8 KiB stack
        self.g.fill(Val::Null);
        self.keys.iter_mut().for_each(|k| (k.kl, k.vl) = (0, 0));
        (self.sp, self.used, self.now, self.every) = (0, 0, 0.0, 0);
        (self.redraw, self.refresh, self.buzz, self.awake, self.dirty) = (false, false, None, None, false);
        self.rng = (0x2545_F491 ^ seed) | 1;
    }

    /// The stored values, for the host to keep: (key length, key, value length, value) each.
    pub fn state(&self, out: &mut [u8]) -> usize {
        let mut n = 0;
        for key in self.keys.iter().filter(|k| k.kl > 0) {
            let (kl, vl) = (usize::from(key.kl), usize::from(key.vl));
            if n + 2 + kl + vl > out.len() {
                break;
            }
            out[n] = key.kl;
            out[n + 1..n + 1 + kl].copy_from_slice(&key.k[..kl]);
            out[n + 1 + kl] = key.vl;
            out[n + 2 + kl..n + 2 + kl + vl].copy_from_slice(&key.v[..vl]);
            n += 2 + kl + vl;
        }
        n
    }

    pub fn restore(&mut self, mut d: &[u8]) {
        for slot in 0..KEYS {
            let Some(k) = d.get(1..1 + usize::from(*d.first().unwrap_or(&0))) else { return };
            let rest = &d[1 + k.len()..];
            let Some(v) = rest.get(1..1 + usize::from(*rest.first().unwrap_or(&0))) else { return };
            if k.is_empty() || k.len() > KEY_MAX || v.len() > VALUE_MAX {
                return;
            }
            let key = &mut self.keys[slot];
            key.k[..k.len()].copy_from_slice(k);
            key.v[..v.len()].copy_from_slice(v);
            (key.kl, key.vl) = (k.len() as u8, v.len() as u8);
            d = &rest[1 + v.len()..];
        }
    }

    fn push(&mut self, v: Val) -> Result<(), Fault> {
        *self.st.get_mut(self.sp).ok_or(Fault::Deep)? = v;
        self.sp += 1;
        Ok(())
    }

    fn pop(&mut self) -> Result<Val, Fault> {
        self.sp = self.sp.checked_sub(1).ok_or(Fault::Bad)?;
        Ok(self.st[self.sp])
    }

    fn bytes<'b>(&'b self, p: &'b Prog, v: Val) -> &'b [u8] {
        match v {
            Val::Konst(at, n) => p.body.get(usize::from(at)..usize::from(at) + usize::from(n)).unwrap_or(&[]),
            Val::Text(at, n) => &self.arena[usize::from(at)..usize::from(at) + usize::from(n)],
            _ => &[],
        }
    }

    fn truthy(v: Val) -> bool {
        match v {
            Val::Null => false,
            Val::Bool(b) => b,
            Val::Num(n) => n != 0.0 && !n.is_nan(),
            Val::Konst(_, n) | Val::Text(_, n) => n > 0,
        }
    }

    fn num(&self, p: &Prog, v: Val) -> f64 {
        match v {
            Val::Null => 0.0,
            Val::Bool(b) => f64::from(u8::from(b)),
            Val::Num(n) => n,
            _ => parse(self.bytes(p, v)),
        }
    }

    /// Adds `v` as text to the arena.
    fn write(&mut self, p: &Prog, v: Val) -> Result<(), Fault> {
        let mut tmp = [0u8; 24];
        let (from, n): (Option<usize>, usize) = match v {
            Val::Text(at, n) => (Some(at.into()), n.into()),
            Val::Num(x) => (None, print(x, &mut tmp)),
            _ => (None, 0),
        };
        let s: &[u8] = match v {
            Val::Null => b"null",
            Val::Bool(true) => b"true",
            Val::Bool(false) => b"false",
            Val::Konst(..) => self.bytes(p, v),
            _ => &tmp[..n],
        };
        let len = if from.is_some() { n } else { s.len() };
        if self.used + len > ARENA {
            return Err(Fault::Memory);
        }
        match from {
            Some(at) => self.arena.copy_within(at..at + len, self.used),
            None => {
                // `s` may borrow the program, never the arena
                let mut copy = [0u8; 255];
                copy[..len].copy_from_slice(s);
                self.arena[self.used..self.used + len].copy_from_slice(&copy[..len]);
            }
        }
        self.used += len;
        Ok(())
    }

    fn string(&mut self, p: &Prog, v: Val) -> Result<Val, Fault> {
        if matches!(v, Val::Konst(..) | Val::Text(..)) {
            return Ok(v);
        }
        let at = self.used;
        self.write(p, v)?;
        Ok(Val::Text(at as u16, (self.used - at) as u16))
    }

    /// Keeps only the text the globals still point at. Only with an empty stack.
    fn tidy(&mut self) {
        if self.used < ARENA / 2 {
            return;
        }
        let (mut tmp, mut n) = ([0u8; ARENA], 0);
        for v in self.g.iter_mut() {
            if let Val::Text(at, len) = *v {
                let (at, len) = (usize::from(at), usize::from(len));
                tmp[n..n + len].copy_from_slice(&self.arena[at..at + len]);
                *v = Val::Text(n as u16, len as u16);
                n += len;
            }
        }
        self.arena[..n].copy_from_slice(&tmp[..n]);
        self.used = n;
    }

    fn color(&self, p: &Prog, v: Val) -> [u8; 2] {
        let c = match v {
            Val::Num(n) => if n >= 0.0 && n <= 65535.0 { n as u16 } else { 0xFFFF },
            _ => match self.bytes(p, v) {
                b"black" => 0,
                b"dim" => rgb565(140.0, 142.0, 140.0),
                b"orange" => rgb565(255.0, 150.0, 40.0),
                b"sage" => rgb565(125.0, 152.0, 142.0),
                b"track" => rgb565(34.0, 34.0, 34.0),
                b"chip" => rgb565(44.0, 42.0, 44.0),
                _ => 0xFFFF,
            },
        };
        c.to_le_bytes()
    }

    fn sys(&mut self, p: &Prog, id: u8, argc: usize, draw: &mut dyn FnMut(&[u8])) -> Result<Val, Fault> {
        let base = self.sp.checked_sub(argc).ok_or(Fault::Bad)?;
        let arg = |vm: &Vm, i: usize| if i < argc { vm.st[base + i] } else { Val::Null };
        let n = |vm: &Vm, i: usize| vm.num(p, arg(vm, i));
        // a coordinate left out is the centre
        let at = |vm: &Vm, i: usize| if arg(vm, i) == Val::Null { 233.0 } else { n(vm, i) };
        let mut op = [0u8; 128];
        let out = match id {
            sys::FLOOR => Val::Num(floor(n(self, 0))),
            sys::CEIL => Val::Num(-floor(-n(self, 0))),
            sys::ROUND => Val::Num(floor(n(self, 0) + 0.5)),
            sys::ABS => Val::Num(n(self, 0).abs()),
            sys::MIN | sys::MAX => {
                let mut best = if id == sys::MIN { f64::INFINITY } else { f64::NEG_INFINITY };
                for i in 0..argc {
                    let v = n(self, i);
                    if v.is_nan() || (id == sys::MIN && v < best) || (id == sys::MAX && v > best) {
                        best = v;
                    }
                    if v.is_nan() {
                        break;
                    }
                }
                Val::Num(best)
            }
            sys::RANDOM => {
                self.rng ^= self.rng << 13;
                self.rng ^= self.rng >> 17;
                self.rng ^= self.rng << 5;
                Val::Num(f64::from(self.rng >> 8) / 16_777_216.0)
            }
            sys::STRING => self.string(p, arg(self, 0))?,
            sys::NUMBER => Val::Num(n(self, 0)),
            sys::REDRAW => {
                self.redraw = true;
                Val::Null
            }
            sys::REFRESH => {
                self.refresh = true;
                Val::Null
            }
            sys::BUZZ => {
                self.buzz = Some(match self.bytes(p, arg(self, 0)) {
                    b"double" => 1,
                    b"alert" => 2,
                    b"done" => 3,
                    _ => 0,
                });
                Val::Null
            }
            sys::AWAKE => {
                self.awake = Some(byte(n(self, 0)).min(60));
                Val::Null
            }
            sys::EVERY => {
                let s = n(self, 0);
                self.every = if s > 0.0 { (s.clamp(1.0, 3600.0) * 1000.0) as u32 } else { 0 };
                Val::Null
            }
            sys::GET => {
                let key = self.bytes(p, arg(self, 0));
                match self.keys.iter().position(|k| k.kl > 0 && &k.k[..usize::from(k.kl)] == key) {
                    Some(i) => {
                        let len = usize::from(self.keys[i].vl);
                        if self.used + len > ARENA {
                            return Err(Fault::Memory);
                        }
                        let v = self.keys[i].v;
                        self.arena[self.used..self.used + len].copy_from_slice(&v[..len]);
                        self.used += len;
                        Val::Text((self.used - len) as u16, len as u16)
                    }
                    None => Val::Null,
                }
            }
            sys::SET => {
                let value = self.string(p, arg(self, 1))?;
                let (mut k, mut v) = ([0u8; KEY_MAX], [0u8; VALUE_MAX]);
                let (key, value) = (self.bytes(p, arg(self, 0)), self.bytes(p, value));
                let (kl, vl) = (key.len(), value.len());
                if kl > 0 && kl <= KEY_MAX && vl <= VALUE_MAX {
                    k[..kl].copy_from_slice(key);
                    v[..vl].copy_from_slice(value);
                    let slot = self.keys.iter().position(|e| e.kl as usize == kl && e.k[..kl] == k[..kl]);
                    if let Some(i) = slot.or_else(|| self.keys.iter().position(|e| e.kl == 0)) {
                        let fresh = Key { k, kl: kl as u8, v, vl: vl as u8 };
                        self.dirty |= self.keys[i].kl != fresh.kl || self.keys[i].vl != fresh.vl || self.keys[i].v != fresh.v;
                        self.keys[i] = fresh;
                    }
                }
                Val::Null
            }
            sys::RECT => {
                op[0] = 2;
                for i in 0..4 {
                    op[1 + 2 * i..3 + 2 * i].copy_from_slice(&px(n(self, i)));
                }
                op[9..11].copy_from_slice(&self.color(p, arg(self, 4)));
                draw(&op[..11]);
                Val::Null
            }
            sys::TEXT => {
                let text = self.string(p, arg(self, 0))?;
                let mut t = self.bytes(p, text);
                while t.len() > 96 || core::str::from_utf8(t).is_err() {
                    t = &t[..t.len() - 1];
                }
                let align = match self.bytes(p, arg(self, 4)) {
                    b"left" => 0,
                    b"right" => 2,
                    _ => 1,
                };
                op[0] = 3;
                op[1..3].copy_from_slice(&px(at(self, 2)));
                op[3..5].copy_from_slice(&px(n(self, 1)));
                op[5] = byte(n(self, 3)).max(1);
                op[6] = align;
                op[7..9].copy_from_slice(&px(n(self, 5)));
                op[9..11].copy_from_slice(&self.color(p, arg(self, 6)));
                op[11] = t.len() as u8;
                op[12..12 + t.len()].copy_from_slice(t);
                draw(&op[..12 + t.len()]);
                Val::Null
            }
            sys::RING | sys::ARC => {
                let arc = id == sys::ARC;
                let (start, sweep) = (n(self, 2), n(self, 3));
                let (x, y) = if arc { (233.0, 233.0) } else { (at(self, 3), at(self, 4)) };
                op[1..3].copy_from_slice(&px(x));
                op[3..5].copy_from_slice(&px(y));
                op[5..7].copy_from_slice(&px(n(self, 0)));
                op[7] = byte(n(self, 1));
                op[8..10].copy_from_slice(&self.color(p, arg(self, if arc { 4 } else { 2 })));
                if arc && sweep < 359.5 {
                    op[0] = 9;
                    op[10..14].copy_from_slice(&direction(start));
                    op[14..18].copy_from_slice(&direction(start + sweep.max(0.0)));
                    op[18] = u8::from(sweep > 180.0);
                    draw(&op[..19]);
                } else {
                    op[0] = 5;
                    draw(&op[..10]);
                }
                Val::Null
            }
            sys::LINE if argc >= 4 => {
                let points = ((argc - 2) / 2).min(16);
                op[0] = 4;
                op[1] = byte(n(self, argc - 2));
                op[2..4].copy_from_slice(&self.color(p, arg(self, argc - 1)));
                op[4] = points as u8;
                for i in 0..2 * points {
                    op[5 + 2 * i..7 + 2 * i].copy_from_slice(&px(n(self, i)));
                }
                draw(&op[..5 + 4 * points]);
                Val::Null
            }
            sys::RGB => Val::Num(f64::from(rgb565(n(self, 0), n(self, 1), n(self, 2)))),
            sys::NOW => Val::Num(self.now),
            sys::SQRT => Val::Num(sqrt(n(self, 0))),
            sys::SIN => Val::Num(sin(n(self, 0))),
            sys::COS => Val::Num(sin(n(self, 0) + core::f64::consts::PI / 2.0)),
            _ => Val::Null,
        };
        self.sp = base;
        Ok(out)
    }

    /// Runs one of the script's entry points (`INIT`, `DRAW`, ...) with number arguments. Drawing goes to `draw`
    /// as operations in the phone's format. A script without that entry point does nothing.
    /// `text`, if any, follows the numbers as one more argument.
    pub fn call(&mut self, p: &Prog, which: usize, args: &[f64], text: Option<&[u8]>, draw: &mut dyn FnMut(&[u8])) -> Result<(), Fault> {
        let Some(f) = p.entry(which) else { return Ok(()) };
        self.sp = 0;
        self.tidy();
        for &a in args {
            self.push(Val::Num(a))?;
        }
        if let Some(t) = text {
            let at = self.used;
            self.arena.get_mut(at..at + t.len()).ok_or(Fault::Memory)?.copy_from_slice(t);
            self.used += t.len();
            self.push(Val::Text(at as u16, t.len() as u16))?;
        }
        let r = self.run(p, f, args.len() + usize::from(text.is_some()), draw);
        self.sp = 0;
        r
    }

    fn enter(&mut self, p: &Prog, f: u8, argc: usize) -> Result<(usize, usize), Fault> {
        let (params, locals, at) = p.func(f).ok_or(Fault::Bad)?;
        if argc > params {
            self.sp -= argc - params;
        }
        for _ in argc.min(params)..locals {
            self.push(Val::Null)?;
        }
        Ok((at, self.sp - locals))
    }

    fn run(&mut self, p: &Prog, f: u8, argc: usize, draw: &mut dyn FnMut(&[u8])) -> Result<(), Fault> {
        let code = p.code;
        let mut frames = [(0usize, 0usize); FRAMES];
        let mut depth = 0;
        let (mut pc, mut base) = self.enter(p, f, argc)?;
        let mut steps = 0u32;
        loop {
            steps += 1;
            if steps > STEPS {
                return Err(Fault::Stuck);
            }
            let op = *code.get(pc).ok_or(Fault::Bad)?;
            let a = code.get(pc + 1).copied().unwrap_or(0);
            let b = code.get(pc + 2).copied().unwrap_or(0);
            let wide = i16::from_le_bytes([a, b]);
            let jump = (pc as isize + 3 + wide as isize) as usize;
            pc += 1;
            match op {
                0x01 => (self.push(Val::Num(p.number(a).ok_or(Fault::Bad)?))?, pc += 1).1,
                0x02 => (self.push(Val::Num(f64::from(a as i8)))?, pc += 1).1,
                0x03 => (self.push(Val::Num(f64::from(wide)))?, pc += 2).1,
                0x04 => (self.push(p.string(a).ok_or(Fault::Bad)?)?, pc += 1).1,
                0x05 => self.push(Val::Bool(true))?,
                0x06 => self.push(Val::Bool(false))?,
                0x07 => self.push(Val::Null)?,
                0x08 => (self.push(*self.g.get(usize::from(a)).ok_or(Fault::Bad)?)?, pc += 1).1,
                0x09 => (*self.g.get_mut(usize::from(a)).ok_or(Fault::Bad)? = self.pop()?, pc += 1).1,
                0x0A => (self.push(*self.st.get(base + usize::from(a)).ok_or(Fault::Bad)?)?, pc += 1).1,
                0x0B => (*self.st.get_mut(base + usize::from(a)).ok_or(Fault::Bad)? = self.pop()?, pc += 1).1,
                0x0C..=0x10 | 0x13..=0x18 => {
                    let (r, l) = (self.pop()?, self.pop()?);
                    let text = |v: Val| matches!(v, Val::Konst(..) | Val::Text(..));
                    let out = if op == 0x0C && (text(l) || text(r)) {
                        let at = self.used;
                        self.write(p, l)?;
                        self.write(p, r)?;
                        Val::Text(at as u16, (self.used - at) as u16)
                    } else if op >= 0x13 && text(l) && text(r) {
                        let o = self.bytes(p, l).cmp(self.bytes(p, r));
                        Val::Bool(match op {
                            0x13 => o.is_lt(),
                            0x14 => o.is_le(),
                            0x15 => o.is_gt(),
                            0x16 => o.is_ge(),
                            0x17 => o.is_eq(),
                            _ => o.is_ne(),
                        })
                    } else if op >= 0x17 {
                        let same = match (l, r) {
                            (Val::Num(x), Val::Num(y)) => x == y,
                            (Val::Bool(x), Val::Bool(y)) => x == y,
                            (Val::Null, Val::Null) => true,
                            _ => false,
                        };
                        Val::Bool(same == (op == 0x17))
                    } else {
                        let (x, y) = (self.num(p, l), self.num(p, r));
                        match op {
                            0x0C => Val::Num(x + y),
                            0x0D => Val::Num(x - y),
                            0x0E => Val::Num(x * y),
                            0x0F => Val::Num(x / y),
                            0x10 => Val::Num(if y == 0.0 || !(x / y).is_finite() { f64::NAN } else { x - y * ((x / y) as i64 as f64) }),
                            0x13 => Val::Bool(x < y),
                            0x14 => Val::Bool(x <= y),
                            0x15 => Val::Bool(x > y),
                            _ => Val::Bool(x >= y),
                        }
                    };
                    self.push(out)?;
                }
                0x11 => {
                    let v = self.pop()?;
                    self.push(Val::Num(-self.num(p, v)))?;
                }
                0x12 => {
                    let v = self.pop()?;
                    self.push(Val::Bool(!Self::truthy(v)))?;
                }
                0x19 => pc = jump,
                0x1A => pc = if Self::truthy(self.pop()?) { pc + 2 } else { jump },
                0x1B | 0x1C => {
                    let top = *self.st.get(self.sp.wrapping_sub(1)).ok_or(Fault::Bad)?;
                    if Self::truthy(top) == (op == 0x1C) {
                        pc = jump;
                    } else {
                        self.sp -= 1;
                        pc += 2;
                    }
                }
                0x1D => {
                    self.pop()?;
                }
                0x1E => {
                    let top = *self.st.get(self.sp.wrapping_sub(1)).ok_or(Fault::Bad)?;
                    self.push(top)?;
                }
                0x1F => {
                    if usize::from(b) > self.sp {
                        return Err(Fault::Bad);
                    }
                    *frames.get_mut(depth).ok_or(Fault::Deep)? = (pc + 2, base);
                    depth += 1;
                    (pc, base) = self.enter(p, a, b.into())?;
                }
                0x20 => {
                    let v = self.pop()?;
                    self.sp = base;
                    if depth == 0 {
                        return Ok(());
                    }
                    depth -= 1;
                    (pc, base) = frames[depth];
                    self.push(v)?;
                }
                0x21 => {
                    let v = self.sys(p, a, b.into(), draw)?;
                    self.push(v)?;
                    pc += 2;
                }
                _ => return Err(Fault::Bad),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One function as the top level, with these numbers and strings.
    fn body(numbers: &[f64], strings: &[&str], code: &[u8]) -> Vec<u8> {
        let mut b = vec![2, 1, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, numbers.len() as u8];
        b.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        b.push(strings.len() as u8);
        for s in strings {
            b.push(s.len() as u8);
            b.extend(s.bytes());
        }
        b.extend(code);
        b
    }

    fn run(numbers: &[f64], strings: &[&str], code: &[u8]) -> (Vm, Vec<Vec<u8>>) {
        let b = body(numbers, strings, code);
        let p = Prog::new(&b).unwrap();
        let (mut vm, mut drawn) = (Vm::new(), Vec::new());
        vm.call(&p, INIT, &[], None, &mut |op| drawn.push(op.to_vec())).unwrap();
        (vm, drawn)
    }

    #[test]
    fn arithmetic_text_and_drawing() {
        // text("n=" + (7 * 6 - 0.5), 100)
        let (_, drawn) = run(&[0.5], &["n="], &[4, 0, 2, 7, 2, 6, 0x0E, 1, 0, 0x0D, 0x0C, 2, 100, 0x21, sys::TEXT, 2, 7, 0x20]);
        assert_eq!(drawn.len(), 1);
        assert_eq!(&drawn[0][..12], &[3, 233, 0, 100, 0, 1, 1, 0, 0, 0xFF, 0xFF, 6]);
        assert_eq!(&drawn[0][12..], b"n=41.5");
    }

    #[test]
    fn loops_and_globals() {
        // g0 = 0; g1 = 0; while (g1 < 10) { g0 = g0 + g1; g1 = g1 + 1 }
        let code = [
            2, 0, 9, 0, 2, 0, 9, 1, // 0..8
            8, 1, 2, 10, 0x13, 0x1A, 15, 0, // 8..16: jump to 31 when false
            8, 0, 8, 1, 0x0C, 9, 0, 8, 1, 2, 1, 0x0C, 9, 1, // 16..30
            0x19, (-25i8) as u8, 0xFF, // 30..33 back to 8
            7, 0x20,
        ];
        // the forward jump lands on the NULL at 33: 13 + 3 + 17
        let mut code = code.to_vec();
        code[14] = 17;
        let (vm, _) = run(&[], &[], &code);
        assert_eq!(vm.g[0], Val::Num(45.0));
    }

    #[test]
    fn stored_values_survive() {
        // store.set("sides", String(12)); g0 = Number(store.get("sides")) + 1
        let code = [4, 0, 2, 12, 0x21, sys::STRING, 1, 0x21, sys::SET, 2, 0x1D, 4, 0, 0x21, sys::GET, 1, 0x21, sys::NUMBER, 1, 2, 1, 0x0C, 9, 0, 7, 0x20];
        let (vm, _) = run(&[], &["sides"], &code);
        assert_eq!(vm.g[0], Val::Num(13.0));
        assert!(vm.dirty);
        let mut kept = [0u8; 64];
        let n = vm.state(&mut kept);
        assert_eq!(&kept[..n], b"\x05sides\x0212");
        let mut again = Vm::new();
        again.restore(&kept[..n]);
        let mut out = [0u8; 64];
        assert_eq!(again.state(&mut out), n);
    }

    #[test]
    fn printing_and_maths() {
        let mut out = [0u8; 24];
        for (v, s) in [(0.0, "0"), (-3.0, "-3"), (41.5, "41.5"), (0.1 + 0.2, "0.3"), (1.0e6, "1000000"), (2.999_999_9, "3"), (-0.25, "-0.25")] {
            let n = print(v, &mut out);
            assert_eq!(core::str::from_utf8(&out[..n]).unwrap(), s);
        }
        assert_eq!(floor(-0.5), -1.0);
        assert_eq!(floor(2.0), 2.0);
        assert!((sqrt(2.0) - 1.414_213_562).abs() < 1e-8);
        assert!((sin(1.0) - 0.841_470_984_8).abs() < 1e-9);
        assert!((sin(100.0) + 0.506_365_641_1).abs() < 1e-9);
        assert_eq!(direction(90.0), [0, 4, 0, 0]);
        assert_eq!(direction(0.0), [0, 0, 0, 0xFC]);
        assert_eq!(parse(b" 12.5 "), 12.5);
        assert!(parse(b"x").is_nan());
    }

    /// A counter and a tea timer, as compiled programs.
    const TALLY: &[u8] = &[1,6,0,1,3,4,255,255,5,0,0,0,0,1,1,17,0,1,1,55,0,2,2,100,0,1,1,108,0,2,2,116,0,0,5,5,99,111,117,110,116,5,84,97,108,108,121,3,100,105,109,4,116,105,99,107,5,99,108,101,97,114,4,0,33,14,1,28,2,0,2,0,33,8,1,9,0,7,32,8,0,33,7,1,3,150,0,7,2,6,7,2,0,7,33,17,7,29,4,1,3,64,1,7,2,2,7,2,0,4,2,33,17,7,29,7,32,8,0,10,0,12,2,0,33,5,2,30,9,0,29,4,0,8,0,33,7,1,33,15,2,29,10,0,2,0,21,26,6,0,4,3,33,10,1,29,33,9,0,29,7,32,2,1,31,2,1,29,7,32,10,0,31,2,1,29,7,32,10,1,4,4,23,26,10,0,8,0,17,31,2,1,29,25,6,0,10,0,31,2,1,29,7,32];
    const STEEP: &[u8] = &[5,12,0,3,9,10,6,4,11,0,0,0,0,1,2,41,0,0,0,81,0,1,1,101,0,1,1,244,0,0,0,58,1,0,0,71,1,0,0,132,1,1,1,192,1,2,2,236,1,1,1,242,1,2,2,6,2,0,18,5,116,111,116,97,108,3,116,101,97,0,1,58,1,48,5,116,114,97,99,107,4,115,97,103,101,5,83,116,101,101,112,4,68,111,110,101,8,83,116,101,101,112,105,110,103,6,80,97,117,115,101,100,5,119,104,105,116,101,3,100,105,109,5,98,108,97,99,107,5,97,108,101,114,116,6,116,111,103,103,108,101,5,114,101,115,101,116,6,108,101,110,103,116,104,4,0,33,14,1,28,3,0,3,240,0,33,8,1,9,0,8,0,9,1,6,9,2,2,0,9,3,4,1,33,14,1,28,2,0,4,2,9,4,7,32,10,0,2,60,16,11,1,10,0,2,60,15,33,0,1,4,3,12,10,1,2,10,19,26,5,0,4,4,25,2,0,4,2,12,10,1,12,32,7,32,3,104,1,2,1,8,1,8,0,2,1,33,5,2,15,13,14,32,7,32,3,190,0,2,14,4,5,7,7,33,18,5,29,3,190,0,2,14,2,0,31,2,0,4,6,33,19,5,29,8,4,4,2,23,26,5,0,4,7,25,2,0,8,4,2,122,7,2,2,7,3,44,1,7,33,17,7,29,8,1,31,1,1,3,186,0,7,2,4,7,2,0,7,33,17,7,29,8,1,2,0,23,26,5,0,4,8,25,12,0,8,2,26,5,0,4,9,25,2,0,4,10,3,44,1,7,2,2,7,2,0,8,1,2,0,23,26,5,0,4,11,25,2,0,4,12,33,17,7,29,8,2,26,6,0,2,5,33,11,1,29,7,32,2,73,3,180,0,3,64,1,2,92,4,13,33,16,5,29,8,1,31,1,1,3,186,0,7,2,4,7,2,0,7,33,17,7,29,8,1,2,5,16,2,0,23,26,16,0,3,190,0,2,14,2,0,31,2,0,4,6,33,19,5,29,2,5,33,11,1,29,7,32,6,30,9,2,29,2,0,33,12,1,29,7,32,8,2,18,26,2,0,7,32,8,3,33,22,0,13,3,232,3,15,33,1,1,2,0,33,5,2,30,9,1,29,8,1,2,0,23,26,17,0,31,5,0,29,4,14,33,10,1,29,33,9,0,29,25,4,0,33,26,0,29,7,32,8,1,2,0,23,26,9,0,8,0,30,9,1,29,25,37,0,8,2,26,7,0,31,5,0,29,25,25,0,5,30,9,2,29,33,22,0,8,1,3,232,3,14,12,30,9,3,29,2,1,33,12,1,29,33,9,0,29,7,32,31,5,0,29,10,0,2,15,33,5,2,3,16,14,33,4,2,30,9,0,29,8,0,30,9,1,29,4,0,8,0,33,7,1,33,15,2,29,33,9,0,29,7,32,31,7,0,29,7,32,8,2,18,26,12,0,8,0,10,0,2,15,14,12,31,8,1,29,7,32,10,1,4,15,23,26,7,0,31,7,0,29,25,53,0,10,1,4,16,23,26,17,0,31,5,0,29,8,0,30,9,1,29,33,9,0,29,25,28,0,10,1,4,17,24,26,14,0,10,1,30,9,4,29,4,1,8,4,33,15,2,29,10,0,31,8,1,29,7,32];

    fn texts(drawn: &[Vec<u8>]) -> Vec<String> {
        drawn.iter().filter(|d| d[0] == 3).map(|d| String::from_utf8_lossy(&d[12..]).into_owned()).collect()
    }

    #[test]
    fn the_tally_script() {
        let p = Prog::new(TALLY).unwrap();
        let (mut vm, mut drawn) = (Vm::new(), Vec::new());
        vm.call(&p, INIT, &[], None, &mut |_| {}).unwrap();
        for _ in 0..3 {
            vm.call(&p, TAP, &[10.0, 10.0], None, &mut |_| {}).unwrap();
        }
        vm.call(&p, CROWN, &[-1.0], None, &mut |_| {}).unwrap();
        vm.call(&p, DRAW, &[], None, &mut |op| drawn.push(op.to_vec())).unwrap();
        assert_eq!(texts(&drawn), ["2", "Tally"]);
        assert!(vm.redraw && vm.dirty && vm.buzz == Some(0));
        vm.call(&p, INPUT, &[5.0], Some(b""), &mut |_| {}).unwrap();
        vm.call(&p, INPUT, &[0.0], Some(b"clear"), &mut |_| {}).unwrap();
        drawn.clear();
        vm.call(&p, DRAW, &[], None, &mut |op| drawn.push(op.to_vec())).unwrap();
        assert_eq!(texts(&drawn), ["0", "Tally"]);
    }

    #[test]
    fn the_steep_script() {
        let p = Prog::new(STEEP).unwrap();
        let (mut vm, mut drawn) = (Vm::new(), Vec::new());
        vm.call(&p, INIT, &[], None, &mut |_| {}).unwrap();
        vm.call(&p, INPUT, &[20.0], Some(b"Jasmine"), &mut |_| {}).unwrap();
        vm.now = 1000.0;
        vm.call(&p, TAP, &[1.0, 1.0], None, &mut |_| {}).unwrap();
        assert_eq!(vm.every, 1000);
        vm.now = 7000.0;
        vm.call(&p, TICK, &[], None, &mut |_| {}).unwrap();
        assert!(vm.refresh);
        vm.call(&p, UPDATE, &[], None, &mut |op| drawn.push(op.to_vec())).unwrap();
        assert_eq!(texts(&drawn), ["0:14"]);
        vm.now = 21_000.0;
        vm.call(&p, TICK, &[], None, &mut |_| {}).unwrap();
        assert_eq!((vm.every, vm.buzz), (0, Some(2)));
        drawn.clear();
        vm.call(&p, DRAW, &[], None, &mut |op| drawn.push(op.to_vec())).unwrap();
        assert_eq!(texts(&drawn), ["Jasmine", "0:00", "Done"]);
        let mut kept = [0u8; 128];
        let n = vm.state(&mut kept);
        assert_eq!(&kept[..n], b"\x03tea\x07Jasmine\x05total\x0220");
    }

    #[test]
    fn a_loop_that_never_ends_stops() {
        let b = body(&[], &[], &[0x19, (-3i8) as u8, 0xFF]);
        let p = Prog::new(&b).unwrap();
        assert_eq!(Vm::new().call(&p, INIT, &[], None, &mut |_| {}), Err(Fault::Stuck));
        assert!(Prog::new(&[1, 2]).is_none());
    }
}
