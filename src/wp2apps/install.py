from collections.abc import Iterator
from dataclasses import dataclass
import enum
import struct
import time
import zlib

from . import package
from .link import SYSTEM

MAX_DATA = 128
# app slots (`slots`): 0..7 before stub 8, 0..15 for stubs 8..25, 24 from the model's MODEL_SLOTS24_STUB, and from
# its MODEL_SLOTS_STUB the model's count (wp2-core layout.rs StubRam::slots, model.rs slots_stub): 24 on the Watch Pro 2,
# 128 on the Watch 3 Pro
SLOTS_OLD = 8
SLOTS_STUB8 = 16
SLOTS_24 = 24
SLOTS_MAX = 128
LOADER_SLOT = 0xFF
STUB_SLOT = 0xFE  # INFO for it: the stub's version (docs/abi-1.4.md, "Stub version")
SHELL_SLOT = 0xFC  # figOS, S.pkg: INFO of it says whether the watch runs figOS
WASM_SLOT = 0xFB  # a figOS app on its way in (package.KIND_WASM, docs/figos-apps.md)
VOLUME_SLOT = 0xFA  # /NAND2: in res_e: INFO answers its state (StubRam::volume, stub nand2.rs)
PPG_SLOT = 0xF9  # continuous tracking (stub 62, ppg.rs): INFO with an op, or with an offset to read and (stub 63) a count
PPG_DATA = 124
PPG_WINDOW = 32  # replies to a request, the stub's most
PPG_DAY = 1 << 31  # stub 63: the offset where the stock's records start: sleep, stress; from stub 65 activity, goals, SpO2
SLEEP_SIZE, STRESS_SIZE, ACTIVITY_SIZE, GOALS_SIZE, SPO2_SIZE = 0x3C4, 0x80, 0x1F4, 0x1C, 0x70
PPG_STATUS, PPG_HOLD, PPG_RELEASE, PPG_CLEAR, PPG_CUT, PPG_GOALS = range(6)
# mounted: the app slots' files are on /NAND2:; pending: mounted, the apps still (partly) on /NAND:
VOLUME_STATES = ("none", "blank", "mounted", "blocked", "pending")
INFO, BEGIN, DATA, END, DELETE = 0x90A0, 0x90A1, 0x90A2, 0x90A3, 0x90A4
# the stub's model byte (StubVersion reply byte 6; a Watch Pro 2 stub sends none) and its DATA opcode: the Watch 3
# Pro's stock firmware handles 0x90A2 itself (Do Not Disturb sync), so its stub takes DATA on 0x90A9
MODEL_WP2, MODEL_WP3 = 1, 2
DATA_OPCODES = {MODEL_WP2: DATA, MODEL_WP3: 0x90A9}
MODEL_NAMES = {MODEL_WP2: "wp2", MODEL_WP3: "wp3"}
MODEL_SLOTS = {MODEL_WP2: 24, MODEL_WP3: SLOTS_MAX}  # wp2-core model.rs app_slots
MODEL_SLOTS_STUB = {MODEL_WP2: 29, MODEL_WP3: 71}  # wp2-core model.rs slots_stub
MODEL_SLOTS24_STUB = {MODEL_WP2: 29, MODEL_WP3: 26}  # wp2-core model.rs slots24_stub
PUSH, PUSH_WIDGET, PUSH_BLOB = 0x90A8, 0, 1  # stub 8, docs/widget-push.md


class Status(enum.IntEnum):
    OK = 0
    BAD_REQUEST = 1
    IO = 2
    SEQUENCE = 3
    CRC = 4
    BUSY = 5
    INVALID = 6
    NO_APP = 7
    FULL = 8
    PAUSED = 9
    LATER = 10


@dataclass(frozen=True)
class Header:
    name: str
    version: int
    kind: int
    abi_minor: int
    # INFO returns only the header; the SDK puts an icon in front of the code, so the entry moves off 0
    icon: bool = False


def chunks(data: bytes) -> Iterator[tuple[int, bytes]]:
    for offset in range(0, len(data), MAX_DATA):
        yield offset, data[offset:offset + MAX_DATA]


async def _call(s, c2: int, payload: bytes) -> bytes:
    reply = await s.request(SYSTEM, c2, payload, c2 | 0xA000)
    if not reply:
        raise ValueError("empty reply")
    if reply[0] == Status.LATER and len(reply) == 5:
        raise ValueError(f"watch refused command {c2:#06x}: LATER, retry in {struct.unpack_from('<I', reply, 1)[0]} ms")
    if reply[0] != Status.OK:
        try:
            name = Status(reply[0]).name
        except ValueError:
            name = f"status {reply[0]}"
        raise ValueError(f"watch refused command {c2:#06x}: {name}")
    return reply[1:]


async def info(s, slot: int) -> Header | None:
    raw = await _call(s, INFO, bytes([slot]))
    if not raw:
        return None
    if len(raw) != package.HEADER_SIZE:
        raise ValueError(f"header is {len(raw)} bytes")
    _, _, kind, abi_minor, name, version, _, entry, *_ = package.HEADER.unpack(raw)
    return Header(name.rstrip(b"\0").decode("utf-8", "replace"), version, kind, abi_minor,
                  kind == package.KIND_APP and entry != 0)


# stub 69 (Watch 3 Pro): INFO [slot, INFO_FEATURES] adds the package's 8-byte app_features! record after the header
INFO_FEATURES = 1
STUB_FEATURES = 69


async def declared(s, slot: int) -> list[str] | None:
    """What the app in `slot` declares (package.features names: widget, page, face, widget-full), from the watch;
    None for an empty slot. Stub 69 on a Watch 3 Pro; an older stub refuses (ValueError)."""
    raw = await _call(s, INFO, bytes([slot, INFO_FEATURES]))
    if not raw:
        return None
    if len(raw) != package.HEADER_SIZE + 8:
        raise ValueError(f"INFO with declarations is {len(raw)} bytes")
    return package.features(raw[package.HEADER_SIZE:])


@dataclass(frozen=True)
class Stub:
    version: int  # 1: a stub from before the version was readable
    abi_minor: int | None  # the highest package abi_minor it takes, None when it doesn't say
    model: int = MODEL_WP2  # MODEL_WP3 when the reply carries that model byte

    @property
    def data_opcode(self) -> int:
        return DATA_OPCODES[self.model]


async def stub(s) -> Stub:
    """Which stub the watch runs. Stock firmware has none and doesn't answer at all (the request times out)."""
    reply = await s.request(SYSTEM, INFO, bytes([STUB_SLOT]), INFO | 0xA000)
    if reply[:1] == bytes([Status.BAD_REQUEST]):
        return Stub(1, None)
    if len(reply) not in (6, 7) or reply[0] != Status.OK or len(reply) == 7 and reply[6] not in DATA_OPCODES:
        raise ValueError(f"unexpected stub version reply {reply.hex()}")
    return Stub(struct.unpack_from("<I", reply, 1)[0], reply[5], reply[6] if len(reply) == 7 else MODEL_WP2)


def slots(stub: Stub) -> int:
    """App slots the stub takes: INFO/BEGIN/DELETE of 8..15 answer BAD_REQUEST before stub 8, of 16..23 before stub 26
    on a Watch 3 Pro and before stub 29 on a Watch Pro 2, of 24..127 before stub 71 on a Watch 3 Pro."""
    if stub.version >= MODEL_SLOTS_STUB[stub.model]:
        return MODEL_SLOTS[stub.model]
    if stub.version >= MODEL_SLOTS24_STUB[stub.model]:
        return SLOTS_24
    return SLOTS_STUB8 if stub.version >= 8 else SLOTS_OLD


async def listing(s, count: int | None = None) -> dict[int, Header]:
    if count is None:
        count = slots(await stub(s))
    found = {}
    for slot in (*range(count), LOADER_SLOT):
        header = await info(s, slot)
        if header:
            found[slot] = header
    return found


async def runs_figos(s) -> bool:
    """A figOS firmware's stub answers INFO of the shell's slot (S.pkg); every other stub refuses that slot."""
    try:
        shell = await info(s, SHELL_SLOT)
    except ValueError:
        return False
    return shell is not None and shell.kind == package.KIND_SHELL


async def install(s, data: bytes, slot: int | None = None) -> int:
    pkg = package.parse(data)
    if pkg.kind == package.KIND_LOADER and slot not in (None, LOADER_SLOT):
        raise ValueError("a loader package goes to slot L")
    if pkg.kind != package.KIND_LOADER and slot == LOADER_SLOT:
        raise ValueError("slot L takes only the loader package")
    st = await stub(s)
    figos = await runs_figos(s)
    if pkg.kind == package.KIND_WASM:
        if not figos:
            raise ValueError(f"{pkg.name} is a figOS app; the watch doesn't run figOS")
        await upload(s, WASM_SLOT, data, st.data_opcode)
        return WASM_SLOT
    if figos:
        raise ValueError(f"the watch runs figOS: it takes figOS apps only, not {pkg.name}")
    if pkg.kind == package.KIND_LOADER and pkg.model != MODEL_NAMES[st.model]:
        raise ValueError(f"this is a {pkg.model} loader; the watch is a {MODEL_NAMES[st.model]}")
    if pkg.kind == package.KIND_APP and MODEL_NAMES[st.model] not in (runs := package.models(pkg.image)):
        raise ValueError(f"{pkg.name} runs on {', '.join(runs)} only; the watch is a {MODEL_NAMES[st.model]}")
    if pkg.kind == package.KIND_LOADER and len(pkg.image) > package.LOADER_SIZE_OLD and st.version < package.STUB_BIG_LOADER:
        raise ValueError(f"the loader is {len(pkg.image)} bytes; stub {st.version} takes up to "
                         f"{package.LOADER_SIZE_OLD}: install the firmware update (stub {package.STUB_BIG_LOADER}) first")
    if pkg.widget_icons and st.version < package.STUB_TRAILER:
        data = package.strip_trailer(data)  # an older stub refuses the extra bytes; it draws no icons anyway
    if pkg.kind == package.KIND_LOADER:
        slot = LOADER_SLOT
    elif slot is not None and slot >= slots(st):
        raise ValueError(f"slot {slot} is past this watch's {slots(st)} app slots "
                         f"({MODEL_NAMES[st.model]} stub {st.version})")
    elif slot is None:
        count = slots(st)
        used = await listing(s, count)
        same = [n for n, h in used.items() if n < count and h.name == pkg.name]
        free = [n for n in range(count) if n not in used]
        if not same and not free:
            raise ValueError("no free slot")
        slot = (same or free)[0]
    await upload(s, slot, data, st.data_opcode)
    return slot


async def upload(s, slot: int, data: bytes, data_opcode: int = DATA) -> None:
    """data_opcode: the stub's (Stub.data_opcode); DATA for a Watch Pro 2 stub."""
    await _call(s, BEGIN, struct.pack("<BII", slot, len(data), zlib.crc32(data)))
    for offset, part in chunks(data):
        reply = await _call(s, data_opcode, struct.pack("<I", offset) + part)
        if struct.unpack("<I", reply)[0] != offset + len(part):
            raise ValueError(f"watch expects offset {struct.unpack('<I', reply)[0]}, sent {offset + len(part)}")
    await _call(s, END, b"\0")


async def volume(s) -> str:
    """/NAND2:'s state, as the boot left it. A stub without the volume refuses the slot: "none"."""
    try:
        raw = await _call(s, INFO, bytes([VOLUME_SLOT]))
    except ValueError as error:
        if "BAD_REQUEST" in str(error):
            return "none"
        raise
    if len(raw) != 1 or raw[0] >= len(VOLUME_STATES):
        raise ValueError(f"unexpected volume reply {raw.hex()}")
    return VOLUME_STATES[raw[0]]


async def ppg(s, op: int, *goals: int) -> dict:
    """The sensor recorder. ready: bytes of the file ppg_file reads and PPG_CLEAR deletes; more: recorded after it, for the
    next PPG_CUT; clock_error: seconds the watch's UTC, and so the recording's, is ahead of this computer's. PPG_GOALS
    (stub 65) takes the goals of the day: steps, kcal, minutes of exercise, hours with standing."""
    state, ready, more, utc = struct.unpack("<B3I", await _call(s, INFO, bytes([PPG_SLOT, op]) +
                                                                 (struct.pack("<2I2B", *goals) if goals else b"")))
    if state >> 4 != op:
        raise ValueError("the reply is of another request")
    return {"hold": bool(state & 1), "failed": bool(state & 2), "ready": ready, "more": more,
            "clock_error": utc - round(time.time())}


async def ppg_read(s, offset: int, size: int = 1 << 31, window: int = PPG_WINDOW) -> bytes:
    """The recording from `offset`, or with PPG_DAY the stock's records; up to its end or `size`. b"" without one."""
    out = bytearray()
    while len(out) < size:
        at = offset + len(out)
        ask = struct.pack("<BI", PPG_SLOT, at) + (bytes([window]) if window > 1 else b"")
        try:
            # a late reply of an earlier window is skipped by its offset; where the watch gave up, this asks again
            part = await s.request(SYSTEM, INFO, ask, INFO | 0xA000)
            for left in range(window - 1, -1, -1):
                if part[0] == Status.BAD_REQUEST and window > 1:
                    window = 1  # stub 62
                    break
                if part[0] == Status.IO:
                    return bytes(out)
                if part[0] != Status.OK:
                    raise ValueError(f"the watch refused to read: status {part[0]}")
                if struct.unpack_from("<I", part, 1)[0] == offset + len(out):
                    out += part[5:]
                    if len(part) < 5 + PPG_DATA:
                        return bytes(out[:size])
                if left:
                    part = await s.reply(INFO | 0xA000, 2.0)
        except TimeoutError:
            if offset + len(out) == at:
                raise
    return bytes(out[:size])


async def ppg_file(s) -> bytes:
    return await ppg_read(s, 0)


STAGES = {0: "awake", 1: "deep", 2: "light", 3: "rem", 4: "awake"}


def day(raw: bytes, clock_error: int = 0) -> dict | None:
    """The stock's own sleep and stress of today (docs/recon-health.md, "Sleep"); None from a stub that does not give them
    or when the night does not add up: the watch was writing it. Times are UTC seconds, put right by `clock_error`."""
    old = SLEEP_SIZE + STRESS_SIZE
    if len(raw) not in (old, old + ACTIVITY_SIZE + GOALS_SIZE + SPO2_SIZE):
        return None
    nights, naps, count = raw[9], raw[10], raw[0xA0]
    if nights > 5 or naps > 5 or count > 100:
        return None
    word = lambda at, n: struct.unpack_from(f"<{n}I", raw, at)
    spans = lambda at, n: [(a - clock_error, b - clock_error) for a, b in zip(word(at, n), word(at + 20, n))]
    stages = [(at - clock_error, seconds, STAGES.get(kind)) for at, seconds, kind, _ in
              struct.iter_unpack("<IHBB", raw[0xA4:0xA4 + 8 * count])]
    sleep, rest = spans(0x38, nights), spans(0x78, naps)
    if any(not 0 < b - a <= 86400 for a, b in sleep + rest) or any(kind is None for *_, kind in stages) or \
            any(a[0] + a[1] > b[0] for a, b in zip(stages, stages[1:])):
        return None
    stress = raw[SLEEP_SIZE:old]
    out = {"sleep": sleep, "naps": rest, "stages": stages, "score": raw[4],
           "stress": {"last": stress[0x68], "half_hours": list(stress[1:49])}}
    if len(raw) > old:
        goals, oxygen = old + ACTIVITY_SIZE, raw[-SPO2_SIZE:]
        out["activity"] = {"steps": word(old, 1)[0], "kcal": word(old + 0x1A4, 1)[0], "exercise": word(old + 0x198, 1)[0],
                           "stand": raw[old + 0x1B0], "hours": [word(old + 0x18 + 16 * h, 1)[0] for h in range(24)]}
        # what nobody set reads as the stock reads it
        out["goals"] = {"steps": word(goals, 1)[0] or 10000, "kcal": word(goals + 8, 1)[0],
                        "exercise": word(goals + 12, 1)[0] or 30, "stand": raw[goals + 0x18]}
        out["oxygen"] = list(oxygen[:48])
    return out


async def remove(s, slot: int) -> None:
    await _call(s, DELETE, bytes([slot]))


def widget_record(title: str, value: str) -> bytes:
    """The 64-byte widget file, as the SDK's widget_record: title (<= 23 bytes) at 0, value (<= 39) at 24, NUL-padded,
    each cut at a UTF-8 character boundary."""
    return _field(title, 24) + _field(value, 40)


V2, T_TEXT, T_COLUMNS = 0xFF, 0, 1
NO_ICON = 0xFF
STUB_V2 = 10  # the first stub that draws v2 records (wp2_core::widget::first_stub); 9 is the watch face guard


def columns_record(columns) -> bytes:
    """A v2 `columns` widget record (stub 10, docs/widget-push.md), the same bytes as the SDK's
    `Api::widget_columns`: FF 01 n, then per column caption[10] icon:u8 value[10], text UTF-8 cut at a character
    boundary to 9 bytes and NUL-padded. `columns`: 1..4 (caption, icon index or None, value)."""
    if not 1 <= len(columns) <= 4:
        raise ValueError(f"1..4 columns, got {len(columns)}")
    out = bytes([V2, T_COLUMNS, len(columns)])
    for caption, icon_index, value in columns:
        index = NO_ICON if icon_index is None else icon_index
        if not 0 <= index < 16 and index != NO_ICON:
            raise ValueError(f"icon index {icon_index} is not 0..15")
        out += _field(caption, 10) + bytes([index]) + _field(value, 10)
    return out


def _field(text: str, size: int) -> bytes:
    raw = text.encode("utf-8")[:size - 1]
    return raw.decode("utf-8", "ignore").encode("utf-8").ljust(size, b"\0")


async def push(s, slot: int, kind: int, data: bytes) -> None:
    """PUSH (stub 8): the app's widget record (v1 64 bytes; stub 10 also v2, up to 128) or start blob (<= 128 bytes);
    empty data removes it. Send v2 only to stub 10 or later (`stub`): an older one answers BAD_REQUEST."""
    await _call(s, PUSH, bytes([slot, kind]) + data)
