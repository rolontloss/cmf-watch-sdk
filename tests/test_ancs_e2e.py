"""iOS notifications (fw/wp2-stub/src/msg.rs): synthetic ANCS GetNotificationAttributes answers go through the stub's
Data Source hook into the stock parser, and the message list gets whole UTF-8 text. The emulator has no phone, so the
hook is called through gdb. Needs target/app-wp2.bin (scripts/build-fw fmc)."""
import struct
import unittest
from unittest import mock, skipUnless

from tests.e2e import harness
from wp2apps import firmware, paths

MESSAGES, ENTRY, ENTRIES = 0x3800BFD4, 0xFC, 10  # the stock's message list (docs/recon.md "Message list")
PACKET, PACKET_MAX = harness.STUB_RAM + 0xD50, 0xA0  # free: past StubRam's fields, before call()'s moved spin


def answer(app: str, title: bytes, message: bytes) -> bytes:
    attrs = (app.encode(), title, b"", message, str(len(message)).encode(), b"20261222T120000")
    return b"\0" + struct.pack("<I", 7) + b"".join(struct.pack("<BH", i, len(a)) + a for i, a in enumerate(attrs))


@skipUnless(harness.E2E, "set WP2_E2E=1 (needs the emulator and gdb)")
class AncsTest(unittest.TestCase):
    def test_notifications_reach_the_list(self):
        nor = firmware.stage_nor(harness.stock_nor(), (paths.ROOT / "target/app-wp2.bin").read_bytes())
        with harness.Emu("ancs", nor=nor) as emu:
            emu.wait_uart("launcher enter", 400)
            emu.keep_awake()
            header = emu.peek(0x1025A080, firmware.STUB_HEADER_V17.size)
            notify = firmware.STUB_HEADER_V17.unpack(header)[-1]

            def send(packet: bytes):
                self.assertLessEqual(len(packet), PACKET_MAX)
                emu.poke(PACKET, packet)
                # call()'s spin sits at STUB_RAM + 0xE00, in the reassembly buffer: move it below
                with mock.patch.object(harness, "STUB_RAM", harness.STUB_RAM - 0x10):
                    emu.call(notify, 0, PACKET, len(packet), thread=b"ui_s")

            def newest():
                raw = emu.peek(MESSAGES, ENTRY * ENTRIES)
                for e in (raw[i:i + ENTRY] for i in range(0, len(raw), ENTRY)):
                    if e[0] == 1:
                        return e[8:0x44].split(b"\0")[0].decode(), e[0x44:0xF9].split(b"\0")[0].decode()

            self.assertIsNone(newest())
            # a whole answer shorter than the title field: the record is allocated by the packet's length
            send(answer("a.b", b"Hi", b"ok"))
            self.assertEqual(newest(), ("Hi", "ok"))

            # the phone cuts the title at 60 bytes and the text at 182, here inside a character, over three packets
            title, text = "a" + "通知" * 15, "日本語" * 30
            whole = answer("com.example.app", title.encode()[:60], text.encode()[:182])
            parts = [whole[i:i + 110] for i in range(0, len(whole), 110)]
            self.assertEqual(len(parts), 3)
            for part in parts[:-1]:
                send(part)
                self.assertEqual(newest(), ("Hi", "ok"), "waits for the rest")
            send(parts[-1])
            # the stock puts "..." for the last character of a text that was cut
            self.assertEqual(newest(), (title[:19] + "...", text[:59] + "..."))

            emu.sleep(3)
            self.assertNotIn("FATAL", emu.uart())


if __name__ == "__main__":
    unittest.main()
