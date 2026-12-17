// A screen for apps that live on the phone: it draws what the phone sends and reports taps and the crown.
// wp2_sim: the same device code runs in the host simulator.
#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod logic;
#[cfg_attr(not(any(target_os = "none", wp2_sim)), allow(dead_code))]
mod vm;

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use crate::logic::{self, Load, Op, MAGIC, PATH_MAX, VERSION};
    use crate::vm::{self, Prog, Vm};
    use cmf_wp2_app::{Api, BUTTON, CROWN, MESSAGE, MSG_MAX, PAUSE, RESUME, TOUCH_DOWN};
    use cmf_wp2_ui::color::Rgb;
    use cmf_wp2_ui::haptic::{self, Motor};
    use cmf_wp2_ui::{draw, font, Surface, C, SIZE};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const HELLO_MS: u32 = 3000; // repeat the hello until the phone answers
    const DIM: u16 = 0x8C71;

    fn after(now: u32, t: u32) -> bool {
        (now.wrapping_sub(t) as i32) >= 0
    }

    /// Draws through it at `k` times the size from (`x`, `y`): the kit's 20 px Inter, larger.
    struct Scaled<'a, S: Surface> {
        s: &'a mut S,
        x: i32,
        y: i32,
        k: i32,
    }

    impl<S: Surface> Surface for Scaled<'_, S> {
        fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
            self.s.rect(self.x + x * self.k, self.y + y * self.k, w * self.k, h * self.k, c);
        }

        fn text(&mut self, _: i32, _: i32, _: &str, _: u16) {}
    }

    /// The 17 shades of an edge pixel of colour `c` on black.
    fn shades(c: u16) -> [u16; 17] {
        let mut shade = [0u16; 17];
        for (i, v) in shade.iter_mut().enumerate() {
            *v = Rgb(0, 0, 0).mix(Rgb::from565(c), i as i32 * 64).rgb565();
        }
        shade[16] = c;
        shade
    }

    fn text(s: &mut impl Surface, x: i32, y: i32, k: i32, align: u8, max: i32, c: u16, t: &str) {
        let limit = if max > 0 { max / k } else { i32::MAX / 8 };
        let (shown, cut) = font::clip(t, limit);
        let w = if cut { max } else { font::width(shown) * k };
        let left = match align {
            1 => x - w / 2,
            2 => x - w,
            _ => x,
        };
        let mut big = Scaled { s, x: left, y, k };
        font::fitted(&mut big, 0, 0, t, limit, c);
    }

    fn path(s: &mut impl Surface, w: i32, c: u16, raw: &[u8]) {
        let mut pts = [(0, 0); PATH_MAX];
        let n = logic::points(raw, &mut pts);
        if n == 0 || w == 0 {
            return;
        }
        let (pts, shade) = (&pts[..n], shades(c));
        let (x0, y0, x1, y1) = logic::bounds(pts, w, SIZE);
        for y in y0..y1 {
            let mut run = draw::Run::new(&mut *s, y, false);
            for x in x0..x1 {
                let v = logic::stroke(pts, x, y, w);
                if v > 0 {
                    run.put(x, 1, shade[v as usize]);
                }
            }
        }
    }

    /// A ring or part of one: `cover` gives each pixel's share, from its offset to the centre.
    fn round(s: &mut impl Surface, cx: i32, cy: i32, r: i32, w: i32, c: u16, cover: impl Fn(i32, i32) -> i32) {
        let (shade, reach) = (shades(c), r + w / 2 + 2);
        for y in (cy - reach).max(0)..(cy + reach + 1).min(SIZE) {
            let mut run = draw::Run::new(&mut *s, y, false);
            for x in (cx - reach).max(0)..(cx + reach + 1).min(SIZE) {
                let v = cover(x - cx, y - cy);
                if v > 0 {
                    run.put(x, 1, shade[v as usize]);
                }
            }
        }
    }

    fn waiting(api: &'static Api) {
        let mut s = api;
        Surface::rect(&mut s, 0, 0, SIZE, SIZE, 0);
        font::centre(&mut s, C, C - font::HEIGHT / 2, "Waiting for phone", DIM);
        api.show();
    }

    /// The last frame the phone asked to keep: messages, each behind its length. Shown when the app opens, so
    /// it is there with the phone out of reach.
    static mut FRAME: [u8; cmf_wp2_app::STORE_MAX] = [0; cmf_wp2_app::STORE_MAX];

    /// A stored program is `P 1 hash:u32 len:u16`, the program, then the values its script stored.
    const HEAD: usize = 8;
    static mut VM: Vm = Vm::new();

    /// The program in a stored blob.
    fn program(blob: &[u8]) -> Option<&[u8]> {
        let len = usize::from(u16::from_le_bytes([*blob.get(6)?, *blob.get(7)?]));
        let body = blob.get(HEAD..HEAD + len)?;
        (blob[0] == b'P' && blob[1] == 1 && blob[2..6] == logic::fnv(body).to_le_bytes()).then_some(body)
    }

    /// What running a script entry point asks of the device.
    struct Local {
        /// When the script next wants a tick
        tick: Option<u32>,
        failed: bool,
    }

    impl Local {
        /// Runs entry point `which`; then draws a new frame if the script asked for one (or `show` says so),
        /// buzzes, holds the screen and stores changed values.
        fn step(&mut self, api: &'static Api, motor: &mut Motor, awake: &mut Option<u32>, which: usize, args: &[f64], text: Option<&[u8]>, show: bool) {
            let frame = unsafe { &mut *core::ptr::addr_of_mut!(FRAME) };
            let vm = unsafe { &mut *core::ptr::addr_of_mut!(VM) };
            let Some(body) = program(frame) else { return };
            let (len, Some(p)) = (body.len(), Prog::new(body)) else { return };
            let mut paint_all = |d: &[u8]| logic::raw(d).for_each(|op| paint(api, &op));
            vm.now = f64::from(api.now());
            // `which` past the entry points: only draw
            let mut r = if self.failed || which == usize::MAX { Ok(()) } else { vm.call(&p, which, args, text, &mut paint_all) };
            if r.is_ok() && !self.failed && (show || core::mem::take(&mut vm.redraw)) {
                let mut s = api;
                Surface::rect(&mut s, 0, 0, SIZE, SIZE, 0);
                r = vm.call(&p, vm::DRAW, &[], None, &mut paint_all);
                (vm.redraw, vm.refresh) = (false, false);
                api.show();
            } else if r.is_ok() && !self.failed && core::mem::take(&mut vm.refresh) {
                // over the frame that is up: a full frame every second is more than the panel keeps up with
                r = vm.call(&p, vm::UPDATE, &[], None, &mut paint_all);
                api.show();
            }
            if r.is_err() {
                self.failed = true;
                let mut s = api;
                Surface::rect(&mut s, 0, 0, SIZE, SIZE, 0);
                font::centre(&mut s, C, C - font::HEIGHT / 2, "This app hit an error", DIM);
                api.show();
            }
            if let Some(kind) = vm.buzz.take() {
                motor.play([haptic::TICK, haptic::DOUBLE, haptic::ALERT, haptic::DONE][usize::from(kind.min(3))]);
            }
            match vm.awake.take() {
                Some(0) => {
                    api.keep_screen_on(false);
                    *awake = None;
                }
                Some(secs) => {
                    api.keep_screen_on(true);
                    *awake = Some(api.now().wrapping_add(u32::from(secs) * 1000));
                }
                None => {}
            }
            self.tick = match (vm.every, self.tick) {
                (0, _) => None,
                (ms, None) => Some(api.now().wrapping_add(ms)),
                (_, t) => t,
            };
            if core::mem::take(&mut vm.dirty) {
                let n = vm.state(&mut frame[HEAD + len..]);
                api.save(&frame[..HEAD + len + n]);
                Self::report(api, &frame[HEAD + len..HEAD + len + n]);
            }
        }

        /// Tells the phone the stored values, one message each.
        fn report(api: &Api, mut state: &[u8]) {
            let mut m = [0u8; MSG_MAX];
            m[..3].copy_from_slice(&[MAGIC[0], MAGIC[1], b'S']);
            while state.len() >= 2 {
                let n = 2 + usize::from(state[0]) + usize::from(*state.get(1 + usize::from(state[0])).unwrap_or(&0));
                let Some(entry) = state.get(..n) else { return };
                m[3..3 + n].copy_from_slice(entry);
                api.send(&m[..3 + n]);
                state = &state[n..];
            }
        }

        /// Starts the stored program from the top. None when the blob holds no program.
        fn start(api: &'static Api, motor: &mut Motor, awake: &mut Option<u32>) -> Option<Local> {
            let frame = unsafe { &mut *core::ptr::addr_of_mut!(FRAME) };
            let vm = unsafe { &mut *core::ptr::addr_of_mut!(VM) };
            let had = api.load(frame).max(0) as usize;
            let len = program(&frame[..had])?.len();
            vm.reset(api.now() ^ api.time().map_or(0, |t| u32::from(t.second) << 8 | u32::from(t.minute)));
            vm.restore(&frame[HEAD + len..had]);
            let mut local = Local { tick: None, failed: false };
            local.step(api, motor, awake, vm::INIT, &[], None, true);
            Some(local)
        }
    }

    /// The drawing operations; the rest (buzz, awake, keep) belong to the live link.
    fn paint(api: &'static Api, op: &Op) {
        let mut s = api;
        match *op {
            Op::Clear { c } => Surface::rect(&mut s, 0, 0, SIZE, SIZE, c),
            Op::Rect { x, y, w, h, c } => Surface::rect(&mut s, x, y, w, h, c),
            Op::Text { x, y, k, align, max, c, text: t } => text(&mut s, x, y, k, align, max, c, t),
            Op::Path { w, c, pts } => path(&mut s, w, c, pts),
            Op::Ring { x, y, r, w, c } => round(&mut s, x, y, r, w, c, |dx, dy| logic::ring(dx, dy, r, w)),
            Op::Arc { x, y, r, w, c, a, b, big } => round(&mut s, x, y, r, w, c, |dx, dy| logic::arc(dx, dy, r, w, a, b, big)),
            Op::Code { x, y, n, k, c, bits } => {
                for row in 0..n {
                    // runs of set modules in a row go out as one rect
                    let mut col = 0;
                    while col < n {
                        let set = |i: i32| bits[((row * n + i) / 8) as usize] & (0x80 >> ((row * n + i) % 8)) != 0;
                        if !set(col) {
                            col += 1;
                            continue;
                        }
                        let start = col;
                        while col < n && set(col) {
                            col += 1;
                        }
                        Surface::rect(&mut s, x + start * k, y + row * k, (col - start) * k, k, c);
                    }
                }
            }
            Op::Show => api.show(),
            _ => {}
        }
    }

    /// Draws the stored frame. False when there is none.
    fn replay(api: &'static Api, frame: &[u8]) -> bool {
        let mut at = 0;
        let mut drew = false;
        while at < frame.len() {
            let n = usize::from(frame[at]);
            let Some(m) = frame.get(at + 1..at + 1 + n) else { break };
            at += 1 + n;
            let Some(ops) = logic::ops(m) else { continue };
            for op in ops {
                paint(api, &op);
                drew = true;
            }
        }
        drew
    }

    fn hello(api: &Api, local: bool) {
        let w = (SIZE as u16).to_le_bytes();
        let frame = unsafe { &*core::ptr::addr_of!(FRAME) };
        let h = if local { [frame[2], frame[3], frame[4], frame[5]] } else { [0; 4] };
        api.send(&[MAGIC[0], MAGIC[1], b'H', VERSION, w[0], w[1], h[0], h[1], h[2], h[3]]);
    }

    // true on RESUME, false on BUTTON
    fn paused(api: &Api) -> bool {
        loop {
            match api.event(u32::MAX).map(|e| e.kind) {
                Some(RESUME) => return true,
                Some(BUTTON) => return false,
                _ => {}
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let mut motor = Motor::new(api);
        let mut heard = false; // the phone has drawn since the last hello round began
        let mut greeted: Option<u32> = None;
        let mut awake: Option<u32> = None;
        let (mut kept, mut fits) = (0usize, false);
        let frame = unsafe { &mut *core::ptr::addr_of_mut!(FRAME) };
        // a pinned script app that the phone compiled runs here by itself
        let mut local = Local::start(api, &mut motor, &mut awake);
        // a program on its way from the phone: (hash, length, bytes so far)
        let mut loading: Option<(u32, usize, usize)> = None;
        let had = api.load(frame).max(0) as usize;
        let mut stored = logic::fnv(&frame[..had]);
        if local.is_some() {
        } else if had > 0 && replay(api, &frame[..had]) {
            // a kept card is for showing to someone: hold the screen as long as a live one would
            api.keep_screen_on(true);
            awake = Some(api.now().wrapping_add(30_000));
        } else {
            waiting(api);
        }
        loop {
            let now = api.now();
            motor.update();
            if awake.is_some_and(|t| after(now, t)) {
                api.keep_screen_on(false);
                awake = None;
            }
            if !heard && greeted.is_none_or(|t| now.wrapping_sub(t) >= HELLO_MS) {
                hello(api, local.is_some());
                greeted = Some(now);
                // by itself it says so once; the phone answers only if it has a newer program
                heard = local.is_some();
                if heard {
                    let vm = unsafe { &*core::ptr::addr_of!(VM) };
                    let mut state = [0u8; 400];
                    let n = vm.state(&mut state);
                    Local::report(api, &state[..n]);
                }
            }
            if let Some((l, due)) = local.as_mut().and_then(|l| l.tick.filter(|&t| after(now, t)).map(|t| (l, t))) {
                l.tick = None;
                l.step(api, &mut motor, &mut awake, vm::TICK, &[], None, false);
                // from when it was due, so a clock made of ticks does not run slow
                let vm = unsafe { &*core::ptr::addr_of!(VM) };
                let next = due.wrapping_add(vm.every);
                if l.tick.is_some() && !after(api.now(), next) {
                    l.tick = Some(next);
                }
            }

            let mut wait = motor.wait().unwrap_or(1000).min(1000);
            if let Some(t) = awake {
                wait = wait.min((t.wrapping_sub(now) as i32).max(0) as u32);
            }
            if let Some(t) = local.as_ref().and_then(|l| l.tick) {
                wait = wait.min((t.wrapping_sub(now) as i32).max(0) as u32);
            }
            let Some(e) = api.event(wait) else { continue };
            match e.kind {
                BUTTON => break,
                PAUSE => {
                    motor.off();
                    awake = None;
                    if !paused(api) {
                        break;
                    }
                    // the loader repainted the frame it had; the phone may have moved on meanwhile
                    heard = false;
                    greeted = None;
                    if let Some(l) = local.as_mut() {
                        l.step(api, &mut motor, &mut awake, usize::MAX, &[], None, true);
                    }
                }
                TOUCH_DOWN if local.is_some() => {
                    // the phone, when it is there, runs the same script on the same events, so its screen agrees
                    let (x, y) = ((e.x.max(0) as u16).to_le_bytes(), (e.y.max(0) as u16).to_le_bytes());
                    api.send(&[MAGIC[0], MAGIC[1], b'T', x[0], x[1], y[0], y[1]]);
                    let l = local.as_mut().unwrap();
                    l.step(api, &mut motor, &mut awake, vm::TAP, &[f64::from(e.x.max(0)), f64::from(e.y.max(0))], None, false);
                }
                CROWN if local.is_some() => {
                    api.send(&[MAGIC[0], MAGIC[1], b'C', e.delta.clamp(-127, 127) as i8 as u8]);
                    let l = local.as_mut().unwrap();
                    l.step(api, &mut motor, &mut awake, vm::CROWN, &[f64::from(e.delta.signum())], None, false);
                }
                TOUCH_DOWN => {
                    let (x, y) = ((e.x.max(0) as u16).to_le_bytes(), (e.y.max(0) as u16).to_le_bytes());
                    api.send(&[MAGIC[0], MAGIC[1], b'T', x[0], x[1], y[0], y[1]]);
                }
                CROWN => {
                    api.send(&[MAGIC[0], MAGIC[1], b'C', e.delta.clamp(-127, 127) as i8 as u8]);
                }
                MESSAGE => {
                    let mut buf = [0u8; MSG_MAX];
                    while let Some(m) = api.recv(&mut buf) {
                        match logic::load(m) {
                            Some(Load::Begin { hash, len }) => {
                                // the program lands where the running one is: stop that first
                                local = None;
                                fits = false;
                                loading = (HEAD + len <= frame.len() - 256).then_some((hash, len, 0));
                                continue;
                            }
                            Some(Load::Data(d)) => {
                                loading = loading.and_then(|(hash, len, got)| {
                                    frame.get_mut(HEAD + got..HEAD + got + d.len())?.copy_from_slice(d);
                                    (got + d.len() <= len).then_some((hash, len, got + d.len()))
                                });
                                continue;
                            }
                            Some(Load::Run) => {
                                if let Some((hash, len, _)) = loading.take().filter(|&(h, len, got)| got == len && logic::fnv(&frame[HEAD..HEAD + len]) == h) {
                                    frame[0] = b'P';
                                    frame[1] = 1;
                                    frame[2..6].copy_from_slice(&hash.to_le_bytes());
                                    frame[6..8].copy_from_slice(&(len as u16).to_le_bytes());
                                    api.save(&frame[..HEAD + len]);
                                    stored = logic::fnv(&frame[..HEAD + len]);
                                    local = Local::start(api, &mut motor, &mut awake);
                                }
                                continue;
                            }
                            Some(Load::Input { n, text }) => {
                                if let Some(l) = local.as_mut() {
                                    l.step(api, &mut motor, &mut awake, vm::INPUT, &[f64::from(n)], Some(text), false);
                                }
                                continue;
                            }
                            None => {}
                        }
                        if local.is_some() || loading.is_some() {
                            continue;
                        }
                        let Some(ops) = logic::ops(m) else { continue };
                        heard = true;
                        // a frame starts with a clear; its messages are kept in case the phone asks to store it
                        if m.get(MAGIC.len()) == Some(&1) {
                            kept = 0;
                            fits = true;
                        }
                        if fits && kept + 1 + m.len() <= frame.len() {
                            frame[kept] = m.len() as u8;
                            frame[kept + 1..kept + 1 + m.len()].copy_from_slice(m);
                            kept += 1 + m.len();
                        } else {
                            fits = false;
                        }
                        for op in ops {
                            match op {
                                Op::Keep => {
                                    // NAND wears: only a frame that differs from the stored one is written
                                    let sum = logic::fnv(&frame[..kept]);
                                    if fits && sum != stored {
                                        api.save(&frame[..kept]);
                                        stored = sum;
                                    }
                                }
                                Op::Buzz(p) => motor.play(match p {
                                    0 => haptic::TICK,
                                    1 => haptic::DOUBLE,
                                    2 => haptic::ALERT,
                                    _ => haptic::DONE,
                                }),
                                Op::Awake(0) => {
                                    api.keep_screen_on(false);
                                    awake = None;
                                }
                                Op::Awake(secs) => {
                                    api.keep_screen_on(true);
                                    awake = Some(api.now().wrapping_add(u32::from(secs) * 1000));
                                }
                                op => paint(api, &op),
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        api.send(&[MAGIC[0], MAGIC[1], b'X']);
        motor.off();
        api.keep_screen_on(false);
        0
    }
}
