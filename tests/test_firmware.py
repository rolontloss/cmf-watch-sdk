import json
import lzma
import os
import re
from pathlib import Path
import struct
import tempfile
import unittest
from unittest import skipUnless

from wp2apps import build, cli, emoji, firmware, paths

try:
    STOCK = paths.stock_app()
except (FileNotFoundError, ImportError):
    STOCK = None
HAVE_STOCK = STOCK is not None
try:
    STOCK_WP3 = paths.stock_app_wp3()
except (FileNotFoundError, ImportError):
    STOCK_WP3 = None
if STOCK_WP3 is None and os.environ.get("WP3_STOCK_APP"):
    # an extracted stock app.bin, as tests/test_model_stock.py takes it (never committed)
    STOCK_WP3 = Path(os.environ["WP3_STOCK_APP"]).read_bytes()
MODEL_JSON = Path(__file__).resolve().parent.parent / "fw" / "wp2-core" / "model.json"
MODEL_WP3 = {k: v["value"] for k, v in json.loads(MODEL_JSON.read_text())["wp3"].items()}


def hexes(v):
    return [int(x, 16) for x in v] if isinstance(v, list) else int(v, 16)


BUILT_STUB = paths.ROOT / "target/wp2-stub.bin"


def fake_stub(boot=0x1025A0A1, ble=0x1025A0C1, view_proc=0x1025A0E1, view_name=0x1025A100, applist=0, widget=0,
              entry=None, guard=None, types=None,
              proc_list=None, image_cf=None, image_unpack=None, source=None, wake=None, grid=None, emoji=None,
              cards_read=None, gone=None, gesture=None, push=None, ble_disconn=None, post=None, msg_hooks=None):
    """entry: a widget registry entry placed at WIDGET_AT; guard: a header version 2 with those five hooks; types: a
    header version 3 with that procedural widget table, placed at TYPES_AT; proc_list: its image list hook;
    image_cf, image_unpack: the image loader's hooks; source: the data source hook; wake: a header version 4 with the
    late-resume hook; grid: a header version 5 with the Grid View layout; emoji: a header version 6 with the emoji font
    open; cards_read, gone: a header version 7 with the card list read and the deleted views' proc (0 = none);
    gesture: a header version 8 with the gesture table's address (0 = none); push: a header version 9 with the open
    animation's push hook (0 = none); ble_disconn: a header version 15 with the 3 BLE disconnect alert hooks (0 = none);
    post: a header version 16 with the composer's post hook (0 = none); msg_hooks: a header version 17 with the 5
    notification/ANCS hooks (0 = none)."""
    if msg_hooks is not None:
        post = post or 0
    if post is not None:
        ble_disconn = ble_disconn or (0,) * 3
    fields = (boot, ble, view_proc, view_name, applist, widget)
    version = 1
    if guard is not None or types is not None:
        fields, version = fields + tuple(guard or (SKIP,) * 5), 2
    if types is not None:
        fields, version = fields + (TYPES_AT, proc_list or 0, image_cf or 0, image_unpack or 0, source or 0), 3
    if wake is not None:
        fields, version = fields + (wake,), 4
    later = (emoji, cards_read, gone, gesture, push, ble_disconn)
    if grid is not None or any(p is not None for p in later):
        fields += ((SKIP,) * 5 + (0,) * 5 + (0,))[len(fields) - 6:]
        fields, version = fields + (grid or 0,), 5
    if any(p is not None for p in later):
        fields, version = fields + (emoji or 0,), 6
    if cards_read is not None or gone is not None or gesture is not None or push is not None or ble_disconn is not None:
        fields, version = fields + (cards_read or 0, gone or 0), 7
    if gesture is not None or push is not None or ble_disconn is not None:
        fields, version = fields + (gesture or 0,), 8
    if push is not None or ble_disconn is not None:
        fields, version = fields + (push or 0,), 9
    if ble_disconn is not None:
        fields, version = fields + (0,) * 8 + tuple(ble_disconn), 15
    if post is not None:
        fields, version = fields + (post,), 16
    if msg_hooks is not None:
        fields, version = fields + tuple(msg_hooks), 17
    stub = bytearray(b"WP2S" + struct.pack(f"<I{len(fields)}I", version, *fields) + bytes(0x100 if types is None else 0x200))
    if types is not None:
        at = TYPES_AT - 0x1025A080
        stub[at:at + len(types)] = types
    if entry is not None:
        at = WIDGET_AT - 0x1025A080
        stub[at:at + len(entry)] = entry
    return bytes(stub)


WIDGET_AT = 0x1025A140
CALLBACKS = (0x1025A0A1, 0x1025A0C1, 0x1025A0E1, 0x1025A0A1, 0x1025A0A1)


def widget_entry(wid=0x40, callbacks=CALLBACKS):
    return firmware.WGT_ENTRY.pack(wid, 3, 40, 0, 0xF0, *callbacks)


TYPES_AT = 0x1025A180
SKIP = 0x1025A0E1
# the data source dispatcher's "no such source" branch (0x100DAA90): mvn r0, #0xf
SOURCE_UNKNOWN, MVN_R0_15 = 0x100DAACC, bytes.fromhex("6ff00f00")
# the launcher's late-resume: return-to-face check, then AOD exit
WAKE_CALL, STOCK_RESUME = 0x1005E1B0, 0x100C286C
# the parser of tag 0x82 looks the widget's first image up here and drops a widget without one
PROC_LIST_CALL, STOCK_IMAGE_LIST = 0x100DB378, 0x101B7810
# the face's image loader maps the header's format and unpacks LZ4; the header reader 0x101B8E28, whose format the
# items are drawn with, maps it again
IMAGE_CF_CALLS, STOCK_IMAGE_CF = (0x100DB7B6, 0x101B8E5E), 0x101B8FD2
IMAGE_UNPACK_CALL, STOCK_IMAGE_UNPACK = 0x100DB9F0, 0x101822C0


def type_table(stock=bytes(0x60), sentinel=(0xFF, SKIP, SKIP, SKIP, SKIP, 0), added=b""):
    return stock + added + struct.pack("<6I", *sentinel)


def lookup(app, table, kind, limit=4096):
    """What the five stock loops do with a face's widget type: the matched entry, None for "skip"."""
    for i in range(limit):
        at = table - 0x10000000 + 0x18 * i
        value = struct.unpack_from("<H", app, at)[0]
        if value == kind:
            return at + 0x10000000
        if value == 0xFF:
            return None
    raise AssertionError(f"the loop for type {kind:#x} does not end")
def wp3_stub(hooks):
    return b"WP3S" + struct.pack("<6I", 1, *hooks) + bytes(0x40)


WP3_HOOKS = [0x102BD29D, 0x102BD2A1, 0x102BD2A9, 0x102BD2B1, 0x102BD2B9, 0x102BD2C1, 0x102BD2C9, 0x102BD2D1]
WP3_NAME = 0x102BD2E0


def wp3_stub_v2(hooks=WP3_HOOKS, name=WP3_NAME, size=0x100):
    return b"WP3S" + struct.pack("<10I", 2, *hooks, name) + bytes(size)


def wp3_stub_v3(boot=0x102BD2E5, ble=0x102BD2F1, size=0x100):
    return b"WP3S" + struct.pack("<12I", 3, *WP3_HOOKS, WP3_NAME, boot, ble) + bytes(size)


def wp3_stub_v4(wid=0x18, size_class=3, tap=0x102BD2E5, boot=0x102BD2E5, ble=0x102BD2F1, size=0x100):
    widget = 0x102BD280 + 0x40
    head = b"WP3S" + struct.pack("<13I", 4, *WP3_HOOKS, WP3_NAME, boot, ble, widget)
    entry = struct.pack("<BBHII5I", wid, size_class, 0, 0, tap, *[0x102BD2E5] * 5)
    return head + bytes(0x40 - len(head)) + entry + bytes(size)


def wp3_stub_v6():
    """A v5 header's fields with zeroed goal hooks do not pass, so: v4's entry, three hooks, and a second entry."""
    widget = 0x102BD280 + 0x60
    hook = 0x102BD2E5
    head = b"WP3S" + struct.pack("<17I", 6, *WP3_HOOKS, WP3_NAME, hook, 0x102BD2F1, widget, hook, hook, hook, widget + 0x20)
    entries = b"".join(struct.pack("<BBHII5I", wid, cls, 0, 0, hook, *[hook] * 5) for wid, cls in ((0x18, 3), (0x19, 4)))
    return head + bytes(0x60 - len(head)) + entries + bytes(0x100)


def wp3_stub_v7(crown=0x102BD2E9):
    """wp3_stub_v6 with the crown hook after the second entry's word."""
    v6 = wp3_stub_v6()
    return b"WP3S" + struct.pack("<I", 7) + v6[8:0x48] + struct.pack("<I", crown) + v6[0x4C:]


WP3_NOTICE_LIST_HOOKS = (0x102BD301, 0x102BD305, 0x102BD309, 0x102BD30D)
WP3_NOTICE_LIST_CLOSE_HOOK = 0x102BD311


def wp3_stub_v8(crown=0x102BD2E9):
    """v6's fields and entries plus the crown hook (v7) and the nine notification hooks (stub 36, notice.rs); the
    header now reaches past 0x60, so the entries sit at 0x80."""
    widget = 0x102BD280 + 0x80
    hook = 0x102BD2E5
    head = b"WP3S" + struct.pack("<27I", 8, *WP3_HOOKS, WP3_NAME, hook, 0x102BD2F1, widget, hook, hook, hook, widget + 0x20,
                                 crown, 0x102BD2E9, 0x102BD2ED, 0x102BD2F5, 0x102BD2F9, *WP3_NOTICE_LIST_HOOKS,
                                 WP3_NOTICE_LIST_CLOSE_HOOK)
    entries = b"".join(struct.pack("<BBHII5I", wid, cls, 0, 0, hook, *[hook] * 5) for wid, cls in ((0x18, 3), (0x19, 4)))
    return head + bytes(0x80 - len(head)) + entries + bytes(0x100)


WP3_THUNKS = [0x102BD381 + 8 * r for r in range(12)]


def wp3_stub_v9(table=0x102BD280 + 0x100, editor=0x102BD2ED, thunks=WP3_THUNKS):
    """wp3_stub_v8 with the accent thunk table (in the stub's padding) and the editor hook after the notification
    hooks."""
    v9 = bytearray(b"WP3S" + struct.pack("<I", 9) + wp3_stub_v8()[8:0x70] + struct.pack("<2I", table, editor)
                   + wp3_stub_v8()[0x78:])
    at = table - 0x102BD280
    if 0 <= at <= len(v9) - 48:
        v9[at:at + 48] = struct.pack("<12I", *thunks)
    return bytes(v9)


def movw(reg, imm):
    """Thumb-2 `movw rN, #imm`."""
    hw1 = 0xF240 | (imm >> 11 & 1) << 10 | imm >> 12
    hw2 = (imm >> 8 & 7) << 12 | reg << 8 | imm & 0xFF
    return struct.pack("<HH", hw1, hw2)


# the seven `movw rN, #0xFA23` of the stock image that stay stock (data colors, firmware.py WP3_ACCENT_SITES)
WP3_ACCENT_KEPT = (0x1005D182, 0x1006478C, 0x10075DCA, 0x100760F4, 0x1007F172, 0x1007F210, 0x1009AF0C)


def wp3_synthetic_app():
    """Zeros with the stock values at every site add_stub_wp3 checks, and a recognisable view table."""
    app = bytearray(firmware.WP3_STUB_OFFSET)
    for at, stock, _ in firmware.GUARD_WP3:
        app[at - 0x10000000:at - 0x10000000 + 4] = firmware.thumb_bl(at, stock)
    for slot, stock in firmware.WP3_APPLIST:
        struct.pack_into("<I", app, slot - 0x10000000, stock)
    for lits, value in ((firmware.WP3_VIEW_START_LITERALS, firmware.WP3_VIEW_TABLE),
                        (firmware.WP3_VIEW_END_LITERALS, firmware.WP3_VIEW_TABLE_END)):
        for lit in lits:
            struct.pack_into("<I", app, lit - 0x10000000, value)
    a, b = firmware.WP3_VIEW_TABLE - 0x10000000, firmware.WP3_VIEW_TABLE_END - 0x10000000
    app[a:b] = bytes(i & 0xFF for i in range(b - a))
    return app


def wp3_v4_synthetic_app():
    """wp3_synthetic_app with the stock bytes the v3 and v4 sites check, and a recognisable widget registry."""
    app = wp3_synthetic_app()
    for lit in firmware.WP3_HEAP_LITERALS:
        struct.pack_into("<I", app, lit - 0x10000000, firmware.WP3_HEAP_OLD)
    for at, target in ((firmware.WP3_BOOT_CALL, firmware.WP3_STOCK_HEAP_INIT),
                       (firmware.WP3_BLE_CALL, firmware.WP3_STOCK_BLE_READ)):
        app[at - 0x10000000:at - 0x10000000 + 4] = firmware.thumb_bl(at, target)
    struct.pack_into("<I", app, firmware.WP3_WGT_LITERAL - 0x10000000, firmware.WP3_WGT_REG)
    struct.pack_into("<H", app, firmware.WP3_WGT_BOUND - 0x10000000, 0x2817)
    for i in range(firmware.WP3_WGT_COUNT):
        struct.pack_into("<I", app, firmware.WP3_WGT_REG - 0x10000000 + 4 * i, 0x10200000 + 0x40 * i)
    return app


def synthetic_app():
    """Zeros of the stock app's length with the stock words add_stub checks before it rewrites them."""
    app = bytearray(firmware.STUB_OFFSET)
    for lits, value in ((firmware.VIEW_START_LITERALS, firmware.VIEW_TABLE),
                        (firmware.VIEW_END_LITERALS, firmware.VIEW_TABLE_END)):
        for lit in lits:
            struct.pack_into("<I", app, lit - 0x10000000, value)
    for lit in firmware.PROC_TYPES_LITERALS:
        struct.pack_into("<I", app, lit - 0x10000000, firmware.PROC_TYPES)
    app[SOURCE_UNKNOWN - 0x10000000:SOURCE_UNKNOWN - 0x10000000 + 4] = MVN_R0_15
    for at, old, _ in (firmware.MSG_BODY_OFF_FIX, firmware.MSG_BLE_TITLE_LIMIT, firmware.MSG_DETAIL_TITLE_WRAP):
        app[at - 0x10000000:at - 0x10000000 + len(old)] = old
    struct.pack_into("<I", app, firmware.APPLIST_LAYOUT - 0x10000000, firmware.STOCK_APPLIST_LAYOUT)
    for at, target in ((firmware.BOOT_CALL, firmware.STOCK_HEAP_INIT), (firmware.BLE_CALL, firmware.STOCK_BLE_READ),
                       *((at, target) for at, target, _ in firmware.GUARD_WP2),
                       (PROC_LIST_CALL, STOCK_IMAGE_LIST), *((c, STOCK_IMAGE_CF) for c in IMAGE_CF_CALLS),
                       (IMAGE_UNPACK_CALL, STOCK_IMAGE_UNPACK), (WAKE_CALL, STOCK_RESUME),
                       *firmware.BLE_DISCONN_SITES,
                       (firmware.MSG_TITLE_COPY_CALL, firmware.STOCK_MEMCPY),
                       (firmware.MSG_BODY_COPY_CALL, firmware.STOCK_MEMCPY),
                       (firmware.ANCS_TITLE_COPY_CALL, firmware.STOCK_MEMCPY),
                       (firmware.ANCS_REQ_ATTRS_CALL, firmware.STOCK_ANCS_WRITE_CP),
                       (firmware.ANCS_DS_NOTIFY_CALL, firmware.STOCK_ANCS_DS_NOTIFY)):
        app[at - 0x10000000:at - 0x10000000 + 4] = firmware.thumb_bl(at, target)
    return app


class FirmwareTest(unittest.TestCase):
    def test_thumb_bl_known_encoding(self):
        self.assertEqual(firmware.thumb_bl(0x100D34F0, 0x100CC284), bytes.fromhex("f8f7c8fe"))

    def test_thumb_range_checked(self):
        with self.assertRaises(ValueError):
            firmware.thumb_bl(0x10000000, 0x12000000)

    def test_thumb_b_w_roundtrip(self):
        self.assertEqual(firmware.thumb_b_w(0x10000000, 0x10000004), bytes.fromhex("00f000b8"))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_thumb_bl_matches_stock_encoding(self):
        self.assertEqual(firmware.thumb_bl(0x101884FA, 0x10146AA4), STOCK[0x1884FA:0x1884FE])

    def test_fix_acth_rule(self):
        app = bytearray(b"ACTHHTCA" + bytes(0x1F8) + os.urandom(4096))
        firmware.fix_acth(app)
        size, checksum = struct.unpack_from("<II", app, 0x18)
        self.assertEqual(size, len(app) - 0x200)
        self.assertEqual(firmware.sum32(app[:0x200]), 0xFFFFFFFF)
        self.assertEqual((firmware.sum32(app[0x200:0x200 + size]) + checksum) & 0xFFFFFFFF, 0xFFFFFFFF)

    def test_fix_acth_needs_alignment(self):
        with self.assertRaises(ValueError):
            firmware.fix_acth(bytearray(0x203))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_fix_acth_reproduces_stock(self):
        size = struct.unpack_from("<I", STOCK, 0x18)[0]
        app = bytearray(STOCK[:0x200 + size])
        firmware.fix_acth(app)
        self.assertEqual(bytes(app), STOCK[:0x200 + size])

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_patch_keeps_stock_acth_semantics(self):
        firmware.check_acth(STOCK)
        plain = firmware.patch(STOCK)
        self.assertEqual(plain[:0x1C], STOCK[:0x1C])
        self.assertEqual(plain[0x24:0x200], STOCK[0x24:0x200])
        with_stub = firmware.patch(STOCK, fake_stub())
        firmware.check_acth(with_stub)
        self.assertEqual(struct.unpack_from("<I", with_stub, 0x18)[0], len(with_stub) - 0x200)
        broken = bytearray(with_stub)
        broken[-1] ^= 1
        with self.assertRaises(ValueError):
            firmware.check_acth(broken)

    def test_put_checks_old_bytes(self):
        app = bytearray(b"abcd")
        firmware.put(app, 0x10000000, b"ab", b"xy")
        self.assertEqual(app, b"xycd")
        with self.assertRaisesRegex(ValueError, "0x10000002"):
            firmware.put(app, 0x10000002, b"zz", b"..")

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_heap_literals_patched(self):
        out = firmware.patch(STOCK)
        for off in firmware.HEAP_LITERALS:
            self.assertEqual(struct.unpack_from("<I", out, off)[0], firmware.HEAP_NEW)
        diff = [i for i in range(0x200, len(STOCK)) if out[i] != STOCK[i]]
        self.assertEqual({i & ~3 for i in diff}, set(firmware.HEAP_LITERALS))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_patch_refuses_other_bytes(self):
        bad = bytearray(STOCK)
        bad[0x188508] ^= 1
        with self.assertRaisesRegex(ValueError, "0x10188508"):
            firmware.patch(bytes(bad), _verify=False)
        with self.assertRaisesRegex(ValueError, "sha256"):
            firmware.patch(bytes(bad))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_stub_patch_points(self):
        stub = fake_stub(boot=0x1025A0A1, ble=0x1025A0C1, view_proc=0x1025A0E1, view_name=0x1025A100)
        out = firmware.patch(STOCK, stub)
        self.assertEqual(out[0x25A080:0x25A080 + len(stub)], stub)
        self.assertEqual(out[0x1884FA:0x1884FE], firmware.thumb_bl(0x101884FA, 0x1025A0A0))
        self.assertEqual(out[0xD34F0:0xD34F4], firmware.thumb_bl(0x100D34F0, 0x1025A0C0))
        table = struct.unpack_from("<I", out, 0x1018BC24 - 0x10000000)[0]
        end = struct.unpack_from("<I", out, 0x1018BC28 - 0x10000000)[0]
        self.assertEqual(table % 8, 0)
        self.assertEqual((end - table) // 0x18, 162 + 25)  # stock, 0xF0, the pages 0xF8..0x10F
        ours = end - 25 * 0x18
        self.assertEqual(out[table - 0x10000000:ours - 0x10000000], STOCK[0x4B8:0x13E8])
        for i, view_id in enumerate((0xF0, *range(0xF8, 0x110))):
            entry = out[ours + i * 0x18 - 0x10000000:ours + (i + 1) * 0x18 - 0x10000000]
            self.assertEqual(struct.unpack_from("<IIIIHHHH", entry), (0x1025A100, 0x1025A0E1, 0, 0, view_id, 0x102, 0x1D2, 0x1D2))
        self.assertEqual(struct.unpack_from("<I", out, 0x1018DF3C - 0x10000000)[0], table)
        self.assertEqual(struct.unpack_from("<I", out, 0x1018DF40 - 0x10000000)[0], end)
        # neighbouring tables that merely share a bound with the view table (docs/recon.md)
        for lit in (0x101461AC, 0x10055458):
            self.assertEqual(out[lit - 0x10000000:lit - 0x10000000 + 4], STOCK[lit - 0x10000000:lit - 0x10000000 + 4])

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_applist_patch(self):
        out = firmware.patch(STOCK, fake_stub(applist=0x1025A121))
        desc = 0x101EB154 - 0x10000000
        self.assertEqual(struct.unpack_from("<I", out, desc + 0xC)[0], 0x1025A121)
        self.assertEqual(out[desc:desc + 0xC] + out[desc + 0x10:desc + 0x30],
                         STOCK[desc:desc + 0xC] + STOCK[desc + 0x10:desc + 0x30])
        base = firmware.patch(STOCK, fake_stub())
        self.assertEqual(base[desc:desc + 0x30], STOCK[desc:desc + 0x30])
        diff = {i & ~3 for i in range(0x200, 0x25A080) if out[i] != base[i]}
        self.assertEqual(diff, {desc + 0xC})

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_applist_grid_patch(self):
        out = firmware.patch(STOCK, fake_stub(grid=0x1025A121))
        base = firmware.patch(STOCK, fake_stub(grid=0))  # a version 5 header without the hook
        desc = 0x101EB184 - 0x10000000
        self.assertEqual(struct.unpack_from("<I", out, desc + 0xC)[0], 0x1025A121)
        self.assertEqual(struct.unpack_from("<I", base, desc + 0xC)[0], 0x1005F181)
        diff = {i & ~3 for i in range(0x200, 0x25A080) if out[i] != base[i]}
        self.assertEqual(diff, {desc + 0xC})

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_gesture_table(self):
        # the table: three callbacks inside the stub, placed after the header
        at = 0x1025A140
        stub = bytearray(fake_stub(gesture=at))
        stub[at - 0x1025A080:at - 0x1025A080 + 12] = struct.pack("<3I", 0x1025A0A1, 0x1025A0C1, 0x1025A0E1)
        out = firmware.patch(STOCK, bytes(stub))
        lit = firmware.GESTURE_LITERAL - 0x10000000
        self.assertEqual(struct.unpack_from("<I", out, lit)[0], at)
        base = firmware.patch(STOCK, fake_stub(gesture=0))
        self.assertEqual(struct.unpack_from("<I", base, lit)[0], firmware.STOCK_GESTURE)
        stub[at - 0x1025A080:at - 0x1025A080 + 4] = struct.pack("<I", 0x10000001)  # a callback outside the stub
        with self.assertRaises(ValueError):
            firmware.patch(STOCK, bytes(stub))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_post_hook(self):
        call = firmware.POST_CALL - 0x10000000
        out = firmware.patch(STOCK, fake_stub(post=0x1025A0C1))
        self.assertEqual(out[call:call + 4], firmware.thumb_bl(firmware.POST_CALL, 0x1025A0C0))
        base = firmware.patch(STOCK, fake_stub(post=0))
        self.assertEqual(base[call:call + 4], STOCK[call:call + 4])
        with self.assertRaises(ValueError):
            firmware.patch(STOCK, fake_stub(post=0x10000001))  # outside the stub

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_push_hook(self):
        call = firmware.PUSH_JUMP_CALL - 0x10000000
        out = firmware.patch(STOCK, fake_stub(push=0x1025A0C1))
        self.assertEqual(out[call:call + 4], firmware.thumb_bl(firmware.PUSH_JUMP_CALL, 0x1025A0C0))
        base = firmware.patch(STOCK, fake_stub(push=0))
        self.assertEqual(base[call:call + 4], firmware.thumb_bl(firmware.PUSH_JUMP_CALL, firmware.STOCK_JUMP))
        with self.assertRaises(ValueError):
            firmware.patch(STOCK, fake_stub(push=0x10000001))  # outside the stub

    def test_drop_views_and_widgets(self):
        cinder = build.load(paths.ROOT / "firmwares/cinder")["wp2"]
        drop, keep = tuple(cinder["drop_views"]), tuple(cinder["keep_widgets"])
        out = firmware.patch(STOCK, fake_stub(cards_read=0x1025A0C1, gone=0x1025A0E1), drop_views=drop,
                             keep_widgets=keep)
        base = firmware.patch(STOCK, fake_stub(cards_read=0, gone=0))
        call = firmware.CARDS_READ_CALL - 0x10000000
        self.assertEqual(out[call:call + 4], firmware.thumb_bl(firmware.CARDS_READ_CALL, 0x1025A0C0))
        self.assertEqual(base[call:call + 4], firmware.thumb_bl(firmware.CARDS_READ_CALL, firmware.STOCK_PROP_READ))

        def table(app):
            start, end = (struct.unpack_from("<I", app, lit - 0x10000000)[0] - 0x10000000
                          for lit in (firmware.VIEW_START_LITERALS[0], firmware.VIEW_END_LITERALS[0]))
            return [(app[(n := struct.unpack_from("<I", app, at)[0] - 0x10000000):app.index(b"\0", n)].decode(),
                     app[at:at + 0x18]) for at in range(start, end, 0x18)]
        ours, stock = table(out), table(base)
        self.assertEqual([n for n, _ in ours], [n for n, _ in stock], "every view keeps its entry")
        for (name, new), (_, old) in zip(ours, stock):
            if name in drop:  # name, gone_view, no desc, id and size as before
                self.assertEqual(new, old[:4] + struct.pack("<III", 0x1025A0E1, 0, 0) + old[16:], name)
            else:
                self.assertEqual(new, old, name)
        self.assertEqual(sum(n in drop for n, _ in ours), len(drop))
        slots = [struct.unpack_from("<I", out, firmware.WGT_REG - 0x10000000 + 4 * i)[0]
                 for i in range(firmware.WGT_COUNT)]
        stock = [struct.unpack_from("<I", base, firmware.WGT_REG - 0x10000000 + 4 * i)[0]
                 for i in range(firmware.WGT_COUNT)]
        self.assertEqual([i for i, p in enumerate(slots) if p], [i for i in keep if stock[i]])
        with self.assertRaisesRegex(ValueError, "no stock view"):
            firmware.patch(STOCK, fake_stub(gone=0x1025A0E1), drop_views=("nope_view",))
        with self.assertRaisesRegex(ValueError, "gone_view"):
            firmware.patch(STOCK, fake_stub(), drop_views=drop)
        with self.assertRaisesRegex(ValueError, "needs the stub"):
            firmware.patch(STOCK, drop_views=drop)

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_ota_image_empty_res_e(self):
        self.assertEqual(firmware.res_version(STOCK, firmware.RES_E_ID), 5)
        with tempfile.TemporaryDirectory() as tmp, self.assertRaisesRegex(ValueError, "would skip"):
            cli.ota_image(paths.firmware(), firmware.patch(STOCK, fake_stub()), Path(tmp), empty_res_e=True)
        app = firmware.patch(STOCK, fake_stub(), empty_res_e=True)
        self.assertEqual(firmware.res_version(app, firmware.RES_E_ID), 6)
        self.assertEqual(firmware.res_version(app, 10), 0x49)  # the others stay
        with tempfile.TemporaryDirectory() as tmp:
            image = cli.ota_image(paths.firmware(), app, Path(tmp), empty_res_e=True)
            paths.fwkit("verify", image)
            paths.fwkit("unpack", image, Path(tmp) / "u")
            self.assertEqual((Path(tmp) / "u/raw/res_e.bin.bin").read_bytes(), cli.EMPTY_SDFS)
            xml = (Path(tmp) / "u/ota.xml").read_text()
            self.assertIn("<file_name>res_e.bin</file_name>\n\t\t<file_size>0x60</file_size>", xml)
            self.assertRegex(xml, re.compile(r"res_e\.bin</file_name>(?:(?!</partition>).)*<version>0x6</version>", re.S))
            self.assertEqual(paths.app_from(image), app)

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_v10_face_and_refused_views(self):
        face, refuse, refused = 0x1025A121, 0x1025A0C1, 0x1025A140
        fields = (0x1025A0A1, 0x1025A0C1, 0x1025A0E1, 0x1025A100, 0, 0) + (SKIP,) * 5 + (0,) * 12 + (face, refuse, refused)
        stub = bytearray(b"WP2S" + struct.pack("<27I", 10, *fields) + bytes(0x100))
        struct.pack_into("<8H", stub, refused - 0x1025A080, 1, 22, 0, 0, 0, 0, 0, 0)
        out = firmware.patch(STOCK, bytes(stub), quiet_hog=True)
        table = struct.unpack_from("<I", out, firmware.VIEW_START_LITERALS[0] - 0x10000000)[0]
        procs = {}
        for at in range(table - 0x10000000, len(out) - firmware.VIEW_RECORD.size + 1, firmware.VIEW_RECORD.size):
            rec = firmware.VIEW_RECORD.unpack_from(out, at)
            procs.setdefault(rec[4], rec[1])
        self.assertEqual(procs[firmware.FACE_VIEW], face)
        self.assertEqual((procs[1], procs[22]), (refuse, refuse))
        self.assertNotIn(procs[0x14], (face, refuse))
        self.assertEqual(out[firmware.HOG_PRINT - 0x10000000:][:2], b"\x0d\xe0")

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_no_message_popup(self):
        out = firmware.patch(STOCK, no_message_popup=True)
        for at in firmware.MESSAGE_POPUPS:
            self.assertEqual(STOCK[at - 0x10000000:][:4], firmware.thumb_bl(at, firmware.MESSAGE_POPUP))
            self.assertEqual(out[at - 0x10000000:][:4], firmware.NOP_W)

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_v11_aod_hook(self):
        aod = 0x1025A161
        fields = (0x1025A0A1, 0x1025A0C1, 0x1025A0E1, 0x1025A100, 0, 0) + (SKIP,) * 5 + (0,) * 12 \
            + (0x1025A121, 0x1025A0C1, 0, aod)
        stub = bytearray(b"WP2S" + struct.pack("<28I", 11, *fields) + bytes(0x100))
        out = firmware.patch(STOCK, bytes(stub))
        self.assertEqual(out[firmware.AOD_CALL - 0x10000000:][:4], firmware.thumb_bl(firmware.AOD_CALL, aod & ~1))
        self.assertEqual(firmware.patch(STOCK, bytes(stub[:4]) + struct.pack("<I", 10) + bytes(stub[8:]))
                         [firmware.AOD_CALL - 0x10000000:][:4], firmware.thumb_bl(firmware.AOD_CALL, firmware.STOCK_AOD_ENTER))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_v12_key_and_settings_hooks(self):
        key, settings = 0x1025A181, 0x1025A1A1
        fields = (0x1025A0A1, 0x1025A0C1, 0x1025A0E1, 0x1025A100, 0, 0) + (SKIP,) * 5 + (0,) * 12 \
            + (0x1025A121, 0x1025A0C1, 0, 0, key, settings)
        stub = bytearray(b"WP2S" + struct.pack("<30I", 12, *fields) + bytes(0x100))
        out = firmware.patch(STOCK, bytes(stub))
        for lit, stock, hook in ((firmware.KEY_LITERAL, firmware.STOCK_KEY, key),
                                 (firmware.SETTINGS_LAYOUT, firmware.STOCK_SETTINGS_LAYOUT, settings)):
            self.assertEqual(struct.unpack_from("<I", STOCK, lit - 0x10000000)[0], stock)
            self.assertEqual(struct.unpack_from("<I", out, lit - 0x10000000)[0], hook)

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_blob_at_address(self):
        out = firmware.patch(STOCK, fake_stub(), blob=(0x10270000, b"fnt"))
        self.assertEqual(out[0x270000:], b"fnt\0")
        firmware.check_acth(bytearray(out))
        for at in (0x10200000, 0x10270002, 0x1034AFFE):
            with self.assertRaises(ValueError):
                firmware.patch(STOCK, fake_stub(), blob=(at, b"fnt"))

    def test_sdfs_sums_as_the_stock_checks(self):
        files = {"S.pkg": bytes(range(256)) * 7 + b"xyz", "L.pkg": b"\x01" * 4}
        img = firmware.sdfs(files)
        name, count, size, _, dir_sum, _ = struct.unpack_from("<12sIIIII", img)
        self.assertEqual((name.rstrip(b"\0"), count, size), (b"sdfs.bin", 2, len(img)))
        words = lambda b: sum(struct.unpack_from(f"<{len(b) // 4}I", b)) & 0xFFFFFFFF  # 0x101BB96A
        self.assertEqual(dir_sum, words(img[32:32 + 64]))
        for i, (n, body) in enumerate(files.items()):
            fname, off, fsize, _, _, fsum = struct.unpack_from("<12sIIIII", img, 32 * (i + 1))
            self.assertEqual((fname.rstrip(b"\0").decode(), img[off:off + fsize]), (n, body))
            self.assertEqual(fsum, words(body[:len(body) & ~3]))
            self.assertEqual(off % 512, 0)
        self.assertNotIn(firmware.res_e_version(img), (5, 6))
        with self.assertRaises(ValueError):
            firmware.sdfs({"a-very-long-name.pkg": b""})

    def test_motor_hook_encoding(self):
        # llvm-objdump of movw r12, #358; mul r3, r3, r12; lsrs r3, r3, #10; b.w 0x100FB4B4 at 0x10259F00
        hook = firmware.motor_hook(350)
        self.assertEqual(hook[:10], bytes.fromhex("40f2661c03fb0cf39b0a"))
        self.assertEqual(hook[10:], firmware.thumb_b_w(0x10259F0A, 0x100FB4B4))
        self.assertEqual(firmware.motor_hook(999)[:4], bytes.fromhex("40f2ff3c"))  # movw r12, #1023
        for permille in (1, 350, 999):
            k = firmware.motor_q10(permille)
            for p in range(256):
                self.assertLessEqual(abs((p * k >> 10) - p * permille // 1000), 1)
        self.assertEqual(255 * firmware.motor_q10(350) >> 10, 89)
        for bad in (0, 1000):
            with self.assertRaises(ValueError):
                firmware.motor_q10(bad)

    def test_changed_ranges(self):
        old = bytes(100)
        new = bytearray(old)
        new[3], new[10], new[60], new[61] = 1, 1, 1, 1
        self.assertEqual(firmware.changed_ranges(old, bytes(new)), [(3, 11), (60, 62)])
        self.assertEqual(firmware.changed_ranges(old, old), [])

    def test_ota_xml_set(self):
        xml = ("<v><version_code>0x10000</version_code></v><partition><file_name>a.bin</file_name><file_size>0x1</file_size>"
               "</partition><partition><file_name>b.bin</file_name><file_size>0x2</file_size></partition>")
        out = firmware.ota_xml_set(xml, "b.bin", file_size=0x30)
        self.assertIn("<file_name>a.bin</file_name><file_size>0x1</file_size>", out)
        self.assertIn("<file_name>b.bin</file_name><file_size>0x30</file_size>", out)
        self.assertIn("<version_code>0x10002</version_code>", firmware.ota_xml_set(xml, version_code=0x10002))
        with self.assertRaisesRegex(ValueError, "c.bin"):
            firmware.ota_xml_set(xml, "c.bin", file_size=1)
        with self.assertRaisesRegex(ValueError, "file_size"):
            firmware.ota_xml_set(xml, file_size=1)  # two of them: refuse

    def test_ota_xml_only(self):
        xml = ("<p><partitionsNum>3</partitionsNum>\n\t<partition><file_name>a.bin</file_name></partition>\n\t<partition>"
               "<file_name>TEMP.bin</file_name></partition>\n\t<partition><file_name>c.bin</file_name></partition>\n\t</p>")
        self.assertEqual(firmware.ota_xml_only(xml, "TEMP.bin"),
                         "<p><partitionsNum>1</partitionsNum>\n\t<partition><file_name>TEMP.bin</file_name></partition>\n\t</p>")

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_xz_chunks_match_stock_temp(self):
        with tempfile.TemporaryDirectory() as tmp:
            paths.fwkit("unpack", "--no-raw", paths.firmware(), tmp)
            stored = (Path(tmp) / "parts/TEMP.bin.part").read_bytes()
        raw, pos = bytearray(), 0
        while pos < len(stored):
            _, packed, _ = struct.unpack_from("<III", stored, pos + 4)
            raw += lzma.decompress(stored[pos + 16:pos + 16 + packed])
            pos += 16 + packed
        self.assertEqual(firmware.xz_chunks(bytes(raw)), stored)
        self.assertEqual(firmware.fix_aota_crc(bytes(raw)), bytes(raw))  # stock TEMP's CRCs are right
        stale = bytearray(raw)
        stale[0x1000] ^= 1
        self.assertNotEqual(firmware.fix_aota_crc(bytes(stale))[0x18:0x1C], raw[0x18:0x1C])
        with self.assertRaisesRegex(ValueError, "AOTA"):
            firmware.fix_aota_crc(bytes(0x1000))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_motor_only_patch(self):
        self.assertEqual(STOCK[0x259F00:0x25A000], bytes(0x100))
        out = firmware.patch(STOCK, motor=350, reserve=False)
        self.assertEqual(len(out), len(STOCK))
        firmware.check_acth(out)
        self.assertEqual(out[0xFB398:0xFB39C], firmware.thumb_bl(0x100FB398, 0x10259F00))
        self.assertEqual(out[0x259F00:0x259F0E], firmware.motor_hook(350))
        self.assertEqual(struct.unpack_from("<I", out, 0x18)[0], 0x259F10 - 0x200)
        self.assertEqual([(a, b) for a, b in firmware.changed_ranges(STOCK, out)],
                         [(0x18, 0x24), (0xFB398, 0xFB39C), (0x259F00, 0x259F0E)])
        with_stub = firmware.patch(STOCK, fake_stub(), motor=350)
        self.assertEqual(with_stub[0x259F00:0x259F0E], firmware.motor_hook(350))
        with self.assertRaisesRegex(ValueError, "stub"):
            firmware.patch(STOCK, fake_stub(), motor=350, reserve=False)

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_weak_row_patch(self):
        out = firmware.patch(STOCK, fake_stub(), weak=350)
        u32 = lambda a: struct.unpack_from("<I", out, a - 0x10000000)[0]
        self.assertEqual(struct.unpack_from("<4I", out, 0x259E80), (255, 250, 0, 89))
        self.assertEqual(out[0x259E90:0x259E90 + 14], b"%s\n%s\nWeak\n%s\0")
        # the roller shows Weak at index 2, Off at 3: hooks swap 2 <-> 3 between index and level
        hooks = {firmware.STOCK_PREVIEW: 0x10259EA0, firmware.STOCK_SET_LEVEL: 0x10259EB4,
                 firmware.STOCK_GET_LEVEL: 0x10259EC8}
        calls = [(a, k, firmware.STOCK_PREVIEW) for a, k in firmware.PREVIEW_CALLS]
        calls += [(a, "bl", firmware.STOCK_SET_LEVEL) for a in firmware.SET_LEVEL_CALLS]
        calls += [(a, "bl", firmware.STOCK_GET_LEVEL) for a in firmware.GET_LEVEL_CALLS]
        for at, kind, stock in calls:
            enc = firmware.thumb_bl if kind == "bl" else firmware.thumb_b_w
            self.assertEqual(out[at - 0x10000000:at - 0x10000000 + 4], enc(at, hooks[stock]), hex(at))
        self.assertEqual(out[0x259EA0:0x259EAE], firmware.SWAP_2_3)
        self.assertEqual(out[0x259EAE:0x259EB2], firmware.thumb_b_w(0x10259EAE, firmware.STOCK_PREVIEW))
        self.assertEqual(out[0x259EC8:0x259ECA] + out[0x259EDC:0x259EDE], b"\x08\xb5\x08\xbd")
        # setlist_view's subtitle: level 3 -> {"Weak", 0} at 0x10259EF0, others stay view + 0x1AC + level * 8
        self.assertEqual(out[0xB54B2:0xB54B6], firmware.thumb_bl(firmware.SETLIST_SUBTITLE, 0x10259EE0))
        self.assertEqual(out[0xB54B8:0xB54BC], firmware.NOP_W)
        self.assertEqual(out[0x259EF0:0x259EFD], struct.pack("<II", 0x10259EF8, 0) + b"Weak\0")
        self.assertEqual([u32(a) for a in firmware.LEVELS_LITERALS], [0x10259E80] * 2)
        self.assertEqual([u32(a) for a in firmware.ROLLER_FORMAT_LITERALS], [0x10259E90] * 2)
        self.assertEqual([out[a - 0x10000000:a - 0x10000000 + 2] for a in firmware.LEVELS_BOUNDS], [b"\x03\x2b"] * 2)
        self.assertEqual(out[0xBB892:0xBB894], b"\x02\x29")
        base = firmware.patch(STOCK, fake_stub())
        self.assertEqual({i & ~3 for i in range(0x200, 0x259E80) if out[i] != base[i]},
                         {0xE17CC, 0xE17F0, 0xE17F8, 0xE1810, 0xBBADC, 0xBBBD0, 0xBB890}
                         | {(at - 0x10000000 + i) & ~3 for at, _, _ in calls for i in range(4)}
                         | {0xB54B0, 0xB54B4, 0xB54B8})
        plain = firmware.patch(STOCK, weak=350, reserve=False)
        firmware.check_acth(plain)
        self.assertGreaterEqual(struct.unpack_from("<I", plain, 0x18)[0] + 0x200, 0x259EFD)
        with self.assertRaises(ValueError):
            firmware.patch(STOCK, weak=1000, reserve=False)

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_applist_needs_thumb(self):
        with self.assertRaisesRegex(ValueError, "stub"):
            firmware.patch(STOCK, fake_stub(applist=0x1025A120))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_emoji_rom_appended_and_pointed_at(self):
        font = emoji.build({0x1F308: bytes(emoji.GLYPH)})
        out = bytearray(firmware.STUB_OFFSET) + b"WP2S" + struct.pack("<I", 14) + bytes(firmware.STUB_HEADER_V14.size)
        firmware.add_emoji(out, font)
        at = struct.unpack_from("<I", out, firmware.STUB_OFFSET + firmware.STUB_HEADER_V13.size)[0] - 0x10000000
        self.assertEqual(at % 4, 0)
        self.assertEqual(bytes(out[at:at + 4]), b"WP2E")
        self.assertEqual(bytes(out[at:]).rstrip(b"\0"), emoji.rom(font).rstrip(b"\0"))
        old = bytearray(firmware.STUB_OFFSET) + b"WP2S" + struct.pack("<I", 13) + bytes(0x80)
        with self.assertRaises(ValueError):
            firmware.add_emoji(old, font)

    def test_stub_too_big_rejected(self):
        with self.assertRaises(ValueError):
            firmware.patch(STOCK, fake_stub() + bytes(firmware.STUB_MAX))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_stub_header_checked(self):
        with self.assertRaisesRegex(ValueError, "stub"):
            firmware.patch(STOCK, b"XXXX" + fake_stub()[4:])
        with self.assertRaisesRegex(ValueError, "stub"):
            firmware.patch(STOCK, fake_stub(boot=0x1025A0A0))
        for bad in (dict(ble=0x1025A0C0), dict(view_proc=0x10000001), dict(view_name=0x1025A080 + len(fake_stub())),
                    dict(applist=0x1025A081 + 0x4000)):
            with self.subTest(**bad), self.assertRaisesRegex(ValueError, "stub"):
                firmware.patch(STOCK, fake_stub(**bad))

    def test_proc_types_patched(self):
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(types=type_table()))
        for lit in firmware.PROC_TYPES_LITERALS:
            self.assertEqual(struct.unpack_from("<I", out, lit - 0x10000000)[0], TYPES_AT)
        older = synthetic_app()
        firmware.add_stub(older, fake_stub(guard=(SKIP,) * 5))
        for lit in firmware.PROC_TYPES_LITERALS:
            self.assertEqual(struct.unpack_from("<I", older, lit - 0x10000000)[0], firmware.PROC_TYPES)

    def test_proc_list_hook_patched(self):
        at = PROC_LIST_CALL - 0x10000000
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(types=type_table(), proc_list=0x1025A0C1))
        self.assertEqual(out[at:at + 4], firmware.thumb_bl(PROC_LIST_CALL, 0x1025A0C0))
        plain = synthetic_app()
        firmware.add_stub(plain, fake_stub(types=type_table()))
        self.assertEqual(plain[at:at + 4], firmware.thumb_bl(PROC_LIST_CALL, STOCK_IMAGE_LIST))
        with self.assertRaisesRegex(ValueError, "stub"):
            firmware.add_stub(synthetic_app(), fake_stub(types=type_table(), proc_list=0x1025A0C0))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_proc_list_call_is_stock(self):
        at = PROC_LIST_CALL - 0x10000000
        self.assertEqual(STOCK[at:at + 4], firmware.thumb_bl(PROC_LIST_CALL, STOCK_IMAGE_LIST))

    def test_image_hooks_patched(self):
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(types=type_table(), image_cf=0x1025A0C1, image_unpack=0x1025A0E1))
        for call, hook in (*((c, 0x1025A0C0) for c in IMAGE_CF_CALLS), (IMAGE_UNPACK_CALL, 0x1025A0E0)):
            at = call - 0x10000000
            self.assertEqual(out[at:at + 4], firmware.thumb_bl(call, hook))
        for bad in (dict(image_cf=0x1025A0C0, image_unpack=0x1025A0E1), dict(image_cf=0x1025A0C1, image_unpack=0x1025A0E0)):
            with self.subTest(**bad), self.assertRaisesRegex(ValueError, "stub"):
                firmware.add_stub(synthetic_app(), fake_stub(types=type_table(), **bad))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_image_calls_are_stock(self):
        for call, target in (*((c, STOCK_IMAGE_CF) for c in IMAGE_CF_CALLS), (IMAGE_UNPACK_CALL, STOCK_IMAGE_UNPACK)):
            at = call - 0x10000000
            self.assertEqual(STOCK[at:at + 4], firmware.thumb_bl(call, target))

    def test_source_hook_patched(self):
        at = SOURCE_UNKNOWN - 0x10000000
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(types=type_table(), source=0x1025A0C1))
        self.assertEqual(out[at:at + 4], firmware.thumb_b_w(SOURCE_UNKNOWN, 0x1025A0C0))
        with self.assertRaisesRegex(ValueError, "stub"):
            firmware.add_stub(synthetic_app(), fake_stub(types=type_table(), source=0x1025A0C0))

    def test_wake_hook_patched(self):
        at = WAKE_CALL - 0x10000000
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(types=type_table(), wake=0x1025A0C1))
        self.assertEqual(out[at:at + 4], firmware.thumb_bl(WAKE_CALL, 0x1025A0C0))
        older = synthetic_app()
        firmware.add_stub(older, fake_stub(types=type_table()))
        self.assertEqual(older[at:at + 4], firmware.thumb_bl(WAKE_CALL, STOCK_RESUME))
        for bad in (0x1025A0C0, 0x100C286D):
            with self.subTest(wake=hex(bad)), self.assertRaisesRegex(ValueError, "stub"):
                firmware.add_stub(synthetic_app(), fake_stub(types=type_table(), wake=bad))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_wake_call_is_stock(self):
        # late-resume (launcher message 0x28): the return-to-face check, then AOD exit, unconditionally
        at = WAKE_CALL - 0x10000000
        self.assertEqual(STOCK[at:at + 8], firmware.thumb_bl(WAKE_CALL, STOCK_RESUME)
                         + firmware.thumb_bl(WAKE_CALL + 4, 0x10067828))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_source_branch_is_stock(self):
        at = SOURCE_UNKNOWN - 0x10000000
        self.assertEqual(STOCK[at:at + 4], MVN_R0_15)

    def test_proc_types_checked(self):
        own = lambda *fields: struct.pack("<6I", *fields)
        for name, table in (("stock types changed", type_table(stock=b"\1" + bytes(0x5F))),
                            ("no 0xff end", type_table(sentinel=(0xFFFF, SKIP, SKIP, SKIP, SKIP, 0))),
                            ("0xff matches and calls 0", type_table(sentinel=(0xFF, 0, 0, 0, 0, 0))),
                            ("handler outside the stub", type_table(added=own(6, 0x100E2639, SKIP, SKIP, SKIP, 0))),
                            ("handler without Thumb", type_table(added=own(6, SKIP & ~1, SKIP, SKIP, SKIP, 0)))):
            with self.subTest(name), self.assertRaisesRegex(ValueError, "type table"):
                firmware.add_stub(synthetic_app(), fake_stub(types=table))

    @skipUnless(HAVE_STOCK and BUILT_STUB.is_file(), "needs JX402_V1.0.0.73.bin and scripts/build-fw")
    def test_unknown_proc_type_is_skipped(self):
        stock = firmware.PROC_TYPES
        # the stock ends its table with 0xFFFF but stops at 0xFF: type 4 would match a property row 55 entries past it
        self.assertEqual(lookup(STOCK, stock, 4), 0x101F4294)
        out = firmware.patch(STOCK, BUILT_STUB.read_bytes())
        table = struct.unpack_from("<I", out, firmware.PROC_TYPES_LITERALS[0] - 0x10000000)[0]
        self.assertNotEqual(table, stock)
        for kind in range(0x10000):
            at = lookup(out, table, kind, limit=16)
            if kind < 4:
                self.assertEqual(out[at - 0x10000000:at - 0x10000000 + 0x18],
                                 STOCK[stock - 0x10000000 + 0x18 * kind:stock - 0x10000000 + 0x18 * (kind + 1)])
            elif kind in (4, 5, 6, 7, 0xFF):  # the stub's types; the end, matched by a face of that type
                self.assertTrue(0x1025A080 <= at < 0x1025A080 + len(BUILT_STUB.read_bytes()))
                self.assertEqual(struct.unpack_from("<H", out, at - 0x10000000)[0], kind)
            else:
                self.assertIsNone(at)

    def test_wf_guard_calls_patched(self):
        hooks = (0x1025A0A1, 0x1025A0C1, 0x1025A0E1, 0x1025A0F1, 0x1025A111)
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(guard=hooks))
        v1 = synthetic_app()
        firmware.add_stub(v1, fake_stub())
        for at, stock, hook in firmware.GUARD_WP2:
            o = at - 0x10000000
            self.assertEqual(out[o:o + 4], firmware.thumb_bl(at, hooks[hook] & ~1), hex(at))
            self.assertEqual(v1[o:o + 4], firmware.thumb_bl(at, stock), hex(at))
        for i in range(5):
            bad = list(hooks)
            bad[i] &= ~1
            with self.assertRaisesRegex(ValueError, "stub"):
                firmware.add_stub(synthetic_app(), fake_stub(guard=tuple(bad)))

    @skipUnless(HAVE_STOCK, "needs JX402_V1.0.0.73.bin")
    def test_wf_guard_calls_are_stock(self):
        for at, stock, _ in firmware.GUARD_WP2:
            self.assertEqual(STOCK[at - 0x10000000:at - 0x10000000 + 4], firmware.thumb_bl(at, stock), hex(at))

    def test_wp3_guard_calls_patched(self):
        hooks = [0x102BD29D, 0x102BD2A1, 0x102BD2A9, 0x102BD2B1, 0x102BD2B9]
        app = bytearray(firmware.WP3_STUB_OFFSET)
        for at, stock, _ in firmware.GUARD_WP3:
            app[at - 0x10000000:at - 0x10000000 + 4] = firmware.thumb_bl(at, stock)
        out = bytearray(app)
        firmware.add_stub_wp3(out, wp3_stub(hooks))
        changed = set()
        for at, _, hook in firmware.GUARD_WP3:
            o = at - 0x10000000
            self.assertEqual(out[o:o + 4], firmware.thumb_bl(at, hooks[hook] & ~1), hex(at))
            changed.update(range(o, o + 4))
        self.assertLessEqual({i for i in range(len(app)) if out[i] != app[i]}, changed)
        for bad in (b"WP2S" + wp3_stub(hooks)[4:], wp3_stub([hooks[0] & ~1, *hooks[1:]]),
                    wp3_stub([*hooks[:4], 0x1025A0C1])):
            with self.assertRaisesRegex(ValueError, "stub"):
                firmware.add_stub_wp3(bytearray(app), bad)

    def test_wp3_v2_patches_applist_and_view_table(self):
        app = wp3_synthetic_app()
        out = bytearray(app)
        stub = wp3_stub_v2()
        firmware.add_stub_wp3(out, stub)
        base = firmware.WP3_STUB_OFFSET
        self.assertEqual(out[base:base + len(stub)], stub)
        table = (base + len(stub) + 7) & ~7
        size = firmware.WP3_VIEW_TABLE_END - firmware.WP3_VIEW_TABLE
        stock_table = firmware.WP3_VIEW_TABLE - 0x10000000
        self.assertEqual(out[table:table + size], app[stock_table:stock_table + size])
        rec = out[table + size:]
        self.assertEqual(len(rec), 20)
        self.assertEqual(firmware.WP3_VIEW_RECORD.unpack(rec), (WP3_NAME, WP3_HOOKS[7], 0, 0x147, 0x102, 466, 466))
        for lit in firmware.WP3_VIEW_START_LITERALS:
            self.assertEqual(struct.unpack_from("<I", out, lit - 0x10000000)[0], 0x10000000 + table)
        for lit in firmware.WP3_VIEW_END_LITERALS:
            self.assertEqual(struct.unpack_from("<I", out, lit - 0x10000000)[0], 0x10000000 + len(out))
        for (slot, _), hook in zip(firmware.WP3_APPLIST, WP3_HOOKS[5:7]):
            self.assertEqual(struct.unpack_from("<I", out, slot - 0x10000000)[0], hook, hex(slot))
        sites = set()
        for at, _, hook in firmware.GUARD_WP3:
            o = at - 0x10000000
            self.assertEqual(out[o:o + 4], firmware.thumb_bl(at, WP3_HOOKS[hook] & ~1), hex(at))
            sites.update(range(o, o + 4))
        for at in (*firmware.WP3_VIEW_START_LITERALS, *firmware.WP3_VIEW_END_LITERALS,
                   *(slot for slot, _ in firmware.WP3_APPLIST)):
            sites.update(range(at - 0x10000000, at - 0x10000000 + 4))
        self.assertLessEqual({i for i in range(len(app)) if out[i] != app[i]}, sites)

    def test_wp3_v3_adds_boot_ble_and_heap(self):
        app = wp3_synthetic_app()
        for lit in firmware.WP3_HEAP_LITERALS:
            struct.pack_into("<I", app, lit - 0x10000000, firmware.WP3_HEAP_OLD)
        for at, target in ((firmware.WP3_BOOT_CALL, firmware.WP3_STOCK_HEAP_INIT),
                           (firmware.WP3_BLE_CALL, firmware.WP3_STOCK_BLE_READ)):
            app[at - 0x10000000:at - 0x10000000 + 4] = firmware.thumb_bl(at, target)
        boot, ble = 0x102BD2E5, 0x102BD2F1
        out = bytearray(app)
        stub = wp3_stub_v3(boot=boot, ble=ble)
        firmware.add_stub_wp3(out, stub)
        for lit in firmware.WP3_HEAP_LITERALS:
            self.assertEqual(struct.unpack_from("<I", out, lit - 0x10000000)[0], 0x635B00, hex(lit))
        self.assertEqual(firmware.WP3_HEAP_OLD - firmware.WP3_HEAP_NEW, 0x1000)
        o = firmware.WP3_BOOT_CALL - 0x10000000
        self.assertEqual(out[o:o + 4], firmware.thumb_bl(firmware.WP3_BOOT_CALL, boot & ~1))
        o = firmware.WP3_BLE_CALL - 0x10000000
        self.assertEqual(out[o:o + 4], firmware.thumb_bl(firmware.WP3_BLE_CALL, ble & ~1))
        # everything version 2 does still happens
        for (slot, _), hook in zip(firmware.WP3_APPLIST, WP3_HOOKS[5:7]):
            self.assertEqual(struct.unpack_from("<I", out, slot - 0x10000000)[0], hook, hex(slot))
        self.assertEqual(firmware.WP3_VIEW_RECORD.unpack(out[-20:])[3], 0x147)
        for bad in (wp3_stub_v3(boot=boot & ~1, ble=ble), wp3_stub_v3(boot=boot, ble=0x1025A0C1)):
            with self.assertRaisesRegex(ValueError, "stub"):
                firmware.add_stub_wp3(bytearray(app), bad)
        # a v3 stub needs the stock bytes at the boot and BLE calls too
        with self.assertRaisesRegex(ValueError, "unexpected bytes"):
            firmware.add_stub_wp3(wp3_synthetic_app(), stub)

    def test_wp3_v6_adds_the_full_size_widget(self):
        out = bytearray(wp3_v4_synthetic_app())
        for site, stock in firmware.WP3_GOAL_SITES:
            struct.pack_into("<I", out, site - 0x10000000, stock)
        firmware.add_stub_wp3(out, wp3_stub_v6())
        lit = struct.unpack_from("<I", out, firmware.WP3_WGT_LITERAL - 0x10000000)[0]
        self.assertEqual(struct.unpack_from("<H", out, firmware.WP3_WGT_BOUND - 0x10000000)[0], 0x2819)
        table = struct.unpack_from("<26I", out, lit - 0x10000000)
        self.assertEqual(table[24:], (0x102BD280 + 0x60, 0x102BD280 + 0x80))
        bad = bytearray(wp3_stub_v6())
        bad[0x80] = 0x18  # the second entry must be the next id
        with self.assertRaisesRegex(ValueError, "widget id"):
            firmware.add_stub_wp3(bytearray(wp3_v4_synthetic_app()), bytes(bad))

    def test_wp3_v7_adds_the_crown_hook(self):
        app = bytearray(wp3_v4_synthetic_app())
        for site, stock in firmware.WP3_GOAL_SITES:
            struct.pack_into("<I", app, site - 0x10000000, stock)
        at = firmware.WP3_CROWN_CALL - 0x10000000
        app[at:at + 4] = firmware.WP3_STOCK_CROWN
        out = bytearray(app)
        firmware.add_stub_wp3(out, wp3_stub_v7())
        self.assertEqual(out[at:at + 4], firmware.thumb_bl(firmware.WP3_CROWN_CALL, 0x102BD2E8))
        self.assertEqual(struct.unpack_from("<H", out, firmware.WP3_WGT_BOUND - 0x10000000)[0], 0x2819)
        v6 = bytearray(app)
        firmware.add_stub_wp3(v6, wp3_stub_v6())
        self.assertEqual(v6[at:at + 4], firmware.WP3_STOCK_CROWN)
        for bad in (wp3_stub_v7(crown=0x102BD2E8), wp3_stub_v7(crown=0x1025A0C1)):  # no Thumb bit, outside the stub
            with self.assertRaisesRegex(ValueError, "stub header"):
                firmware.add_stub_wp3(bytearray(app), bad)
        stale = bytearray(app)
        stale[at:at + 4] = bytes.fromhex("c4e90c21")
        with self.assertRaisesRegex(ValueError, "unexpected bytes"):
            firmware.add_stub_wp3(stale, wp3_stub_v7())

    def wp3_v9_app(self):
        app = bytearray(wp3_v4_synthetic_app())
        for site, stock in firmware.WP3_GOAL_SITES:
            struct.pack_into("<I", app, site - 0x10000000, stock)
        at = firmware.WP3_CROWN_CALL - 0x10000000
        app[at:at + 4] = firmware.WP3_STOCK_CROWN
        for i, site in enumerate(firmware.WP3_ACCENT_SITES):
            app[site - 0x10000000:site - 0x10000000 + 4] = movw(i % 12, firmware.WP3_STOCK_ACCENT)
        at = firmware.WP3_EDITOR_CALL - 0x10000000
        app[at:at + 4] = firmware.thumb_bl(firmware.WP3_EDITOR_CALL, firmware.WP3_STOCK_SET_COLOR)
        for site, stock in (*firmware.WP3_NOTICE_CALLS, *self.notice_list_sites()):
            app[site - 0x10000000:site - 0x10000000 + 4] = firmware.thumb_bl(site, stock)
        struct.pack_into("<I", app, firmware.WP3_NOTICE_PROC_WORD - 0x10000000, firmware.WP3_NOTICE_PROC)
        struct.pack_into("<I", app, firmware.WP3_NOTICE_LIST_CLOSE_WORD - 0x10000000, firmware.WP3_NOTICE_LIST_CLOSE)
        return app

    def test_thumb_movw_reg(self):
        for reg in range(15):
            self.assertEqual(firmware.thumb_movw_reg(movw(reg, 0xFA23), 0xFA23), reg)
        self.assertIsNone(firmware.thumb_movw_reg(movw(3, 0xFA22), 0xFA23))
        self.assertIsNone(firmware.thumb_movw_reg(movw(3, 0xFA23)[:2] + b"\x23\x83", 0xFA23))  # bit 15 of hw2
        hw1, hw2 = struct.unpack("<HH", movw(3, 0xFA23))
        self.assertIsNone(firmware.thumb_movw_reg(struct.pack("<HH", hw1 | 0x80, hw2), 0xFA23))  # movt

    def test_wp3_v9_patches_the_accent_sites_and_the_editor(self):
        app = self.wp3_v9_app()
        out = bytearray(app)
        firmware.add_stub_wp3(out, wp3_stub_v9())
        for i, site in enumerate(firmware.WP3_ACCENT_SITES):
            at = site - 0x10000000
            self.assertEqual(out[at:at + 4], firmware.thumb_bl(site, WP3_THUNKS[i % 12] & ~1), hex(site))
        at = firmware.WP3_EDITOR_CALL - 0x10000000
        self.assertEqual(out[at:at + 4], firmware.thumb_bl(firmware.WP3_EDITOR_CALL, 0x102BD2EC))
        # the crown hook of version 7 still goes in
        at = firmware.WP3_CROWN_CALL - 0x10000000
        self.assertEqual(out[at:at + 4], firmware.thumb_bl(firmware.WP3_CROWN_CALL, 0x102BD2E8))
        # a v8 stub leaves every accent site and the editor call stock
        v7 = bytearray(app)
        firmware.add_stub_wp3(v7, wp3_stub_v8())
        for site in (*firmware.WP3_ACCENT_SITES, firmware.WP3_EDITOR_CALL):
            self.assertEqual(v7[site - 0x10000000:site - 0x10000000 + 4], app[site - 0x10000000:site - 0x10000000 + 4])

    def test_wp3_v9_checks_the_header(self):
        app = self.wp3_v9_app()
        for bad in (wp3_stub_v9(table=0x102BD280 + 0x102),  # not 4-aligned
                    wp3_stub_v9(table=0x102BD280 + 0x1C0 - 0x2C),  # runs past the stub
                    wp3_stub_v9(editor=0x102BD2EC),  # no Thumb bit
                    wp3_stub_v9(thunks=[*WP3_THUNKS[:11], 0x1025A0C1])):  # a thunk outside the stub
            with self.assertRaisesRegex(ValueError, "stub header"):
                firmware.add_stub_wp3(bytearray(app), bad)

    def test_wp3_v9_refuses_stale_bytes(self):
        app = self.wp3_v9_app()
        site = firmware.WP3_ACCENT_SITES[5]
        for insn in (movw(5, 0xFA24), movw(12, 0xFA23)):  # another color; a register with no thunk
            stale = bytearray(app)
            stale[site - 0x10000000:site - 0x10000000 + 4] = insn
            with self.assertRaisesRegex(ValueError, "unexpected bytes"):
                firmware.add_stub_wp3(stale, wp3_stub_v9())
        stale = bytearray(app)
        at = firmware.WP3_EDITOR_CALL - 0x10000000
        stale[at:at + 4] = firmware.thumb_bl(firmware.WP3_EDITOR_CALL, firmware.WP3_STOCK_SET_COLOR + 4)
        with self.assertRaisesRegex(ValueError, "unexpected bytes"):
            firmware.add_stub_wp3(stale, wp3_stub_v9())

    @skipUnless(STOCK_WP3 is not None, "needs the stock jx402_08 1.0.1.77 app.bin (or WP3_STOCK_APP)")
    def test_wp3_stock_accent_sites(self):
        img = STOCK_WP3
        found = [0x10000000 + at for at in range(0, len(img) - 4, 2)
                 if firmware.thumb_movw_reg(img[at:at + 4], firmware.WP3_STOCK_ACCENT) is not None]
        # every `movw rN, #0xFA23` of the image is a patched site or one of the seven that stay stock
        self.assertEqual(sorted(found), sorted(firmware.WP3_ACCENT_SITES + WP3_ACCENT_KEPT))
        self.assertEqual(len(firmware.WP3_ACCENT_SITES), 68)
        for site in firmware.WP3_ACCENT_SITES:
            self.assertLess(firmware.thumb_movw_reg(img[site - 0x10000000:site - 0x10000000 + 4], 0xFA23), 12)
        at = firmware.WP3_EDITOR_CALL - 0x10000000
        self.assertEqual(img[at:at + 4], firmware.thumb_bl(firmware.WP3_EDITOR_CALL, firmware.WP3_STOCK_SET_COLOR))
        out = firmware.patch_wp3(img, wp3_stub_v9())
        firmware.check_acth(out)
        self.assertEqual(out[at:at + 4], firmware.thumb_bl(firmware.WP3_EDITOR_CALL, 0x102BD2EC))

    @skipUnless(STOCK_WP3 is not None, "needs the stock jx402_08 1.0.1.77 app.bin (or WP3_STOCK_APP)")
    def test_wp3_stock_bytes_at_the_crown_site(self):
        img = STOCK_WP3
        at = firmware.WP3_CROWN_CALL - 0x10000000
        # movs r1, #0; strd r2, r1, [r4, #0x34]; str r1, [r4, #0x30]: the vertical branch, which leaves [r4, #0x3c]
        self.assertEqual(img[at - 2:at + 6], bytes.fromhex("0021") + firmware.WP3_STOCK_CROWN + bytes.fromhex("2163"))
        # the horizontal branch 0x10137926 clears [r4, #0x3c] (`strne r1, [r4, #0x3c]`)
        self.assertEqual(img[0x1013792E - 0x10000000:0x10137930 - 0x10000000], bytes.fromhex("e163"))
        out = firmware.patch_wp3(img, wp3_stub_v7())
        firmware.check_acth(out)
        self.assertEqual(out[at:at + 4], firmware.thumb_bl(firmware.WP3_CROWN_CALL, 0x102BD2E8))
        self.assertEqual(out[at - 2:at] + out[at + 4:at + 6], bytes.fromhex("00212163"))

    def test_wp3_v8_adds_the_notification_hooks(self):
        out = bytearray(wp3_v4_synthetic_app())
        for site, stock in firmware.WP3_GOAL_SITES:
            struct.pack_into("<I", out, site - 0x10000000, stock)
        for site, stock in firmware.WP3_NOTICE_CALLS:
            out[site - 0x10000000:site - 0x10000000 + 4] = firmware.thumb_bl(site, stock)
        struct.pack_into("<I", out, firmware.WP3_NOTICE_PROC_WORD - 0x10000000, firmware.WP3_NOTICE_PROC)
        at = firmware.WP3_CROWN_CALL - 0x10000000
        out[at:at + 4] = firmware.WP3_STOCK_CROWN
        struct.pack_into("<I", out, firmware.WP3_NOTICE_LIST_CLOSE_WORD - 0x10000000, firmware.WP3_NOTICE_LIST_CLOSE)
        for site, stock in self.notice_list_sites():
            out[site - 0x10000000:site - 0x10000000 + 4] = firmware.thumb_bl(site, stock)
        firmware.add_stub_wp3(out, wp3_stub_v8())
        for (site, _), hook in zip(self.notice_list_sites(), self.notice_list_hooks()):
            self.assertEqual(out[site - 0x10000000:site - 0x10000000 + 4], firmware.thumb_bl(site, hook & ~1))
        self.assertEqual(struct.unpack_from("<I", out, firmware.WP3_NOTICE_LIST_CLOSE_WORD - 0x10000000)[0],
                         WP3_NOTICE_LIST_CLOSE_HOOK)
        for (site, _), hook in zip(firmware.WP3_NOTICE_CALLS, (0x102BD2E9, 0x102BD2ED, 0x102BD2F5)):
            self.assertEqual(out[site - 0x10000000:site - 0x10000000 + 4], firmware.thumb_bl(site, hook & ~1))
        self.assertEqual(struct.unpack_from("<I", out, firmware.WP3_NOTICE_PROC_WORD - 0x10000000)[0], 0x102BD2F9)

    @staticmethod
    def notice_list_sites():
        return [(firmware.WP3_NOTICE_LIST_CALL, firmware.WP3_NOTICE_FOCUS),
                (firmware.WP3_NOTICE_DETAIL_CALL, firmware.WP3_NOTICE_FOCUS),
                *((site, firmware.WP3_NOTICE_DELETE) for site in firmware.WP3_NOTICE_DELETE_CALLS),
                (firmware.WP3_NOTICE_CLEAR_CALL, firmware.WP3_NOTICE_CLEAR)]

    @staticmethod
    def notice_list_hooks():
        a, b, c, d = WP3_NOTICE_LIST_HOOKS
        return [a, b, c, c, c, d]

    def test_wp3_stock_bytes_at_every_v8_site(self):
        img = STOCK_WP3
        if img is None:
            self.skipTest("no stock Watch 3 Pro app")
        for site, stock in self.notice_list_sites():
            self.assertEqual(img[site - 0x10000000:site - 0x10000000 + 4], firmware.thumb_bl(site, stock), hex(site))
        for site, stock in firmware.WP3_NOTICE_CALLS:
            self.assertEqual(img[site - 0x10000000:site - 0x10000000 + 4], firmware.thumb_bl(site, stock))
        self.assertEqual(struct.unpack_from("<I", img, firmware.WP3_NOTICE_PROC_WORD - 0x10000000)[0], firmware.WP3_NOTICE_PROC)
        self.assertEqual(img.count(struct.pack("<I", firmware.WP3_NOTICE_PROC)), 1)
        self.assertEqual(struct.unpack_from("<I", img, firmware.WP3_NOTICE_LIST_CLOSE_WORD - 0x10000000)[0],
                         firmware.WP3_NOTICE_LIST_CLOSE)
        self.assertEqual(img.count(struct.pack("<I", firmware.WP3_NOTICE_LIST_CLOSE)), 1)

    def test_wp3_v4_adds_widget_registry_and_pages(self):
        app = wp3_v4_synthetic_app()
        out = bytearray(app)
        stub = wp3_stub_v4()
        firmware.add_stub_wp3(out, stub)
        lit = struct.unpack_from("<I", out, firmware.WP3_WGT_LITERAL - 0x10000000)[0]
        self.assertEqual(struct.unpack_from("<H", out, firmware.WP3_WGT_BOUND - 0x10000000)[0], 0x2818)
        table = struct.unpack_from("<25I", out, lit - 0x10000000)
        self.assertEqual(table[:24], tuple(0x10200000 + 0x40 * i for i in range(24)))
        self.assertEqual(table[24], 0x102BD280 + 0x40)
        self.assertEqual(len(out), lit - 0x10000000 + 25 * 4)
        # the view table ends after the menu and the 24 page records, before the registry
        end = struct.unpack_from("<I", out, firmware.WP3_VIEW_END_LITERALS[0] - 0x10000000)[0]
        size = firmware.WP3_VIEW_RECORD.size
        ids = [firmware.WP3_VIEW_RECORD.unpack_from(out, end - 0x10000000 - size * (25 - i))[3] for i in range(25)]
        self.assertEqual(ids, [0x147, *range(0x151, 0x169)])
        self.assertLessEqual(end, lit)
        for bad in (wp3_stub_v4(wid=0x17), wp3_stub_v4(size_class=5), wp3_stub_v4(tap=0x1025A0C1)):
            with self.assertRaisesRegex(ValueError, "stub"):
                firmware.add_stub_wp3(bytearray(app), bad)
        # a v4 stub needs the stock literal and bound
        stale = bytearray(app)
        struct.pack_into("<H", stale, firmware.WP3_WGT_BOUND - 0x10000000, 0x2818)
        with self.assertRaisesRegex(ValueError, "unexpected bytes"):
            firmware.add_stub_wp3(stale, stub)

    def test_wp3_v4_constants_match_the_model(self):
        m = MODEL_WP3
        self.assertEqual((hexes(m["wgt_reg"]), hexes(m["wgt_free_id"])), (firmware.WP3_WGT_REG, firmware.WP3_WGT_ID))
        self.assertEqual((hexes(m["wgt_reg_literal"]), hexes(m["wgt_reg_bound"])),
                         (firmware.WP3_WGT_LITERAL, firmware.WP3_WGT_BOUND))
        self.assertEqual(hexes(m["page_view_base"]), firmware.WP3_PAGE_VIEWS[0])
        self.assertEqual(hexes(m["app_slots"]), len(firmware.WP3_PAGE_VIEWS))

    @skipUnless(STOCK_WP3 is not None, "needs the stock jx402_08 1.0.1.77 app.bin (or WP3_STOCK_APP)")
    def test_wp3_stock_bytes_at_every_v4_site(self):
        img = STOCK_WP3
        self.assertEqual(struct.unpack_from("<I", img, firmware.WP3_WGT_LITERAL - 0x10000000)[0], firmware.WP3_WGT_REG)
        self.assertEqual(struct.unpack_from("<H", img, firmware.WP3_WGT_BOUND - 0x10000000)[0], 0x2817)
        out = firmware.patch_wp3(img, wp3_stub_v4())
        firmware.check_acth(out)
        changed = firmware.changed_ranges(img, out[:len(img)])
        sites = [0x18, *(a - 0x10000000 for a, _, _ in firmware.GUARD_WP3)]
        sites += [a - 0x10000000 for a in (*firmware.WP3_HEAP_LITERALS, firmware.WP3_BOOT_CALL, firmware.WP3_BLE_CALL,
                                           *firmware.WP3_VIEW_START_LITERALS, *firmware.WP3_VIEW_END_LITERALS,
                                           *(slot for slot, _ in firmware.WP3_APPLIST),
                                           firmware.WP3_WGT_LITERAL, firmware.WP3_WGT_BOUND)]
        for a, b in changed:
            self.assertTrue(any(s <= a < s + 16 or a <= s < b for s in sites), f"unexpected change at {a:#x}")

    def test_wp3_v3_constants_match_the_model(self):
        m = MODEL_WP3
        self.assertEqual(hexes(m["heap_literals"]), list(firmware.WP3_HEAP_LITERALS))
        self.assertEqual(hexes(m["heap_size"]), firmware.WP3_HEAP_OLD)
        self.assertEqual(hexes(m["heap_base"]) + firmware.WP3_HEAP_NEW, hexes(m["stub_ram"]))
        self.assertEqual((hexes(m["boot_call"]), hexes(m["stock_heap_init"])),
                         (firmware.WP3_BOOT_CALL, firmware.WP3_STOCK_HEAP_INIT | 1))
        self.assertEqual((hexes(m["ble_call"]), hexes(m["read_payload"])),
                         (firmware.WP3_BLE_CALL, firmware.WP3_STOCK_BLE_READ | 1))
        self.assertEqual(hexes(m["model_id"]), 2)

    @skipUnless(STOCK_WP3 is not None, "needs the stock jx402_08 1.0.1.77 app.bin (or WP3_STOCK_APP)")
    def test_wp3_stock_bytes_at_every_v3_site(self):
        m, img = MODEL_WP3, STOCK_WP3
        for lit in hexes(m["heap_literals"]):
            self.assertEqual(struct.unpack_from("<I", img, lit - 0x10000000)[0], hexes(m["heap_size"]), hex(lit))
        for site, target in ((m["boot_call"], m["stock_heap_init"]), (m["ble_call"], m["read_payload"])):
            at = hexes(site)
            self.assertEqual(img[at - 0x10000000:at - 0x10000000 + 4], firmware.thumb_bl(at, hexes(target) & ~1))
        out = firmware.patch_wp3(img, wp3_stub_v3())
        firmware.check_acth(out)
        changed = firmware.changed_ranges(img, out[:len(img)])
        sites = [0x18, *(a - 0x10000000 for a, _, _ in firmware.GUARD_WP3)]
        sites += [a - 0x10000000 for a in (*firmware.WP3_HEAP_LITERALS, firmware.WP3_BOOT_CALL, firmware.WP3_BLE_CALL,
                                           *firmware.WP3_VIEW_START_LITERALS, *firmware.WP3_VIEW_END_LITERALS,
                                           *(slot for slot, _ in firmware.WP3_APPLIST))]
        for a, b in changed:
            self.assertTrue(any(s <= a < s + 16 or a <= s < b for s in sites), f"unexpected change at {a:#x}")

    def test_wp3_v1_leaves_applist_and_views(self):
        app = wp3_synthetic_app()
        out = bytearray(app)
        firmware.add_stub_wp3(out, wp3_stub(WP3_HOOKS[:5]))
        for slot, stock in firmware.WP3_APPLIST:
            self.assertEqual(struct.unpack_from("<I", out, slot - 0x10000000)[0], stock, hex(slot))
        for lit in firmware.WP3_VIEW_START_LITERALS:
            self.assertEqual(struct.unpack_from("<I", out, lit - 0x10000000)[0], firmware.WP3_VIEW_TABLE)
        self.assertEqual(len(out), firmware.WP3_STUB_OFFSET + len(wp3_stub(WP3_HOOKS[:5])))

    def test_wp3_v2_rejects(self):
        app = wp3_synthetic_app()
        for bad in (wp3_stub_v2([*WP3_HOOKS[:6], WP3_HOOKS[6] & ~1, WP3_HOOKS[7]]),  # no Thumb bit
                    wp3_stub_v2([*WP3_HOOKS[:7], 0x1025A0C1]),  # outside the stub
                    wp3_stub_v2(name=0x10000000),
                    b"WP3S" + struct.pack("<10I", 3, *WP3_HOOKS, WP3_NAME) + bytes(0x100),
                    b"WP3S" + struct.pack("<I", 2)):
            with self.assertRaisesRegex(ValueError, "stub"):
                firmware.add_stub_wp3(bytearray(app), bad)
        with self.assertRaisesRegex(ValueError, "limit"):
            firmware.add_stub_wp3(bytearray(app), wp3_stub_v2(size=firmware.WP3_STUB_MAX - 0x800))
        stale = bytearray(app)
        struct.pack_into("<I", stale, firmware.WP3_APPLIST[1][0] - 0x10000000, 0)
        with self.assertRaisesRegex(ValueError, "unexpected bytes"):
            firmware.add_stub_wp3(stale, wp3_stub_v2())

    def test_wp3_constants_match_the_model(self):
        m = MODEL_WP3
        self.assertEqual(hexes(m["menu_view"]), firmware.WP3_VIEW_ID)
        self.assertEqual((hexes(m["view_table"]), hexes(m["view_table_end"])),
                         (firmware.WP3_VIEW_TABLE, firmware.WP3_VIEW_TABLE_END))
        self.assertEqual(hexes(m["view_start_literals"]), list(firmware.WP3_VIEW_START_LITERALS))
        self.assertEqual(hexes(m["view_end_literals"]), list(firmware.WP3_VIEW_END_LITERALS))
        self.assertEqual(hexes(m["view_record"]), firmware.WP3_VIEW_RECORD.size)
        self.assertEqual((hexes(m["view_rec_proc"]), hexes(m["view_rec_id"])), (4, 0xC))
        self.assertEqual(firmware.WP3_APPLIST, ((hexes(m["applist_hook_slot"]), hexes(m["applist_update"])),
                                                (hexes(m["applist_grid_hook_slot"]),
                                                 hexes(m["applist_grid_update"]))))
        self.assertEqual(hexes(m["app_size"]), firmware.WP3_STUB_OFFSET)

    @skipUnless(STOCK_WP3 is not None, "needs the stock jx402_08 1.0.1.77 app.bin (or WP3_STOCK_APP)")
    def test_wp3_stock_bytes_at_every_v2_site(self):
        m, img = MODEL_WP3, STOCK_WP3

        def u32(addr):
            return struct.unpack_from("<I", img, addr - 0x10000000)[0]

        for at, stock, _ in firmware.GUARD_WP3:
            self.assertEqual(img[at - 0x10000000:at - 0x10000000 + 4], firmware.thumb_bl(at, stock), hex(at))
        self.assertEqual(u32(hexes(m["applist_hook_slot"])), hexes(m["applist_update"]))
        self.assertEqual(u32(hexes(m["applist_grid_hook_slot"])), hexes(m["applist_grid_update"]))
        for lit in hexes(m["view_start_literals"]):
            self.assertEqual(u32(lit), hexes(m["view_table"]), hex(lit))
        for lit in hexes(m["view_end_literals"]):
            self.assertEqual(u32(lit), hexes(m["view_table_end"]), hex(lit))
        start, end, rec = hexes(m["view_table"]), hexes(m["view_table_end"]), hexes(m["view_record"])
        id_at = hexes(m["view_rec_id"])
        ids = [struct.unpack_from("<H", img, a - 0x10000000 + id_at)[0] for a in range(start, end, rec)]
        self.assertEqual(max(ids), hexes(m["stock_view_id_max"]))
        self.assertNotIn(firmware.WP3_VIEW_ID, ids)
        out = firmware.patch_wp3(img, wp3_stub_v2())
        firmware.check_acth(out)
        table = struct.unpack_from("<I", out, firmware.WP3_VIEW_START_LITERALS[0] - 0x10000000)[0]
        last = struct.unpack_from("<I", out, firmware.WP3_VIEW_END_LITERALS[0] - 0x10000000)[0] - rec
        self.assertEqual((last - table) // rec, len(ids))
        self.assertEqual(struct.unpack_from("<H", out, last - 0x10000000 + id_at)[0], 0x147)

    @skipUnless(STOCK_WP3 is not None, "needs JX402_w3pro_V1.0.1.77.bin")
    def test_wp3_stock_patch(self):
        self.assertEqual(len(STOCK_WP3), firmware.WP3_STUB_OFFSET)
        for at, stock, _ in firmware.GUARD_WP3:
            self.assertEqual(STOCK_WP3[at - 0x10000000:at - 0x10000000 + 4], firmware.thumb_bl(at, stock), hex(at))
        out = firmware.patch_wp3(STOCK_WP3, wp3_stub([0x102BD29D] * 5))
        firmware.check_acth(out)
        with self.assertRaisesRegex(ValueError, "sha256"):
            firmware.patch_wp3(bytes(firmware.WP3_STUB_OFFSET), b"WP3S")

    @skipUnless(STOCK_WP3 is not None, "needs JX402_w3pro_V1.0.1.77.bin")
    def test_wp3_ota_image_round_trip(self):
        app = firmware.patch_wp3(STOCK_WP3, wp3_stub([0x102BD29D] * 5))
        try:
            fw = paths.firmware(paths.FIRMWARE_WP3)
        except FileNotFoundError:
            self.skipTest("needs JX402_w3pro_V1.0.1.77.bin (WP3_STOCK_APP gives only the app.bin)")
        with tempfile.TemporaryDirectory() as tmp:
            image = cli.ota_image(fw, app, Path(tmp))
            self.assertEqual(paths.app_from(image), app)
            paths.fwkit("verify", image)

    def test_widget_slot_patched(self):
        slot = firmware.WGT_REG + 4 * firmware.WGT_ID - 0x10000000
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(widget=WIDGET_AT, entry=widget_entry()))
        self.assertEqual(struct.unpack_from("<I", out, slot)[0], WIDGET_AT)
        without = synthetic_app()
        firmware.add_stub(without, fake_stub())
        self.assertEqual(without[slot:slot + 4], bytes(4))
        self.assertEqual({i for i in range(firmware.STUB_OFFSET) if out[i] != without[i]}, set(range(slot, slot + 4)))

    def test_widget_slot_must_be_free(self):
        out = synthetic_app()
        struct.pack_into("<I", out, firmware.WGT_REG + 4 * firmware.WGT_ID - 0x10000000, 0x101F0784)
        with self.assertRaises(ValueError):
            firmware.add_stub(out, fake_stub(widget=WIDGET_AT, entry=widget_entry()))

    def test_widget_entry_checked(self):
        for name, stub in (("misaligned", fake_stub(widget=WIDGET_AT + 2, entry=widget_entry())),
                           ("outside", fake_stub(widget=0x1025A080 + 0x120, entry=widget_entry())),
                           ("past the end", fake_stub(widget=0x1025A080 + 0x120 - firmware.WGT_ENTRY.size + 4)),
                           ("before the stub", fake_stub(widget=0x1025A07C)),
                           ("callback at the end", fake_stub(widget=WIDGET_AT, entry=widget_entry(
                               callbacks=CALLBACKS[:4] + (0x1025A080 + 0x120 + 1,)))),
                           ("other id", fake_stub(widget=WIDGET_AT, entry=widget_entry(wid=0x41))),
                           ("arm callback", fake_stub(widget=WIDGET_AT, entry=widget_entry(callbacks=(0x1025A0A0,) * 5))),
                           ("callback out of the stub", fake_stub(widget=WIDGET_AT,
                                                                  entry=widget_entry(callbacks=(0x101B1A05,) * 5)))):
            with self.subTest(name), self.assertRaisesRegex(ValueError, "widget"):
                firmware.add_stub(synthetic_app(), stub)

    def test_heap_shrinks_by_stub_ram_only(self):
        self.assertEqual(firmware.HEAP_OLD - firmware.HEAP_NEW, 0x1000)
        self.assertEqual(firmware.STUB_RAM, 0x3871EEC0)
        self.assertEqual(firmware.STUB_RAM + firmware.STUB_RAM_SIZE, 0x380A9340 + 0x676B80)

    def test_stage_nor(self):
        nor = firmware.stage_nor(b"\0" * 0x400000, b"\1" * 16)
        self.assertEqual(nor[0x24000:0x24010], b"\1" * 16)
        self.assertEqual(nor[0x24010:0x24000 + 0x34B000], b"\xff" * (0x34B000 - 16))
        self.assertEqual(len(nor), 0x400000)

    def test_ble_disconnect_hooks_patched(self):
        hooks = (0x1025A101, 0x1025A111, 0x1025A121)
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(ble_disconn=hooks))
        for (at, _), hook in zip(firmware.BLE_DISCONN_SITES, hooks):
            self.assertEqual(out[at - 0x10000000:at - 0x10000000 + 4], firmware.thumb_bl(at, hook & ~1))
        skipped = synthetic_app()
        firmware.add_stub(skipped, fake_stub(ble_disconn=(0, 0, 0)))
        for at, stock in firmware.BLE_DISCONN_SITES:
            self.assertEqual(skipped[at - 0x10000000:at - 0x10000000 + 4], firmware.thumb_bl(at, stock))

    def test_msg_and_ancs_hooks_patched(self):
        hooks = (0x1025A101, 0x1025A111, 0x1025A121, 0x1025A131, 0x1025A141)
        out = synthetic_app()
        firmware.add_stub(out, fake_stub(msg_hooks=hooks))
        for at, _, new in (firmware.MSG_BODY_OFF_FIX, firmware.MSG_BLE_TITLE_LIMIT, firmware.MSG_DETAIL_TITLE_WRAP):
            self.assertEqual(out[at - 0x10000000:at - 0x10000000 + len(new)], new)
        for at, hook in zip((firmware.MSG_TITLE_COPY_CALL, firmware.MSG_BODY_COPY_CALL,
                             firmware.ANCS_TITLE_COPY_CALL, firmware.ANCS_REQ_ATTRS_CALL,
                             firmware.ANCS_DS_NOTIFY_CALL), hooks):
            self.assertEqual(out[at - 0x10000000:at - 0x10000000 + 4], firmware.thumb_bl(at, hook & ~1))
        skipped = synthetic_app()
        firmware.add_stub(skipped, fake_stub(msg_hooks=(0, 0, 0, 0, 0)))
        for at, old, _ in (firmware.MSG_BODY_OFF_FIX, firmware.MSG_BLE_TITLE_LIMIT, firmware.MSG_DETAIL_TITLE_WRAP):
            self.assertEqual(skipped[at - 0x10000000:at - 0x10000000 + len(old)], old)

    def test_stage_nor_too_big(self):
        with self.assertRaises(ValueError):
            firmware.stage_nor(b"\0" * 0x400000, b"\1" * 0x34B001)


if __name__ == "__main__":
    unittest.main()
