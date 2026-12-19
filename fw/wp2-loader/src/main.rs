#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
macro_rules! stock {
    ($addr:expr, fn($($t:ty),*) $(-> $r:ty)?) => {
        unsafe { core::mem::transmute::<usize, extern "C" fn($($t),*) $(-> $r)?>($addr as usize) }
    };
}

#[cfg(target_os = "none")]
mod app;
#[cfg(target_os = "none")]
mod display;
#[cfg(target_os = "none")]
mod fall;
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
    use crate::plat::map_key; use wp2_core::events::{escape_due, Event, BUTTON, CROWN, TOUCH_DOWN, TOUCH_MOVE, TOUCH_UP};
    use wp2_core::pkg::{F_PAGE, F_WIDGET};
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
    }
    const ASK_CLOSE: u8 = 1;
    const ASK_DELETE: u8 = 2;
    const ASK_WIDGET: u8 = 3;
    const ASK_PAGE: u8 = 4;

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
    };

    fn st() -> &'static mut Menu {
        unsafe { &mut *addr_of_mut!(MENU) }
    }

    #[unsafe(no_mangle)]
    #[unsafe(link_section = ".entry")]
    pub extern "C" fn loader_main(view_id: u32, msg: u32, data: *mut c_void) -> i32 {
        match msg {
            PRELOAD => ui::preload(view_id),
            LAYOUT => {
                let scr = ui::layout(data, input_cb, tick);
                #[cfg(not(feature = "wp3"))]
                crate::display::set_view(view_id);
                let m = st();
                m.scr = scr;
                m.entries = menu::scan();
                crate::fall::sweep(|slot| listed(m, slot).is_some());
                menu::lv::build(scr, &m.entries, row_cb, long_cb);
                m.page = crate::plat::view::page_slot(view_id);
                app::ON_PAGE.store(m.page.is_some(), Ordering::Release);
                match m.page {
                    Some(slot) => launch_page(m, slot),
                    // the resident opened the view for a fall (wp2-resident): the tick starts the app (fall.rs)
                    None if crate::fall::pending() => {
                        let raw = core::mem::take(&mut crate::plat::stub_ram().launch);
                        m.back = raw & wp2_core::layout::LAUNCH_BACK != 0;
                    }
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
                crate::display::set_suspended(m.asleep);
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
                crate::display::set_suspended(false);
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
        if code & 0xFFFF == KEY_BACK && (crate::lv::hpager() || crate::music::popup()) {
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
        if m.page.is_some() || m.asleep {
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

    // The stock view-stack pop (0x101897FC, the launcher's right swipe calls it after 0x101D7358, docs/recon.md
    // "Launcher key handler"), from a one-shot LVGL timer: it deletes this view at once, so this block's code and
    // timer must not be on the stack then. It reads no argument (the timer passes itself)
    fn back_later() {
        #[cfg(not(feature = "wp3"))]
        {
            const VIEW_POP: u32 = 0x1018_97FD;
            const REPEAT_COUNT: usize = 0x10; // lv_timer_t (docs/recon-lvgl.md)
            let t = stock!(crate::plat::stock::LV_TIMER_CREATE, fn(u32, u32, *mut c_void) -> *mut u8)(VIEW_POP, 0, core::ptr::null_mut());
            if !t.is_null() {
                unsafe { (t.add(REPEAT_COUNT) as *mut i32).write(1) };
            }
        }
    }

    // CLICKED on a menu row (LVGL sends none after a scroll drag)
    extern "C" fn row_cb(e: *mut c_void) {
        let row = menu::lv::row_of(e);
        let m = st();
        if app::running() || menu::lv::confirm_open() {
            return;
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

    // a tap on an app widget (stub card.rs) opened the view: start that slot as if its row was tapped; an
    // uninstalled slot leaves the menu
    fn launch_widget(m: &mut Menu) {
        use wp2_core::layout::{LAUNCH_BACK, LAUNCH_SHEET};
        let raw = core::mem::take(&mut crate::plat::stub_ram().launch);
        let want = raw & !(LAUNCH_BACK | LAUNCH_SHEET);
        m.back = raw & LAUNCH_BACK != 0;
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

    // the menu's row of an app slot, and its package name
    fn listed(m: &Menu, slot: u8) -> Option<(usize, [u8; 24])> {
        m.entries.iter().position(|e| e.is_some_and(|e| e.slot == slot)).map(|row| (row, m.entries[row].unwrap().name))
    }

    // a fall the resident saw (fall.rs): the app that turned the watch on gets a FALL event, started first if needed
    // (another app stops, as when a menu row is tapped while one runs)
    fn take_fall(m: &mut Menu) {
        let running = app::running().then(|| crate::plat::stub_ram().running_slot);
        let Some(slot) = crate::fall::take(running, |s| listed(m, s).map(|(_, name)| name)) else { return };
        let Some((row, _)) = listed(m, slot) else { return };
        if app::running() {
            swipe::reset();
            app::stop_app();
        }
        m.failed = None;
        m.launched = row;
        match app::launch(slot) {
            Ok(()) => show_app(true),
            Err(code) => {
                crate::plat::stub_ram().fall = 0;
                show_app(false);
                fail(row, code);
            }
        }
    }

    // the app's page (view 0xF8 + slot): start it at once, the stock pauses it (DEFOCUS) while the page is away. An
    // app that did not declare a page, or no app, leaves the menu
    fn launch_page(m: &mut Menu, slot: u8) {
        let Some(row) = m.entries.iter().position(|e| e.is_some_and(|e| e.slot == slot && e.features & F_PAGE != 0))
        else {
            return;
        };
        m.launched = row;
        match app::launch(slot) {
            Ok(()) => show_app(true),
            Err(code) => fail(row, code),
        }
    }

    // LONG_PRESSED on a menu row: what the app declared (widget, page) on or off, delete, cancel
    extern "C" fn long_cb(e: *mut c_void) {
        let row = menu::lv::row_of(e);
        if app::running() {
            return;
        }
        sheet(st(), row);
    }

    fn sheet(m: &mut Menu, row: usize) {
        let Some(entry) = m.entries.get(row).copied().flatten() else { return };
        #[cfg(not(feature = "wp3"))] let cards = cards_now(); // no card list mapping on the Watch 3 Pro yet (M3)
        let mut b: [(&[u8], bool, usize); 4] = [(b"", false, 0); 4];
        #[cfg_attr(feature = "wp3", allow(unused_mut))] let mut n = 0;
        let at = |ask: u8| usize::from(ask) << 4 | row;
        #[cfg(not(feature = "wp3"))] if entry.features & F_WIDGET != 0 {
            let on = wp2_core::cards::has_widget(&cards, entry.slot);
            b[n] = (if on { b"Remove widget" } else { b"Add widget" }, false, at(ASK_WIDGET));
            n += 1;
        }
        #[cfg(not(feature = "wp3"))] if entry.features & F_PAGE != 0 {
            let on = wp2_core::cards::has_page(&cards, entry.slot);
            b[n] = (if on { b"Remove page" } else { b"Add page" }, false, at(ASK_PAGE));
            n += 1;
        }
        b[n] = (b"Delete", true, at(ASK_DELETE));
        b[n + 1] = (b"Cancel", false, at(ASK_CLOSE));
        menu::lv::confirm(m.scr, &menu::name_text(&entry), &b[..n + 2], sheet_cb);
    }

    extern "C" fn sheet_cb(e: *mut c_void) {
        let m = st();
        let data = menu::lv::row_of(e);
        (m.answer, m.asked) = ((data >> 4) as u8, data & 0xF);
    }

    #[cfg(not(feature = "wp3"))] fn cards_now() -> wp2_core::cards::Cards {
        unsafe { (crate::plat::stock::CARDS_STORE as *const wp2_core::cards::Cards).read_volatile() }
    }

    // as the phone's 0x906D set: the settings copy, then store + lay out the cards again
    #[cfg(not(feature = "wp3"))] fn edit_cards(f: impl FnOnce(&mut wp2_core::cards::Cards)) {
        let mut c = cards_now();
        f(&mut c);
        unsafe { (crate::plat::stock::CARDS_STORE as *mut wp2_core::cards::Cards).write_volatile(c) };
        stock!(crate::plat::stock::CARDS_SAVE, fn(u32, u32) -> u32)(0xE4, 0);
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
        use crate::plat::fs; use wp2_core::layout; #[cfg(not(feature = "wp3"))] use wp2_core::cards;
        match answer {
            // ponytail: a full list (8 cards) just leaves it as it is
            #[cfg(not(feature = "wp3"))] ASK_WIDGET => return edit_cards(|c| drop(cards::toggle_widget(c, entry.slot))),
            #[cfg(not(feature = "wp3"))] ASK_PAGE => return edit_cards(|c| drop(cards::toggle_page(c, entry.slot))),
            ASK_DELETE => {}
            _ => return,
        }
        #[cfg(not(feature = "wp3"))] let c = cards_now();
        #[cfg(not(feature = "wp3"))] if cards::has_widget(&c, entry.slot) || cards::has_page(&c, entry.slot) {
            edit_cards(|c| cards::forget(c, entry.slot));
        }
        fs::unlink(&layout::slot_path(entry.slot, false));
        fs::unlink(&layout::data_path(entry.slot, false));
        fs::unlink(&layout::data_path(entry.slot, true));
        fs::unlink(&layout::widget_path(entry.slot));
        fs::unlink(&layout::blob_path(entry.slot));
        m.failed = None;
        menu::lv::delete();
        m.entries = menu::scan();
        crate::fall::sweep(|slot| listed(m, slot).is_some());
        menu::lv::build(m.scr, &m.entries, row_cb, long_cb);
    }

    extern "C" fn tick(_timer: *mut c_void) {
        crate::lv::tick();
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
        take_fall(m);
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
        ui::flush(ui::PUBLISHED.swap(wp2_core::gfx::EMPTY, Ordering::Acquire));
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
