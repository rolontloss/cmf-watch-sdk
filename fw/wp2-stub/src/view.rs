use core::ffi::c_void;
use wp2_core::heap::{self, RES};
use wp2_core::layout::{stub_ram, StubRam, E_NOMEM, LOADER_SLOT};
use wp2_core::load::load;

const PRELOAD: u32 = 2;
const DELETE: u32 = 4;
const FOCUS: u32 = 7;
const DEFOCUS: u32 = 8;
const REFUSE: i32 = -2;

type Proc = extern "C" fn(u32, u32, *mut c_void) -> i32;

/// the stock view-stack pop (docs/recon.md "Watch 3 Pro: a row per app")
const VIEW_POP: u32 = wp2_core::model::WP2.view_pop;
/// lv_timer_t repeat_count (docs/recon-lvgl.md)
const REPEAT_COUNT: usize = 0x10;

/// `gone_view` (header version 7): the proc of every stock view a firmware deleted (firmware.toml drop_views). A
/// stock path that still opens one (a launch function's jump, a popup's button) gets a view that is never laid out
/// and pops itself on the next LVGL tick, back to where it came from (docs/recon.md "Cinder: deleted stock apps").
pub extern "C" fn wp2_gone_view(_view_id: u32, msg: u32, _data: *mut c_void) -> i32 {
    if msg == PRELOAD {
        let create: extern "C" fn(u32, u32, *mut c_void) -> *mut u8 =
            unsafe { core::mem::transmute(wp2_core::stock::LV_TIMER_CREATE as usize) };
        let t = create(VIEW_POP, 0, core::ptr::null_mut());
        if !t.is_null() {
            unsafe { (t.add(REPEAT_COUNT) as *mut i32).write(1) };
        }
    }
    0
}

pub extern "C" fn wp2_view_proc(view_id: u32, msg: u32, data: *mut c_void) -> i32 {
    let ram = stub_ram();
    ram.trace[ram.trace_head as usize % ram.trace.len()] = (msg << 16) | view_id;
    ram.trace_head = ram.trace_head.wrapping_add(1);
    if msg != PRELOAD && ram.loader_state == 1 && u32::from(ram.loader_view) != view_id {
        return 0; // a view whose instance another view took over
    }
    if msg == FOCUS || msg == DEFOCUS {
        ram.loader_focus = (msg == FOCUS) as u8;
    }
    if msg == FOCUS && ram.reload != 0 && ram.loader_state == 1 {
        // a new loader or page app arrived while this page was behind the face (ble.rs `end`): drop the old instance
        // and load the new one as a PRELOAD would; its preload asks the stock for a fresh LAYOUT, which starts the app
        if wp2_view_proc(view_id, PRELOAD, core::ptr::null_mut()) < 0 {
            return REFUSE;
        }
    }
    if msg == PRELOAD {
        ram.reload = 0;
        ram.loader_view = view_id as u16;
        if ram.loader_state == 1 {
            // a second PRELOAD without DELETE: let the old instance free its framebuffer first
            loader(ram)(view_id, DELETE, core::ptr::null_mut());
        }
        release(ram);
        match load(LOADER_SLOT, &mut ram.load_file, &mut ram.load_scratch) {
            Ok((block, h)) => {
                ram.loader_block = block as u32;
                ram.loader_size = h.image_size;
                ram.loader_entry = h.entry;
                ram.loader_state = 1;
            }
            Err(e) => ram.loader_state = if e == E_NOMEM { 3 } else { 2 },
        }
    }
    if ram.loader_state != 1 {
        ram.launch = 0; // a widget tap must not start its app on a later, unrelated menu open
        return REFUSE;
    }
    ram.loader_active = 1;
    let rc = loader(ram)(view_id, msg, data);
    if msg == PRELOAD && rc < 0 {
        release(ram);
        ram.loader_state = 3;
        return REFUSE;
    }
    if msg == DELETE {
        ram.loader_focus = 0;
        release(ram);
        ram.loader_state = 0;
    }
    rc
}

fn loader(ram: &StubRam) -> Proc {
    unsafe { core::mem::transmute(((ram.loader_block + ram.loader_entry) | 1) as usize) }
}

fn release(ram: &mut StubRam) {
    unsafe { heap::free(RES, ram.loader_block as *mut u8) };
    ram.loader_block = 0;
    ram.loader_active = 0;
}

// a view the firmware does without (StubHeader.refused): the view cache skips it, so it costs no memory
pub extern "C" fn wp2_refuse(_view_id: u32, msg: u32, _data: *mut c_void) -> i32 {
    if msg == PRELOAD { REFUSE } else { 0 }
}
