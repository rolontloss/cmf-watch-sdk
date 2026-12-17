"""Motion for apps (docs/abi-1.4.md, "Motion"): motion-probe asks for the sensors, the loader hands it the stock's own
accelerometer batches as MOTION events. The emulator's accelerometer follows its input `a x y z` (mg) only with
QEMU_WP2_LIVE_SENSORS=1, which the harness does not pass on: point WP2_QEMU at a wrapper that sets it.
Needs target/{loader,motion-probe}.wp2app."""
import os
import struct
import unittest
from unittest import skipUnless

from tests.e2e import harness
from tests.test_back_e2e import tap_row
from tests.test_demo_e2e import save_png
from tests.test_e2e import START, dismiss_popup
from wp2apps import paths

OUT = paths.ROOT / "runs" / "motion-e2e"
ELF = paths.ROOT / "sdk/target/thumbv7em-none-eabi/release/motion-probe"
REQUESTS = 0x3801A5D0  # stock request count of the accelerometer (docs/recon.md, "Motion")
ACCEL, GYRO, EVENTS, SAMPLES, HAS_GYRO, AX = range(6)  # PROBE, motion-probe main.rs
SHAKES = 11


@skipUnless(harness.E2E, "set WP2_E2E=1 (needs the emulator, netsimd, gdb and llvm-nm)")
@skipUnless(os.environ.get("QEMU_WP2_LIVE_SENSORS") == "1", "set QEMU_WP2_LIVE_SENSORS=1, here and in WP2_QEMU's wrapper")
class MotionTest(unittest.TestCase):
    def probe(self, emu):
        addr = harness.u32(emu, START + harness.APP_BLOCK_OFF) + harness.symbol(ELF, "PROBE")
        return struct.unpack("<12i", emu.peek(addr, 48))

    def running(self, emu):
        return emu.peek(START + 6, 1) != b"\xff"

    def shot(self, emu, name):
        w, h, rgb = emu.frame()
        save_png(OUT / f"{name}.png", w, h, rgb)

    def moved(self, emu, accel):
        emu.send("a " + " ".join(map(str, accel)), pause=1)
        got = self.probe(emu)[AX:AX + 3]
        for g, want in zip(got, accel):
            self.assertAlmostEqual(g, want, delta=5, msg=f"{got} for {accel}")

    def test_motion(self):
        OUT.mkdir(parents=True, exist_ok=True)
        with harness.installed(["loader", "motion-probe"], name="motion") as (emu, port):
            dismiss_popup(emu)
            harness.ready(emu)
            harness.open_apps(emu)
            stock = harness.u32(emu, REQUESTS)
            self.assertGreaterEqual(stock, 1, "the stock runs the accelerometer itself")
            tap_row(emu, 0)
            emu.sleep(2)
            p = self.probe(emu)
            self.assertEqual((p[ACCEL], p[GYRO], p[HAS_GYRO]), (0, -19, 0), "no gyroscope on this watch")
            self.moved(emu, (0, 0, 1000))
            self.shot(emu, "1-level")
            for accel in ((100, -200, 1000), (500, 300, -800), (-700, 0, 700), (0, -700, 700)):
                self.moved(emu, accel)
            self.shot(emu, "2-tilted")

            before = self.probe(emu)
            emu.sleep(10)
            after = self.probe(emu)
            events, samples = after[EVENTS] - before[EVENTS], after[SAMPLES] - before[SAMPLES]
            self.assertIn(events, range(40, 62), "about five MOTION events a second")
            self.assertEqual(samples, 5 * events, "every batch whole")

            shakes = self.probe(emu)[SHAKES]
            emu.send("a 1900 1900 0", pause=1)
            self.moved(emu, (0, 0, 1000))
            self.assertEqual(self.probe(emu)[SHAKES] - shakes, 1)

            emu.send("t 1 233 233", "t 0 233 233", pause=1)  # off
            off = self.probe(emu)[EVENTS]
            emu.sleep(2)
            self.assertEqual(self.probe(emu)[EVENTS], off, "no event while off")
            self.shot(emu, "3-off")
            emu.send("t 1 233 233", "t 0 233 233", pause=1)  # on again
            self.assertGreater(self.probe(emu)[EVENTS], off)
            self.shot(emu, "4-on-again")

            harness.popup(emu)  # PAUSE
            emu.sleep(1)
            paused = self.probe(emu)[EVENTS]
            emu.sleep(2)
            self.assertEqual(self.probe(emu)[EVENTS], paused, "no event while paused")
            harness.close_popup(emu)  # RESUME
            emu.sleep(2)
            self.assertGreater(self.probe(emu)[EVENTS], paused)

            emu.send("r -80", pause=2)  # the app panics
            self.assertFalse(self.running(emu))
            tap_row(emu, 0)
            emu.sleep(2)
            self.assertGreater(self.probe(emu)[EVENTS], 0, "a new launch asks again")
            emu.send("c 1", "c 0", pause=2)  # BUTTON: the app returns
            self.assertFalse(self.running(emu))
            self.assertEqual(harness.u32(emu, REQUESTS), stock, "the stock's own requests untouched")
            uart = emu.uart()
            self.assertNotIn("ZEPHYR FATAL ERROR", uart)
            self.assertEqual(uart.count("*** Booting Zephyr"), 1, "guest rebooted")

    def test_dark_panel(self):
        from tests.test_back_e2e import ScreenOffTest
        with harness.installed(["loader", "motion-probe"], name="motion-dark") as (emu, port):
            ScreenOffTest().open(emu, port)
            emu.sleep(61)  # past the app's own minute of lit panel
            seen = []

            def dark():
                before = self.probe(emu)[EVENTS]
                emu.send("a 300 0 900", pause=3)
                seen.append((self.probe(emu)[EVENTS] - before, self.probe(emu)[AX]))
            ScreenOffTest.blank_and_wake(emu, port, during=dark)
            self.assertGreaterEqual(seen[0][0], 10, "events keep coming in the dark")
            self.assertAlmostEqual(seen[0][1], 300, delta=5)
            self.assertTrue(self.running(emu))


if __name__ == "__main__":
    unittest.main()
