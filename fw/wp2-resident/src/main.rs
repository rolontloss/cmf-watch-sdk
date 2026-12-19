//! The resident (slot R, stub 20): the fall watch that runs with no app open (wp2-core resident.rs, docs/recon.md
//! "Background motion"). The stub loads `R.pkg` into a RES block at boot (or the loader does when an app turns the
//! watch on) and its motion hook calls `resident_motion` on sensor_service's thread for every batch, before the stock's
//! own consumer. Nothing here blocks or allocates: a fall posts one message to ui_service, whose callback (`on_ui`, UI
//! thread) marks it for the loader, wakes a dark panel and opens the loader view with the app's slot.
//!
//! One image per model: the Watch Pro 2 by default, the Watch 3 Pro with `--features wp3` (scripts/build-fw).
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod target {
    use core::ptr::{addr_of, addr_of_mut};
    use wp2_core::layout::{StubRam, LAUNCH_BACK};
    use wp2_core::model::Model;
    use wp2_core::motion::{self, DESC_LEN, SAMPLES};
    use wp2_core::resident::{self, Watch, SLOT_MARK, UI_MSG_LEN, WAKE_KEY};

    #[cfg(not(feature = "wp3"))]
    const M: &Model = &wp2_core::model::WP2;
    #[cfg(feature = "wp3")]
    const M: &Model = &wp2_core::model::WP3;

    static mut WATCH: Watch = Watch::new();
    // send_async_msg copies the message into ui_service's queue; one static copy keeps the sensor thread's stack small
    static mut MSG: [u8; UI_MSG_LEN] = [0; UI_MSG_LEN];
    // a fall whose message did not go out yet (ui_service unknown so early): tried again with the next batch
    static mut PENDING: bool = false;
    // SLOT_MARK, then the app's slot + 1: the loader sets that byte in the package it writes (resident::set_slot)
    #[used]
    #[unsafe(no_mangle)]
    static mut WP2_RESIDENT_SLOT: [u8; 8] =
        [SLOT_MARK[0], SLOT_MARK[1], SLOT_MARK[2], SLOT_MARK[3], SLOT_MARK[4], SLOT_MARK[5], SLOT_MARK[6], 0];

    fn ram() -> &'static mut StubRam {
        unsafe { &mut *(M.stub_ram as *mut StubRam) }
    }

    fn slot() -> u8 {
        unsafe { (addr_of!(WP2_RESIDENT_SLOT) as *const u8).add(SLOT_MARK.len()).read_volatile() }
    }

    fn func<T>(addr: u32) -> T {
        unsafe { core::mem::transmute_copy(&(addr as usize)) }
    }

    /// sensor_service, for every sensor batch: `index` and the loop's copy of the driver's descriptor (Model.motion_call).
    #[unsafe(link_section = ".entry")]
    #[unsafe(no_mangle)]
    pub extern "C" fn resident_motion(index: u32, desc: *const [u8; DESC_LEN]) {
        if desc.is_null() {
            return;
        }
        let Some(d) = resident::accel_desc(index, unsafe { &*desc }) else { return };
        let mut raw = [0u8; SAMPLES * 12];
        let n = d.size * d.count;
        unsafe { core::ptr::copy_nonoverlapping(d.ptr as *const u8, raw.as_mut_ptr(), n) };
        let mut zero = [0i16; 6];
        if let Some(z) = M.motion_zero {
            for (i, v) in zero.iter_mut().enumerate() {
                *v = unsafe { ((z as usize + 2 * i) as *const i16).read_volatile() };
            }
        }
        let p = motion::payload(&d, &raw[..n], &zero, false);
        let fell = unsafe { (*addr_of_mut!(WATCH)).batch(&p) };
        if fell || unsafe { PENDING } {
            unsafe { PENDING = !post() };
        }
    }

    fn post() -> bool {
        let msg = unsafe { &mut *addr_of_mut!(MSG) };
        *msg = resident::ui_msg(on_ui as extern "C" fn(*mut u8, u32, u32) as usize as u32);
        let send: extern "C" fn(u32, *const u8) -> i32 = func(M.send_async);
        send(M.ui_service_name, msg.as_ptr()) == 1
    }

    /// ui_service runs a message's callback for a type it does not handle: here on the UI thread.
    extern "C" fn on_ui(_msg: *mut u8, _a: u32, _b: u32) {
        let ram = ram();
        let slot = slot();
        ram.fall_slot = slot;
        ram.fall = 1;
        ram.falls = ram.falls.wrapping_add(1);
        let awake: extern "C" fn() -> i32 = func(M.screen_awake);
        if awake() == 0 {
            // as raise to wake: the key lights the panel and is dropped
            let key: extern "C" fn(u32) -> i32 = func(M.key_to_main);
            key(WAKE_KEY);
        }
        if ram.loader_active == 0 && slot != 0 {
            // as a tap on the app in the stock list (stub applist.rs): the loader starts the slot at LAYOUT and takes
            // `fall` on its next tick; back returns to what was on screen
            ram.launch = slot | LAUNCH_BACK;
            let open: extern "C" fn(u32, u32) -> i32 = func(M.view_open);
            open(M.menu_view, 0);
        }
        // a loader that is open already (menu or another app) takes `fall` on its tick (fw/wp2-loader fall.rs)
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        unsafe { core::arch::asm!("udf #0", options(noreturn)) }
    }
}
