"""Notification icon pack (docs/notifications.md, wp2_core::notice): one 48x48 icon and a display name per app id,
installed over BLE into the stub's icon slot (stub 36, Watch 3 Pro). The phone companion apps build the same pack
from the watch's seen list; this module is the developer and emulator path.

    header  "WPIC", u16 version 1, u16 count, u16 side 48, u16 format 1 (RGB565 opaque), 4 zero bytes
    index   count x {u32 fnv1a32(id), u32 offset, u8 name length, 31 B UTF-8 name}, by hash
    pixels  48 * 48 * 2 bytes per icon
"""
from pathlib import Path
import struct

from . import icon, install as inst

HEAD = struct.Struct("<4sHHHH4x")
ENTRY = struct.Struct("<IIB31s")
SIDE = 48
ICON = SIDE * SIDE * 2
MAX_ICONS = 128  # wp2_core::notice::MAX_ICONS
NAME_MAX = 31
ICON_SLOT = 0xF9
SEEN = 0x90AA
STUB_ICONS = 36
SAMPLES = 4


def fnv1a32(data: bytes) -> int:
    h = 0x811C9DC5
    for b in data:
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return h


def trim(name: str) -> bytes:
    raw = name.encode()[:NAME_MAX]
    return raw.decode(errors="ignore").encode()


def rgb565(w: int, h: int, rgba: bytes) -> bytes:
    """A square RGBA image scaled to 48x48 (box filter) and flattened onto black, as RGB565 little-endian."""
    if w != h:
        raise ValueError(f"{w}x{h} is not square")
    out = bytearray()
    for oy in range(SIDE):
        for ox in range(SIDE):
            acc = [0, 0, 0]
            for sy in range(SAMPLES):
                y = min(h - 1, ((oy * SAMPLES + sy) * 2 + 1) * h // (2 * SIDE * SAMPLES))
                for sx in range(SAMPLES):
                    x = min(w - 1, ((ox * SAMPLES + sx) * 2 + 1) * w // (2 * SIDE * SAMPLES))
                    r, g, b, a = rgba[(y * w + x) * 4:(y * w + x) * 4 + 4]
                    acc[0] += r * a // 255
                    acc[1] += g * a // 255
                    acc[2] += b * a // 255
            n = SAMPLES * SAMPLES
            r, g, b = (c // n for c in acc)
            out += struct.pack("<H", (r >> 3) << 11 | (g >> 2) << 5 | b >> 3)
    return bytes(out)


def build(entries: list[tuple[str, str, bytes]]) -> bytes:
    """(app id, display name, 48x48 RGB565) to a pack; refuses duplicate hashes and more than MAX_ICONS."""
    if not 1 <= len(entries) <= MAX_ICONS:
        raise ValueError(f"a pack holds 1..{MAX_ICONS} icons, not {len(entries)}")
    rows = sorted((fnv1a32(app.encode()), app, trim(name), px) for app, name, px in entries)
    for (a, x, *_), (b, y, *_) in zip(rows, rows[1:]):
        if a == b:
            raise ValueError(f"{x} and {y} share a hash; leave one out")
    if any(len(px) != ICON for *_, px in rows):
        raise ValueError(f"every icon is {ICON} bytes")
    first = HEAD.size + ENTRY.size * len(rows)
    out = bytearray(HEAD.pack(b"WPIC", 1, len(rows), SIDE, 1))
    for i, (h, _, name, _) in enumerate(rows):
        out += ENTRY.pack(h, first + i * ICON, len(name), name)
    for *_, px in rows:
        out += px
    return bytes(out)


def from_dir(folder: Path) -> list[tuple[str, str, bytes]]:
    """<app id>.png files; the name is the file's `names.txt` line `<app id> <name>`, else the id's last part."""
    names = {}
    if (folder / "names.txt").is_file():
        for line in (folder / "names.txt").read_text().splitlines():
            app, _, name = line.strip().partition(" ")
            if app:
                names[app] = name.strip()
    return [(png.stem, names.get(png.stem, png.stem.rsplit(".", 1)[-1]), rgb565(*icon.read_png(png.read_bytes())))
            for png in sorted(folder.glob("*.png"))]


async def _stub(s):
    st = await inst.stub(s)
    if st.model != inst.MODEL_WP3 or st.version < STUB_ICONS:
        raise ValueError(f"notification icons need a Watch 3 Pro with stub {STUB_ICONS}; this one runs "
                         f"{inst.MODEL_NAMES[st.model]} stub {st.version}")
    return st


async def install(s, data: bytes) -> None:
    st = await _stub(s)
    await inst.upload(s, ICON_SLOT, data, st.data_opcode)


async def remove(s) -> None:
    await _stub(s)
    await inst.remove(s, ICON_SLOT)


async def seen(s) -> list[str]:
    """The app ids the watch has had notifications from (personal data: show them to the owner only)."""
    await _stub(s)
    out, index, count = [], 0, 1
    while index < count:
        reply = await inst._call(s, SEEN, bytes([index]))
        count, n = reply[0], reply[1]
        if n:
            out.append(reply[2:2 + n].decode(errors="replace"))
        index += 1
    return out
