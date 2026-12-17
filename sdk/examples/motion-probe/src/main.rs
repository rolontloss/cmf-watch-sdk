//! Motion test app (docs/abi-1.4.md, "Motion"; tests/test_motion_e2e.py); a canvas app, no LVGL. A ball rolls to the
//! lowest edge of the watch, below it the acceleration in mg, the turning speed in degrees per second and how often
//! the watch was shaken. The panel stays lit for a minute after the last tap. A tap turns the sensors off and on, a crown detent panics (the crash path), BUTTON returns.
#![no_std]
#![no_main]

use cmf_wp2_app::{Api, Motion, BUTTON, CROWN, MOTION, TOUCH_DOWN};

cmf_wp2_app::entry!(main);

// [accelerometer() result, gyroscope() result, MOTION events, samples, gyro runs, ax, ay, az, gx, gy, gz, shakes];
// non-zero initialiser: in .data, fresh at every launch
#[unsafe(no_mangle)]
static mut PROBE: [i32; 12] = [-1; 12];

fn put(i: usize, v: i32) {
    unsafe { (&raw mut PROBE[i]).write_volatile(v) }
}

fn get(i: usize) -> i32 {
    unsafe { (&raw const PROBE[i]).read_volatile() }
}

const WHITE: u16 = 0xFFFF;
const GREY: u16 = 0x8410;
const RED: u16 = 0xE0E4;
const CX: i16 = 233;
const CY: i16 = 185;
const TRAVEL: i32 = 105; // px at 1 g
const BALL: i16 = 24;
const SHAKE_MG: i32 = 1800;
const LIT_MS: u32 = 60_000; // tilting is no touch: the panel would go dark mid-test

struct Line {
    buf: [u8; 20],
    len: usize,
}

impl Line {
    fn new(s: &str) -> Self {
        let mut l = Line { buf: [b' '; 20], len: 0 };
        l.s(s);
        l
    }
    fn s(&mut self, s: &str) -> &mut Self {
        for &b in s.as_bytes() {
            if self.len < self.buf.len() {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
        self
    }
    /// right-aligned in `width`
    fn n(&mut self, v: i32, width: usize) -> &mut Self {
        let mut d = [b' '; 8];
        let (mut i, mut u) = (d.len(), v.unsigned_abs());
        loop {
            i -= 1;
            d[i] = b'0' + (u % 10) as u8;
            u /= 10;
            if u == 0 || i == 1 {
                break;
            }
        }
        if v < 0 {
            i -= 1;
            d[i] = b'-';
        }
        self.s(core::str::from_utf8(&d[i.min(d.len() - width)..]).unwrap_or("?"))
    }
    /// centered, 16 px a character
    fn draw(&self, api: &Api, y: i16, color: u16) {
        let s = core::str::from_utf8(&self.buf[..self.len]).unwrap_or("");
        api.text(CX - 8 * self.len as i16, y, s, color);
    }
}

fn ball(api: &Api, x: i16, y: i16) {
    for dy in -BALL..=BALL {
        let half = (i32::from(BALL * BALL - dy * dy) as u32).isqrt() as i16;
        api.rect(x - half, y + dy, (2 * half + 1) as u16, 1, RED);
    }
}

fn shake(m: &Motion, shaking: &mut bool, count: &mut i32) {
    for s in m.samples() {
        let sq: i32 = s.accel.iter().map(|&a| i32::from(a).clamp(-16000, 16000).pow(2)).sum();
        let now = sq > SHAKE_MG * SHAKE_MG;
        *count += i32::from(now && !*shaking);
        *shaking = now;
    }
}

fn draw(api: &Api, m: Option<&Motion>, message: &str, shakes: i32) {
    api.rect(0, 40, 466, 400, 0);
    let Some((m, s)) = m.and_then(|m| Some((m, m.samples().last()?))) else {
        Line::new(message).draw(api, 225, WHITE);
        api.show();
        return;
    };
    // where the ball rests with the watch level
    api.rect(CX - 34, CY, 69, 1, GREY);
    api.rect(CX, CY - 34, 1, 69, GREY);
    let px = |mg: i16| (i32::from(mg).clamp(-1000, 1000) * TRAVEL / 1000) as i16;
    // a sensor at rest measures up: the ball goes the other way on X; the screen's Y grows downwards
    ball(api, CX - px(s.accel[0]), CY + px(s.accel[1]));
    Line::new("").n(s.accel[0].into(), 5).s(" ").n(s.accel[1].into(), 5).s(" ").n(s.accel[2].into(), 5).draw(api, 325, WHITE);
    if m.gyro {
        let d = |v: i16| i32::from(v) / 10;
        Line::new("").n(d(s.gyro[0]), 5).s(" ").n(d(s.gyro[1]), 5).s(" ").n(d(s.gyro[2]), 5).draw(api, 355, WHITE);
    } else {
        Line::new("NO GYRO").draw(api, 355, GREY);
    }
    Line::new("SHAKES ").n(shakes, 1).draw(api, 390, WHITE);
    api.show();
}

fn sensors(api: &Api, on: bool) -> bool {
    put(0, api.accelerometer(on));
    put(1, api.gyroscope(on));
    get(0) == 0
}

fn main(api: &'static Api) -> i32 {
    let (mut on, mut shaking, mut shakes) = (true, false, 0);
    put(2, 0);
    put(3, 0);
    put(11, 0);
    let mut lit = api.now();
    api.keep_screen_on(true);
    draw(api, None, if sensors(api, on) { "WAITING" } else { "LOADER TOO OLD" }, 0);
    loop {
        match api.event(u32::MAX) {
            Some(e) if e.kind == MOTION => {
                if api.now().wrapping_sub(lit) > LIT_MS {
                    api.keep_screen_on(false);
                }
                let Some(m) = api.motion() else { continue };
                put(2, get(2) + 1);
                put(3, get(3) + m.samples().len() as i32);
                put(4, m.gyro.into());
                if let Some(s) = m.samples().last() {
                    for i in 0..3 {
                        put(5 + i, s.accel[i].into());
                        put(8 + i, s.gyro[i].into());
                    }
                }
                shake(&m, &mut shaking, &mut shakes);
                put(11, shakes);
                draw(api, Some(&m), "", shakes);
            }
            Some(e) if e.kind == TOUCH_DOWN => {
                on = !on;
                lit = api.now();
                api.keep_screen_on(on);
                let ok = sensors(api, on);
                draw(api, None, if !ok { "LOADER TOO OLD" } else if on { "WAITING" } else { "MOTION OFF" }, 0);
            }
            Some(e) if e.kind == CROWN => panic!("crash test"),
            Some(e) if e.kind == BUTTON => return 0,
            _ => {}
        }
    }
}
