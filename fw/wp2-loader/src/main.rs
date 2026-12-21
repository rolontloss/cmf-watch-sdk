#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
macro_rules! stock {
    ($addr:expr, fn($($t:ty),*) $(-> $r:ty)?) => {
        unsafe { core::mem::transmute::<usize, extern "C" fn($($t),*) $(-> $r)?>($addr as usize) }
    };
}

#[cfg(target_os = "none")]
mod app;
#[cfg(all(target_os = "none", not(feature = "wp3")))]
mod alarm;
#[cfg(target_os = "none")]
mod crash;
#[cfg(target_os = "none")]
mod display;
#[cfg(target_os = "none")]
mod accent;
#[cfg(target_os = "none")]
mod mic;
#[cfg(target_os = "none")]
mod audio;
#[cfg(target_os = "none")]
mod gps;
#[cfg(target_os = "none")]
mod hr;
#[cfg(target_os = "none")]
mod lv;
#[cfg(target_os = "none")]
mod media;
#[cfg(all(target_os = "none", not(feature = "wp3")))]
mod memory;
#[cfg(target_os = "none")]
mod music;
mod menu;
#[cfg(target_os = "none")]
mod motion;
#[cfg(target_os = "none")]
mod motor; #[cfg(target_os = "none")] mod plat;
#[cfg(target_os = "none")]
mod owner;
#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod svc;
#[cfg(target_os = "none")]
mod swipe;
#[cfg(target_os = "none")]
mod ui;
#[cfg(target_os = "none")]
mod status;

#[cfg(target_os = "none")]
mod view {
    use crate::{app, menu, motor, svc, swipe, ui};
    use core::ffi::c_void;
    use core::ptr::addr_of_mut;
    use core::sync::atomic::Ordering;
    use crate::plat::map_key; use wp2_core::events::{escape_due, Event, AOD, BUTTON, CROWN, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use wp2_core::pkg::{F_FACE, F_PAGE, F_WIDGET, F_WIDGET_FULL};
    use crate::plat::stock::KEY_BACK;

    const PRELOAD: u32 = 2;
    const LAYOUT: u32 = 3;
    const DELETE: u32 = 4;
    const FOCUS: u32 = 7;
    const DEFOCUS: u32 = 8;
    const KEY: u32 = 0xD;
    // the launcher's early-suspend / late-resume to the top view (docs/recon.md, "Screen-off and the app view")
    use crate::plat::view::SUSPEND; // WP2 0x82, Watch 3 Pro 0xCA
    use crate::plat::view::WAKE; // WP2 0x83, Watch 3 Pro 0xCB
    // a key this soon after WAKE is the one that woke the panel (AOD exit passes it on to the view)
    const WAKE_KEY_MS: u32 = 1500;
    const ERROR_MS: u32 = 2000;

    struct Menu {
        entries: [Option<menu::Entry>; menu::ROWS],
        // row of the running (or last) app
        launched: usize,
        failed: Option<usize>,
        failed_at: u32,
        // millis() | 1 of a BUTTON for the running app, 0 if none
        button_at: u32,
        // the confirm screen's answer, done by the timer: ASK_CLOSE, or ASK_DELETE for row `asked`
        answer: u8,
        asked: usize,
        scr: *mut c_void,
        asleep: bool,
        // millis() | 1 of the last WAKE
        woke_at: u32,
        // Some(slot): this view is that app's page next to the face (view 0xF8 + slot, wp2-core cards.rs)
        page: Option<u8>,
        // started from a row of the stock app list (LAUNCH_BACK): its end goes back there, not to this menu
        back: bool,
        // the app got TOUCH_DOWN of the finger that is down now (the image or its LVGL root was pressed)
        touching: bool,
        // the sheet was opened by a long press in the stock app list (LAUNCH_SHEET): any answer goes back there
        sheet_back: bool,
        // the stub's open animation was told this view has its first screen up (StubRam open_ready, stub 19)
        ready_told: bool,
        // opened from the "Double press" row of the stock Settings (StubRam.launch LAUNCH_PICK, stub 25): the rows pick
        // the app, then the view pops back there
        pick: bool,
        // the face app is in its always-on display (AOD sent with delta 1)
        ambient: bool,
    }
    const ASK_CLOSE: u8 = 1;
    const ASK_DELETE: u8 = 2;
    const ASK_WIDGET: u8 = 3;
    const ASK_PAGE: u8 = 4;
    const ASK_FACE: u8 = 5;

    // Lives in the loader block: zero again on every open of the view.
    static mut MENU: Menu = Menu {
        entries: [None; menu::ROWS],
        launched: 0,
        failed: None,
        failed_at: 0,
        button_at: 0,
        answer: 0,
        asked: 0,
        scr: core::ptr::null_mut(),
        asleep: false,
        woke_at: 0,
        page: None,
        back: false,
        touching: false,
        sheet_back: false,
        ready_told: false,
        pick: false,
        ambient: false,
    };

    fn st() -> &'static mut Menu {
        unsafe { &mut *addr_of_mut!(MENU) }
    }

    #[unsafe(no_mangle)]
    #[unsafe(link_section = ".entry")]
    pub extern "C" fn loader_main(view_id: u32, msg: u32, data: *mut c_void) -> i32 {
        match msg {
            PRELOAD => {
                #[cfg(not(feature = "wp3"))]
                if let Some(slot) = crate::plat::view::page_slot(view_id) {
                    let face = is_face(view_id);
                    if !crate::crash::guard::allows(slot, face) {
                        // the stock face from now on; a page stays refused until its app is updated or added again
                        if face {
                            set_face(None);
                        }
                        return -1;
                    }
                }
                ui::preload(view_id)
            }
            LAYOUT => {
                let scr = ui::layout(data, input_cb, tick);
                #[cfg(not(feature = "wp3"))]
                crate::display::set_view(view_id);
                let m = st();
                m.scr = scr;
                m.entries = menu::scan();
                m.pick = crate::plat::stub_ram().launch == wp2_core::layout::LAUNCH_PICK;
                menu::lv::build(scr, &m.entries, row_cb, long_cb, m.pick.then(double_slot));
                m.page = crate::plat::view::page_slot(view_id);
                app::ON_PAGE.store(m.page.is_some(), Ordering::Release);
                match m.page {
                    Some(slot) => launch_page(m, slot),
                    None => launch_widget(m),
                }
                0
            }
            FOCUS | DEFOCUS => {
                let m = st();
                // a DEFOCUS after our SUSPEND is the AOD overlay, not a view over the app: no pause
                // nor the one the stock sends a view it creates while the stub's open slides it in (stub 19): the old
                // view keeps the focus until the slide ends, and the app's first frame must show during it
                #[cfg(not(feature = "wp3"))]
                let sliding = sliding_in();
                #[cfg(feature = "wp3")]
                let sliding = false;
                app::DEFOCUSED.store(msg == DEFOCUS && !m.asleep && !sliding, Ordering::Release);
                // the panel is on once the view is focused: a WAKE that went to another view (or never came) must not
                // keep direct drawing paused. m.asleep stays: the key that woke the panel is still eaten.
                if msg == FOCUS {
                    crate::display::refocus();
                }
                if msg == FOCUS && crate::display::suspended() {
                    crate::display::set_suspended(false);
                }
                // an app that ended on its page starts again when the page comes back
                if let (FOCUS, Some(slot), false) = (msg, m.page, app::running()) {
                    launch_page(m, slot);
                }
                0
            }
            SUSPEND | WAKE => {
                let m = st();
                m.asleep = msg == SUSPEND;
                // the face app (view 16) sleeps into its own always-on face: the display keeps going (stub 27 aod)
                let ambient = m.asleep && ambient(view_id, m);
                crate::display::set_suspended(m.asleep && !ambient);
                crate::display::set_ambient(ambient);
                if ambient || core::mem::take(&mut m.ambient) {
                    to_app(Event { kind: AOD, delta: ambient as i16, ..Event::default() });
                }
                m.ambient = ambient;
                m.woke_at = if msg == WAKE { app::millis() | 1 } else { 0 };
                0
            }
            KEY => {
                key(data);
                0
            }
            #[cfg(not(feature = "wp3"))]
            crate::display::FRAME_READY_MSG => {
                crate::display::on_frame_message();
                0
            }
            DELETE => {
                swipe::clear();
                app::stop_app();
                #[cfg(not(feature = "wp3"))]
                crate::crash::guard::disarm();
                crate::display::set_suspended(false);
                crate::display::set_ambient(false);
                hold_face(false);
                menu::lv::delete();
                ui::delete();
                0
            }
            _ => 0,
        }
    }

    fn show_app(on: bool) {
        ui::show(on);
        menu::lv::show(!on);
    }

    fn fail(row: usize, code: i32) {
        let m = st();
        if let Some(prev) = m.failed.replace(row) {
            restore(prev);
        }
        m.failed_at = app::millis();
        menu::lv::set_row_text(row, &menu::error_text(code));
    }

    fn restore(row: usize) {
        if let Some(e) = st().entries[row] {
            menu::lv::set_row_text(row, &menu::name_text(&e));
        }
    }

    // data: u32 key code, byte +4 = handled. In the menu the crown scrolls through LVGL, the button (to the
    // clock) and the back swipe (view stack pop to the app list) stay with the stock. In an app both are BUTTON.
    fn key(data: *mut c_void) {
        let code = unsafe { *(data as *const u32) };
        let Some(e) = map_key(code) else { return };
        // the back key of a gesture that drags the frame (swipe.rs): the release decides, not the key
        if code & 0xFFFF == KEY_BACK && swipe::owns_key(app::millis()) {
            unsafe { *(data as *mut u8).add(4) = 1 };
            return;
        }
        let m = st();
        // on a page the keys stay with the stock, as on any card: the app has no "back"
        if !app::running() || m.page.is_some() {
            return;
        }
        if m.asleep || (m.woke_at != 0 && app::millis().wrapping_sub(m.woke_at) < WAKE_KEY_MS) {
            m.asleep = false; // one key at most: a WAKE that never comes must not eat the button for good
            crate::display::set_suspended(false);
            unsafe { *(data as *mut u8).add(4) = 1 };
            return;
        }
        // a horizontal pager pages on a right swipe: the stock skips back for its workout screens (docs/recon.md),
        // so the swipe is no BUTTON while one lives; nor while the music tile's volume popup is open (the swipe closes
        // it). The crown press still is (and still escapes).
        // figOS reads the swipe itself: the stock's back key on its swipe pressed figOS's button (launcher, face)
        if code & 0xFFFF == KEY_BACK && (crate::lv::hpager() || crate::music::popup() || ui::shell()) {
            unsafe { *(data as *mut u8).add(4) = 1 };
            return;
        }
        button(m, e);
        unsafe { *(data as *mut u8).add(4) = 1 };
    }

    fn button(m: &mut Menu, e: Event) {
        // an app that owns "back" and read the last BUTTON gets a fresh escape window per press (ABI 1.3)
        let owned_read = app::OWN_BACK.load(Ordering::Acquire) && app::CONSUMED.load(Ordering::Acquire);
        let arm = e.kind == BUTTON && (m.button_at == 0 || owned_read);
        // armed only once the BUTTON is queued: a full queue drops it, the app never sees it. The app thread (prio
        // 14) cannot run between the push and the store on this thread.
        if to_app(e) && arm {
            app::CONSUMED.store(false, Ordering::Release);
            m.button_at = app::millis() | 1;
        }
    }

    // What a back swipe from the rim drags now (swipe.rs), NULL where the stock's back key would not close it either:
    // the running app (not on a page, not one that owns back, not under a horizontal pager or the volume popup), or the
    // menu (no app, no action sheet).
    fn back_frame(m: &Menu) -> *mut c_void {
        let none = core::ptr::null_mut();
        // figOS has its own swipe right (back, notifications): ours took the finger and sent it the back key, home
        if m.page.is_some() || m.asleep || ui::shell() {
            return none;
        }
        if !app::running() {
            return if menu::lv::confirm_open() { none } else { menu::lv::container() };
        }
        if app::paused() || app::OWN_BACK.load(Ordering::Acquire) || crate::lv::hpager() || crate::music::popup() {
            return none;
        }
        let root = crate::lv::root();
        if root.is_null() { ui::image() } else { root }
    }

    // the swipe's frame is out (swipe.rs): back as the stock's back key goes, the app's BUTTON or the menu's pop
    fn swiped_back(m: &mut Menu) {
        if app::running() {
            button(m, map_key(KEY_BACK).unwrap_or_default());
        } else {
            back_later();
        }
    }

    fn touch_up(x: i32, y: i32) {
        let c = |v: i32| v.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        // a move still queued is this drag's: TOUCH_UP has its last point, and MOVE_AT is the next touch's soon
        let _ = app::MOVE.compare_exchange(app::MOVE_QUEUED, app::MOVE_ENDED, Ordering::AcqRel, Ordering::Acquire);
        app::MOVE_AT.store((c(x) as u16 as u32) << 16 | c(y) as u16 as u32, Ordering::Release);
        to_app(Event { kind: TOUCH_UP, x: c(x), y: c(y), ..Event::default() });
    }

    // dropped while paused or on a full queue
    fn to_app(e: Event) -> bool {
        app::running() && !app::paused() && app::QUEUE.push(e)
    }

    // the image or the LVGL root (ABI 1.2): only shown while an app runs
    extern "C" fn input_cb(e: *mut c_void) {
        let code = ui::event_code(e);
        if code == ui::KNOB {
            let step = ui::knob_step(e).signum() as i16;
            if step != 0 {
                to_app(Event { kind: CROWN, delta: step, ..Event::default() });
            }
            return;
        }
        if code != ui::PRESSED && code != ui::RELEASED && code != ui::PRESSING {
            return;
        }
        let (x, y) = ui::touch_point(e);
        let c = |v: i32| v.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        let at = (c(x) as u16 as u32) << 16 | c(y) as u16 as u32;
        if code == ui::PRESSING {
            // only an app that asked, only when the finger moved; one queued at most (its point read at pop:
            // app.rs next_event), so a slow app gets the latest point and the queue keeps room for the lift
            if !app::MOVES.load(Ordering::Acquire) || app::MOVE_AT.swap(at, Ordering::AcqRel) == at {
                return;
            }
            let queued = app::MOVE.compare_exchange(app::MOVE_NONE, app::MOVE_QUEUED, Ordering::AcqRel, Ordering::Acquire);
            if queued.is_ok() && !to_app(Event { kind: TOUCH_MOVE, ..Event::default() }) {
                app::MOVE.store(app::MOVE_NONE, Ordering::Release);
            }
            return;
        }
        if code == ui::RELEASED {
            st().touching = false;
            return touch_up(x, y);
        }
        app::MOVE_AT.store(at, Ordering::Release);
        st().touching = to_app(Event { kind: TOUCH_DOWN, x: c(x), y: c(y), ..Event::default() });
    }

    // The stock view-stack pop (`model.view_pop`; the launcher's right swipe ends in it, docs/recon.md "Launcher key
    // handler"), from a one-shot LVGL timer: it deletes this view at once, so this block's code and timer must not be
    // on the stack then. It reads no argument (the timer passes itself)
    fn back_later() {
        later(crate::plat::HEAP_MODEL.view_pop)
    }

    // a stock function that takes no argument, once, from an LVGL timer
    fn later(f: u32) {
        const REPEAT_COUNT: usize = 0x10; // lv_timer_t (docs/recon-lvgl.md)
        let t = stock!(crate::plat::stock::LV_TIMER_CREATE, fn(u32, u32, *mut c_void) -> *mut u8)(f, 0, core::ptr::null_mut());
        if !t.is_null() {
            unsafe { (t.add(REPEAT_COUNT) as *mut i32).write(1) };
        }
    }

    // CLICKED on a menu row (LVGL sends none after a scroll drag)
    extern "C" fn row_cb(e: *mut c_void) {
        let row = menu::lv::row_of(e);
        let m = st();
        if app::running() || menu::lv::confirm_open() {
            return;
        }
        if m.pick {
            // ponytail: pops on every tap, a second tap before the pop writes again
            set_double(m.entries.get(row).copied().flatten().as_ref());
            return back_later();
        }
        let Some(entry) = m.entries.get(row).copied().flatten() else { return };
        m.launched = row;
        match app::launch(entry.slot) {
            // the app's frame slides in over the menu once the app has its first screen up (swipe.rs open)
            #[cfg(not(feature = "wp3"))]
            Ok(()) => swipe::open(app::millis()),
            #[cfg(feature = "wp3")]
            Ok(()) => show_app(true),
            Err(code) => fail(row, code),
        }
    }

    // the app has its first screen up (or there is no app: the menu, the sheet or an error is that screen)
    fn ready() -> bool {
        !app::running() || app::READY.load(Ordering::Acquire) || crate::display::active()
    }

    #[cfg(not(feature = "wp3"))]
    fn entry_name(m: &Menu, slot: u8) -> Option<([u8; 24], u8)> {
        m.entries.iter().flatten().find(|e| e.slot == slot).map(|e| (e.name, e.len))
    }

    // a tap on an app widget (stub card.rs) opened the view: start that slot as if its row was tapped; an
    // uninstalled slot leaves the menu
    fn launch_widget(m: &mut Menu) {
        use wp2_core::layout::{LAUNCH_BACK, LAUNCH_SHEET};
        let raw = core::mem::take(&mut crate::plat::stub_ram().launch);
        let want = raw & !(LAUNCH_BACK | LAUNCH_SHEET);
        m.back = raw & LAUNCH_BACK != 0;
        if want == wp2_core::layout::LAUNCH_SHELL {
            // ponytail: a shell that fails to load leaves the menu
            if app::launch(wp2_core::layout::SHELL_SLOT).is_ok() {
                show_app(true);
            }
            return;
        }
        let Some(row) = m.entries.iter().position(|e| e.is_some_and(|e| e.slot + 1 == want)) else { return };
        if raw & LAUNCH_SHEET != 0 {
            // a long press in the stock list: the sheet alone, its answer pops back there (tick)
            m.sheet_back = core::mem::take(&mut m.back);
            return sheet(m, row);
        }
        m.launched = row;
        match app::launch(want - 1) {
            Ok(()) => show_app(true),
            Err(code) => fail(row, code),
        }
    }

    // the app's page (view 0xF8 + slot) or the face (view 0x10): start it at once, the stock pauses it (DEFOCUS) while
    // the page is away. An app that declared neither, or no app, leaves the menu
    fn launch_page(m: &mut Menu, slot: u8) {
        let Some(row) = m.entries.iter().position(|e| e.is_some_and(|e| e.slot == slot && e.features & (F_PAGE | F_FACE) != 0))
        else {
            return;
        };
        m.launched = row;
        #[cfg(not(feature = "wp3"))]
        crate::crash::guard::arm();
        match app::launch(slot) {
            Ok(()) => show_app(true),
            Err(code) => fail(row, code),
        }
    }

    // The face or page app ended with an error: started again at once, and after the third time in a row the stock face
    // comes back; a page shows the error and starts again when it is swiped in. True = done here.
    #[cfg(not(feature = "wp3"))]
    fn page_failed(m: &mut Menu) -> bool {
        let Some(slot) = m.page else { return false };
        if crate::crash::guard::retry() {
            launch_page(m, slot);
            return true;
        }
        if is_face(crate::display::view()) {
            set_face(None);
            later(crate::plat::stock::ENTER_CLOCK);
        }
        false
    }

    #[cfg(not(feature = "wp3"))]
    fn is_face(view_id: u32) -> bool {
        view_id == u32::from(wp2_core::cards::FACE_VIEW)
    }

    // LONG_PRESSED on a menu row: what the app declared (widget, page) on or off, delete, cancel
    extern "C" fn long_cb(e: *mut c_void) {
        let row = menu::lv::row_of(e);
        if app::running() || st().pick {
            return;
        }
        sheet(st(), row);
    }

    fn sheet(m: &mut Menu, row: usize) {
        use menu::{Glyph, SheetRow};
        let Some(entry) = m.entries.get(row).copied().flatten() else { return };
        let at = |ask: u8| usize::from(ask) << 4 | row;
        let r = |glyph, title, state, on, ask| SheetRow { glyph, title, state, on, data: at(ask) };
        let mut b = [r(Glyph::None, b"", b"", false, 0); 5];
        let mut n = 0;
        if cards_here() {
            use wp2_core::cards::{fmt, has_page, has_widget, stored};
            let (f, c) = (fmt(crate::plat::HEAP_MODEL), stored(crate::plat::HEAP_MODEL));
            if entry.features & F_WIDGET != 0 {
                let on = has_widget(f, &c, entry.slot);
                b[n] = r(Glyph::Widget, b"Widget", if on { b"On the cards" } else { b"Add to the cards" }, on, ASK_WIDGET);
                n += 1;
            }
            if entry.features & F_PAGE != 0 {
                let on = has_page(f, &c, entry.slot);
                b[n] = r(Glyph::Page, b"Page", if on { b"Next to the face" } else { b"Add next to the face" }, on, ASK_PAGE);
                n += 1;
            }
        }
        #[cfg(not(feature = "wp3"))] if entry.features & F_FACE != 0 {
            let on = face_slot() == Some(entry.slot);
            b[n] = r(Glyph::Face, b"Watch face", if on { b"Is the watch face" } else { b"Use as the watch face" }, on, ASK_FACE);
            n += 1;
        }
        b[n] = r(Glyph::Delete, b"Delete", b"The app and its data", false, ASK_DELETE);
        b[n + 1] = r(Glyph::None, b"Cancel", b"", false, ASK_CLOSE);
        menu::lv::confirm(m.scr, row, &entry, &b[..n + 2], sheet_cb);
    }

    extern "C" fn sheet_cb(e: *mut c_void) {
        let m = st();
        let data = menu::lv::row_of(e);
        (m.answer, m.asked) = ((data >> 4) as u8, data & 0xF);
    }

    // the face app's view at SUSPEND with the AOD setting on (the stub's face presenter set StubRam aod, stub 27)
    fn ambient(view_id: u32, m: &Menu) -> bool {
        #[cfg(feature = "wp3")]
        return { let _ = (view_id, m); false };
        #[cfg(not(feature = "wp3"))]
        {
            let ram = crate::plat::stub_ram();
            view_id == u32::from(wp2_core::cards::FACE_VIEW) && m.page.is_some() && ram.version() >= 27 && ram.aod != 0
        }
    }

    // the face app's slot (wp2_core::layout::FACE_PATH), None = the stock face
    fn face_slot() -> Option<u8> {
        use crate::plat::fs;
        let mut f: fs::File = [0; 0x2C];
        if fs::open(&mut f, wp2_core::layout::FACE_PATH, fs::READ) < 0 {
            return None;
        }
        let mut b = [0u8; 1];
        let ok = fs::read_exact(&mut f, &mut b);
        fs::close(&mut f);
        ok.then_some(b[0])
    }

    // `slot` becomes the face, or the stock face comes back (None); the stub reads it at the face's next layout
    fn set_face(slot: Option<u8>) {
        use crate::plat::fs;
        let Some(s) = slot else {
            fs::unlink(wp2_core::layout::FACE_PATH);
            return;
        };
        let mut f: fs::File = [0; 0x2C];
        if fs::open(&mut f, wp2_core::layout::FACE_PATH, fs::WRITE | fs::CREATE) >= 0 {
            fs::write(&mut f, &[s]);
            fs::close(&mut f);
        }
    }

    // The stub draws app widgets and has page views: every Watch Pro 2 stub the loader runs on; on the Watch 3 Pro
    // from stub 32 (an older one has no widget 0x18 and no views 0x151.., so a card for them would show nothing)
    fn cards_here() -> bool {
        #[cfg(not(feature = "wp3"))]
        return true;
        #[cfg(feature = "wp3")]
        return crate::plat::stub_ram().version() >= wp2_core::layout::STUB_WP3_CARDS;
    }

    // timer: the sheet's answer. Widget / page = the card list; delete = the stub's DELETE (package and data files)
    // and the app's cards, then the list again.
    fn answer(m: &mut Menu) {
        let answer = core::mem::take(&mut m.answer);
        if answer == 0 {
            return;
        }
        menu::lv::close_confirm();
        let Some(entry) = m.entries.get(m.asked).copied().flatten() else { return };
        use crate::plat::fs; use wp2_core::{cards, layout};
        let model = crate::plat::HEAP_MODEL;
        match answer {
            // ponytail: a full list (8 cards) just leaves it as it is
            ASK_WIDGET if cards_here() => {
                let full = entry.features & F_WIDGET_FULL != 0;
                cards::edit(model, |f, c| cards::toggle_widget(f, c, entry.slot, full).is_ok());
                return crate::cards_to_nor();
            }
            ASK_PAGE if cards_here() => {
                #[cfg(not(feature = "wp3"))]
                fs::unlink(crate::crash::guard::path(false)); // picked again: a new chance after a crash
                cards::edit(model, |f, c| cards::toggle_page(f, c, entry.slot).is_ok());
                return crate::cards_to_nor();
            }
            #[cfg(not(feature = "wp3"))] ASK_FACE => {
                fs::unlink(crate::crash::guard::path(true));
                return set_face((face_slot() != Some(entry.slot)).then_some(entry.slot));
            }
            ASK_DELETE => {}
            _ => return,
        }
        // the double press would start nothing (stub 25)
        if double_slot() == Some(entry.slot) {
            set_double(None);
        }
        if cards_here() {
            cards::edit(model, |f, c| cards::forget(f, c, entry.slot));
            crate::cards_to_nor();
        }
        fs::unlink(&layout::slot_path(entry.slot, false));
        fs::unlink(&layout::data_path(entry.slot, false));
        fs::unlink(&layout::data_path(entry.slot, true));
        fs::unlink(&layout::widget_path(entry.slot));
        fs::unlink(&layout::blob_path(entry.slot));
        #[cfg(not(feature = "wp3"))]
        crate::alarm::set(entry.slot, 0);
        if face_slot() == Some(entry.slot) {
            set_face(None);
        }
        m.failed = None;
        menu::lv::delete();
        m.entries = menu::scan();
        menu::lv::build(m.scr, &m.entries, row_cb, long_cb, None);
    }

    // the app a double press of the crown starts: layout::DOUBLE_PATH, its slot, then its name for the Settings row
    fn double_slot() -> Option<u8> {
        use crate::plat::fs;
        let mut f: fs::File = [0; 0x2C];
        if fs::open(&mut f, wp2_core::layout::DOUBLE_PATH, fs::READ) < 0 {
            return None;
        }
        let mut b = [0u8];
        let ok = fs::read_exact(&mut f, &mut b);
        fs::close(&mut f);
        ok.then_some(b[0])
    }

    fn set_double(e: Option<&menu::Entry>) {
        use crate::plat::fs;
        fs::unlink(wp2_core::layout::DOUBLE_PATH);
        let mut f: fs::File = [0; 0x2C];
        if let Some(e) = e.filter(|_| fs::open(&mut f, wp2_core::layout::DOUBLE_PATH, fs::WRITE | fs::CREATE) >= 0) {
            let name = menu::name_text(e);
            let len = name.iter().position(|&b| b == 0).unwrap_or(name.len()).min(24);
            let mut rec = [0u8; 26];
            rec[0] = e.slot;
            rec[1..1 + len].copy_from_slice(&name[..len]);
            fs::write(&mut f, &rec[..len + 2]);
            fs::close(&mut f);
        }
    }

    extern "C" fn tick(_timer: *mut c_void) {
        crate::lv::tick();
        #[cfg(not(feature = "wp3"))]
        crate::crash::guard::tick();
        let m = st();
        let root = crate::lv::root();
        let frame = if root.is_null() { ui::image() } else { root };
        let back = if !app::running() || m.back { swipe::Back::Pop } else { swipe::Back::Menu };
        let step = if swipe::open_tick(app::millis(), frame, ready()) { swipe::tick(app::millis(), back_frame(m), back) } else { swipe::Step::No };
        match step {
            // the finger is the frame's now: the app's touch ends there (LVGL sends its objects PRESS_LOST)
            swipe::Step::Took(x, y) => {
                if core::mem::take(&mut m.touching) {
                    touch_up(x, y);
                }
            }
            swipe::Step::Back => swiped_back(m),
            swipe::Step::No => {}
        }
        app::pause_tick();
        crate::display::tick();
        motor::watchdog();
        svc::tick(app::running(), app::paused());
        crate::hr::tick(app::running(), app::paused());
        crate::gps::tick(app::running(), app::paused());
        crate::motion::tick(app::running(), app::paused());
        crate::status::tick();
        crate::media::tick(app::running(), app::paused());
        crate::audio::tick(app::running(), app::paused());
        crate::mic::tick(app::running(), app::paused());
        crate::music::tick();
        #[cfg(not(feature = "wp3"))]
        if let Some(slot) = crate::alarm::tick(|slot| entry_name(m, slot)).filter(|_| m.page.is_none()) {
            crate::plat::stub_ram().launch = slot + 1;
            launch_widget(m);
        }
        hold_face(app::running() && m.page.is_none());
        if app::running() {
            let exited = app::exited();
            let owned = app::OWN_BACK.load(Ordering::Acquire);
            let consumed = app::CONSUMED.load(Ordering::Acquire);
            let polled = app::POLLED_AT.load(Ordering::Relaxed);
            let escape = escape_due(owned, m.button_at, consumed, polled, app::millis());
            if exited.is_some() || escape {
                let back = core::mem::take(&mut m.back);
                let failed = exited.filter(|&c| c != 0);
                // a frame swiped out stays out until the pop draws the list; else it is back in place for the menu
                if back && failed.is_none() { swipe::forget() } else { swipe::reset() }
                app::stop_app();
                #[cfg(not(feature = "wp3"))]
                if failed.is_some() && page_failed(m) {
                    return;
                }
                if let Some(code) = failed {
                    show_app(false);
                    fail(m.launched, code); // stays on the menu, which shows the error
                } else if back {
                    // the menu is never shown: the app's last frame stays until the pop draws the list
                    back_later();
                } else {
                    show_app(false);
                }
            }
        }
        if !app::running() {
            m.button_at = 0;
            let answered = m.answer != 0;
            answer(m);
            if answered && core::mem::take(&mut m.sheet_back) {
                back_later();
            }
        }
        if let Some(row) = m.failed.filter(|_| app::millis().wrapping_sub(m.failed_at) >= ERROR_MS) {
            m.failed = None;
            restore(row);
        }
        // read before the flush: a frame the app publishes after it waits for the next tick's
        let up = ready();
        ui::flush_published();
        // the stub slides this view in from the stock list once its first screen is in it (fw/wp2-stub/src/open.rs)
        if !m.ready_told && up {
            m.ready_told = true;
            let ram = crate::plat::stub_ram();
            if ram.version() >= 19 {
                ram.open_ready = 1;
            }
        }
    }

    // the stub's open slides this view in (stub 19): it has no focus yet
    #[cfg(not(feature = "wp3"))]
    fn sliding_in() -> bool {
        let ram = crate::plat::stub_ram();
        ram.version() >= 19 && ram.open_state != 0 && u32::from(ram.open_new) == crate::display::view()
    }

    // The stock exempts its own workout views from "return to watch face"; an app gets the same while it runs. Before
    // heart rate, deep sleep stopped the launcher's clock and hid the return (docs/recon.md, "Return to watch face").
    fn hold_face(on: bool) {
        use crate::plat::stock::{RETURN_CB, RETURN_CLOCK};
        unsafe { (RETURN_CB as *mut u32).write_volatile(if on { 0 } else { RETURN_CLOCK }) };
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        // a fault reboots the watch: a hung ui_service would also stop the motor watchdog
        unsafe { core::arch::asm!("udf #0", options(noreturn)) }
    }
}

/// The card list to NOR now (Watch 3 Pro), as wfguard's boot writes type 1: `cards_save` only posts the save, and a
/// hard reset before the next flush lost an Add widget or Add page (emulator). The card store sits in data_storage
/// type 0 (docs/recon.md "Persistence"); runs on the loader's UI thread, as wfguard's write runs in ui_service.
#[cfg(feature = "wp3")]
fn cards_to_nor() {
    let write: extern "C" fn(u32, i32) -> i32 = unsafe { core::mem::transmute(wp2_core::wfguard::WP3.storage_write as usize) };
    write(0, -1);
}

#[cfg(not(feature = "wp3"))]
fn cards_to_nor() {}
