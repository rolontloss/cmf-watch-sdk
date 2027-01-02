"""The cards left of the watch face (docs/recon.md, "Widget cards"): stock command 0x906D reads and writes the
list, the reply is 0xA06D. Both are sealed with the session key like any stock command.

Request: op 0 = get; op 1 = set, then u8 wrap (pages wrap around), u8 card count (<= 8), the cards.
Get reply: u8 1, u8 wrap, u8 count, the cards. Set reply: u8 0. A card is `02 <u16 LE view id>` (a whole stock
view), `01 <u8 n (<= 4)> n x <u8 widget id, param>` (a grid of system widgets) or, on the Watch 3 Pro, `03 <u16 LE>`
(a stock view through the firmware's own table, most of its stock cards). The param is a u8 on the Watch Pro 2
and a u16 LE on the Watch 3 Pro (docs/recon.md, "Watch 3 Pro (1.0.1.77): widget cards and app pages")."""
from dataclasses import dataclass

from .link import SYSTEM

CMD = 0x906D
REPLY = 0xA06D
GET, SET = 0, 1
WIDGETS, VIEW, MAPPED = 1, 2, 3
MAX_CARDS = 8
MAX_WIDGETS = 4


@dataclass(frozen=True)
class Wire:
    """One model's card encoding: the widget param's width and the stub's app widget id (wp2-core cards.rs Fmt
    app_widget: fw/wp2-stub/src/card.rs on the Watch Pro 2, firmwares/fmc/wp3-stub/src/card.rs from stub 32 on the
    Watch 3 Pro). With param 0 the widget is the "Apps" tile that opens the loader menu, else it is app slot param - 1's.
    `page_view` + slot is an app's page; `near_face_last`: the pager shows the list's last card next to the face."""
    param_bytes: int
    app_widget: int
    page_view: int = 0xF8
    near_face_last: bool = False
    slots: int = 24  # app slots with a page view (wp2-core cards.rs `slots`)


WP2 = Wire(1, 0x40)
WP3 = Wire(2, 0x18, 0x151, True, 128)
APP_SLOTS = 128  # the most of any model (install.SLOTS_MAX); a Wire's own is `slots`
WIRES = {1: WP2, 2: WP3}  # install.MODEL_WP2, MODEL_WP3
APPS_WIDGET = WP2.app_widget


@dataclass(frozen=True)
class Widgets:
    widgets: tuple[tuple[int, int], ...]  # (widget id, param)


@dataclass(frozen=True)
class View:
    view: int


@dataclass(frozen=True)
class Mapped:
    """A Watch 3 Pro stock card: a number the firmware maps to one of its views (0x18..0x21)."""
    key: int


Card = Widgets | View | Mapped


@dataclass(frozen=True)
class Cards:
    wrap: bool
    cards: tuple[Card, ...]


def encode_card(card: Card, wire: Wire = WP2) -> bytes:
    if isinstance(card, View):
        if not 0 < card.view <= 0xFFFF:
            raise ValueError(f"bad view id {card.view}")
        return bytes([VIEW]) + card.view.to_bytes(2, "little")
    if isinstance(card, Mapped):
        if wire is not WP3 or not 0 <= card.key <= 0xFFFF:
            raise ValueError(f"bad mapped card {card.key} (Watch 3 Pro only)")
        return bytes([MAPPED]) + card.key.to_bytes(2, "little")
    if not 0 < len(card.widgets) <= MAX_WIDGETS:
        raise ValueError(f"a widget card holds 1..{MAX_WIDGETS} widgets")
    if any(not (0 <= w <= 0xFF and 0 <= p < 1 << 8 * wire.param_bytes) for w, p in card.widgets):
        raise ValueError(f"widget ids are bytes, params {wire.param_bytes} bytes")
    return bytes([WIDGETS, len(card.widgets)]) + b"".join(
        bytes([w]) + p.to_bytes(wire.param_bytes, "little") for w, p in card.widgets)


def encode_set(cards: Cards, wire: Wire = WP2) -> bytes:
    if len(cards.cards) > MAX_CARDS:
        raise ValueError(f"at most {MAX_CARDS} cards")
    return bytes([SET, int(cards.wrap), len(cards.cards)]) + b"".join(encode_card(c, wire) for c in cards.cards)


def decode(reply: bytes, wire: Wire = WP2) -> Cards:
    """A get reply: the cards after the leading byte, in the request's encoding."""
    if len(reply) < 3:
        raise ValueError(f"short cards reply {reply.hex()}")
    wrap, count, at, cards = bool(reply[1]), reply[2], 3, []
    pair = 1 + wire.param_bytes
    for _ in range(count):
        kind = reply[at] if at < len(reply) else None
        if kind in (VIEW, MAPPED) and at + 3 <= len(reply) and (kind == VIEW or wire is WP3):
            value = int.from_bytes(reply[at + 1:at + 3], "little")
            cards.append(View(value) if kind == VIEW else Mapped(value))
            at += 3
        elif kind == WIDGETS and at + 2 <= len(reply) and at + 2 + pair * reply[at + 1] <= len(reply):
            n = reply[at + 1]
            cards.append(Widgets(tuple((reply[at + 2 + pair * i],
                                        int.from_bytes(reply[at + 3 + pair * i:at + 2 + pair * (i + 1)], "little"))
                                       for i in range(n))))
            at += 2 + pair * n
        else:
            raise ValueError(f"bad card at byte {at} of {reply.hex()}")
    return Cards(wrap, tuple(cards))


def with_apps(cards: Cards, wire: Wire = WP2) -> Cards:
    """The list with a card holding the Apps widget at the end, unless one has it already."""
    if any(isinstance(c, Widgets) and (wire.app_widget, 0) in c.widgets for c in cards.cards):
        return cards
    if len(cards.cards) >= MAX_CARDS:
        raise ValueError(f"all {MAX_CARDS} cards are taken")
    return Cards(cards.wrap, cards.cards + (Widgets(((wire.app_widget, 0),)),))


def page_slot(card: Card, wire: Wire = WP2) -> int | None:
    """The app slot whose page this card is."""
    if isinstance(card, View) and wire.page_view <= card.view < wire.page_view + wire.slots:
        return card.view - wire.page_view
    return None


def pages(cards: Cards, wire: Wire = WP2) -> list[int]:
    """The apps' pages in the order a swipe from the face shows them (wp2-core cards.rs `pages`)."""
    slots = [s for s in (page_slot(c, wire) for c in cards.cards) if s is not None]
    return slots[::-1] if wire.near_face_last else slots


def with_pages(cards: Cards, slots: list[int], wire: Wire = WP2) -> Cards:
    """The list with these app pages, nearest the face first, together next to the face; the other cards keep their
    order. Several pages run from stub 69 on a Watch 3 Pro (docs/app-guide.md, "Page")."""
    if any(not 0 <= s < wire.slots for s in slots) or len(set(slots)) != len(slots):
        raise ValueError(f"app slots 0..{wire.slots - 1}, each once")
    rest = tuple(c for c in cards.cards if page_slot(c, wire) is None)
    views = tuple(View(wire.page_view + s) for s in slots)
    new = Cards(cards.wrap, rest + views[::-1] if wire.near_face_last else views + rest)
    if len(new.cards) > MAX_CARDS:
        raise ValueError(f"{len(new.cards)} cards: the watch takes {MAX_CARDS}")
    return new


def parse_card(spec: str) -> Card:
    """`view:0xB2`, `mapped:0x21` (Watch 3 Pro) or `widgets:0x19,0x40/2` (id[/param], comma separated)."""
    kind, _, rest = spec.partition(":")
    if kind == "view":
        return View(int(rest, 0))
    if kind == "mapped":
        return Mapped(int(rest, 0))
    if kind == "widgets":
        pairs = []
        for item in rest.split(","):
            wid, _, param = item.partition("/")
            pairs.append((int(wid, 0), int(param, 0) if param else 0))
        return Widgets(tuple(pairs))
    raise ValueError(f"bad card {spec!r}: view:ID, mapped:N or widgets:ID[/PARAM],...")


def to_json(cards: Cards) -> dict:
    return {"wrap": cards.wrap, "cards": [
        {"view": c.view} if isinstance(c, View) else {"mapped": c.key} if isinstance(c, Mapped)
        else {"widgets": [{"id": w, "param": p} for w, p in c.widgets]}
        for c in cards.cards]}


async def get(s, wire: Wire = WP2) -> Cards:
    return decode(await s.request(SYSTEM, CMD, bytes([GET]), REPLY), wire)


async def put(s, cards: Cards, wire: Wire = WP2) -> None:
    reply = await s.request(SYSTEM, CMD, encode_set(cards, wire), REPLY)
    if reply[:1] != b"\0":
        raise ValueError(f"cards set refused: {reply.hex()}")


# Stub 70 on a Watch 3 Pro keeps the app pages apart from the stock list (wp2-core pagelist.rs), one per app slot and
# PAGES_MAX at most, so they don't take any of its 8 cards. PAGES [0] gets them, [1, n, n slots] sets them, nearest the face first; both
# answer [status, n, n slots]. An older stub answers BAD_REQUEST (`with_pages` then puts them in the stock list).
PAGES = 0x90AB
PAGES_GET, PAGES_SET = 0, 1
PAGE_LIST_STUB = 70
PAGES_MAX = 24  # wp2-core pagelist.rs MAX


def encode_pages(slots: list[int]) -> bytes:
    if any(not 0 <= s < APP_SLOTS for s in slots) or len(set(slots)) != len(slots):
        raise ValueError(f"app slots 0..{APP_SLOTS - 1}, each once")
    if len(slots) > PAGES_MAX:
        raise ValueError(f"at most {PAGES_MAX} pages")
    return bytes([PAGES_SET, len(slots), *slots])


def decode_pages(reply: bytes) -> list[int]:
    """The slots of a PAGES reply after its status byte (install._call strips it)."""
    if not reply or len(reply) != 1 + reply[0]:
        raise ValueError(f"bad pages reply {reply.hex()}")
    return list(reply[1:])


async def stub_pages(s, slots: list[int] | None = None) -> list[int]:
    """The app pages the stub keeps (stub 70), nearest the face first; with `slots`, sets them first."""
    from . import install
    payload = bytes([PAGES_GET]) if slots is None else encode_pages(slots)
    return decode_pages(await install._call(s, PAGES, payload))
