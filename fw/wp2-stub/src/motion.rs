// Background motion (stub 20, wp2-core resident.rs, docs/recon.md "Background motion"): `wp2_motion` replaces
// `bl motion_consume` in sensor_service's batch loop (Model.motion_call) and hands the batch to the resident before
// the stock's consumer; `load_resident` loads slot R at boot. With no resident (the watch off, none installed, a
// load that failed) the hook only costs the magic's compare.
use wp2_core::layout::{stub_ram, RESIDENT_SLOT, StubRam, STUB_RAM};
use wp2_core::load::load;

const RESIDENT_AT: u32 = STUB_RAM + core::mem::offset_of!(StubRam, resident) as u32;

// r0 = the sensor's index, r1 = the loop's copy of its descriptor; r0-r3 go to the stock consumer as they came
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wp2_motion() {
    core::arch::naked_asm!(
        "push {{r0-r4, lr}}",
        "ldr r4, ={at}",
        "ldr r4, [r4]",
        "cbz r4, 1f",
        "blx r4",
        "1:",
        "pop {{r0-r4, lr}}",
        "b.w stock_motion",
        at = const RESIDENT_AT,
    )
}

// ui_service at boot (the face guard's boot hook, once per boot, before the face loads): `R.pkg` into a RES block; a
// missing file costs one open. Its entry is at offset 0 (fw/wp2-resident/link.ld, package.py), so the block is the entry
pub fn load_resident() {
    let ram = stub_ram();
    if let Ok((block, _)) = load(RESIDENT_SLOT, &mut ram.load_file, &mut ram.load_scratch) {
        ram.resident_block = block as u32;
        ram.resident = block as u32 | 1;
    }
}
