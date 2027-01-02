import asyncio
import contextlib
import io
import unittest
from unittest import mock

from wp2apps import cards, cli
from wp2apps.cards import Cards, View, Widgets


def quiet():
    return contextlib.redirect_stderr(io.StringIO())


class FakeSession:
    def __init__(self, reply):
        self.reply, self.calls = reply, []

    async def request(self, c1, c2, payload, expect, timeout=6.0):
        self.calls.append((c2, payload, expect))
        return self.reply


class CardsTest(unittest.TestCase):
    def test_encode_set(self):
        got = cards.encode_set(Cards(True, (View(0xB2), Widgets(((0x19, 0), (0x40, 2))))))
        self.assertEqual(got, bytes.fromhex("01 01 02" "02b200" "0102 1900 4002"))

    def test_decode_get_reply(self):
        reply = bytes.fromhex("01 00 03" "02b200" "0101 0700" "02 f000")
        self.assertEqual(cards.decode(reply), Cards(False, (View(0xB2), Widgets(((7, 0),)), View(0xF0))))

    def test_roundtrip(self):
        c = Cards(True, (Widgets(((1, 0), (25, 3), (37, 0), (49, 1))), View(0x73)))
        self.assertEqual(cards.decode(b"\x01" + cards.encode_set(c)[1:]), c)

    def test_decode_rejects_truncated(self):
        for bad in ("01", "010001", "01000102b2", "0100010103 0700", "01000107"):
            with self.subTest(bad), self.assertRaises(ValueError):
                cards.decode(bytes.fromhex(bad))

    def test_limits(self):
        with self.assertRaises(ValueError):
            cards.encode_set(Cards(False, (View(1),) * 9))
        with self.assertRaises(ValueError):
            cards.encode_card(Widgets(((1, 0),) * 5))
        with self.assertRaises(ValueError):
            cards.encode_card(Widgets(()))
        with self.assertRaises(ValueError):
            cards.encode_card(View(0))

    def test_wp3_params_are_u16(self):
        c = Cards(False, (Widgets(((cards.WP3.app_widget, 0), (0x18, 0x105))), View(0x151)))
        wire = cards.encode_set(c, cards.WP3)
        self.assertEqual(wire, bytes.fromhex("0100020102180000180501025101"))
        self.assertEqual(cards.decode(b"\x01" + wire[1:], cards.WP3), c)
        with self.assertRaises(ValueError):
            cards.encode_card(Widgets(((0x18, 0x100),)))  # a u8 on the Watch Pro 2
        stock = bytes.fromhex("010004" "032100" "031900" "02f000" "0102" "0c0000" "180100")
        got = cards.decode(stock, cards.WP3)
        self.assertEqual(got.cards[:2], (cards.Mapped(0x21), cards.Mapped(0x19)))
        self.assertEqual(got.cards[3], Widgets(((0x0C, 0), (0x18, 1))))
        self.assertEqual(cards.encode_set(got, cards.WP3)[1:], stock[1:])
        with self.assertRaises(ValueError):
            cards.decode(stock, cards.WP2)  # no type 3 on the Watch Pro 2
        self.assertEqual(cards.parse_card("mapped:0x21"), cards.Mapped(0x21))
        added = cards.with_apps(Cards(False, ()), cards.WP3)
        self.assertEqual(added.cards, (Widgets(((0x18, 0),)),))
        self.assertIs(cards.with_apps(added, cards.WP3), added)

    def test_with_apps(self):
        base = Cards(False, (View(0xB2),))
        added = cards.with_apps(base)
        self.assertEqual(added.cards[-1], Widgets(((cards.APPS_WIDGET, 0),)))
        self.assertIs(cards.with_apps(added), added)
        with self.assertRaises(ValueError):
            cards.with_apps(Cards(False, (View(1),) * 8))

    def test_pages_stand_next_to_the_face(self):
        from wp2apps.cards import Mapped
        stock = Cards(False, (Mapped(0x21), Widgets(((0x0C, 0),)), View(0x151 + 9)))
        # Watch 3 Pro: the last card is next to the face, so the nearest page goes last
        got = cards.with_pages(stock, [4, 1, 7], cards.WP3)
        self.assertEqual(got.cards, (Mapped(0x21), Widgets(((0x0C, 0),)), View(0x158), View(0x152), View(0x155)))
        self.assertEqual(cards.pages(got, cards.WP3), [4, 1, 7])
        self.assertEqual(cards.with_pages(got, [], cards.WP3).cards, stock.cards[:2])
        # Watch Pro 2: the first card is next to the face
        got = cards.with_pages(Cards(False, (View(0xB2),)), [3, 0], cards.WP2)
        self.assertEqual(got.cards, (View(0xFB), View(0xF8), View(0xB2)))
        self.assertEqual(cards.pages(got, cards.WP2), [3, 0])
        # stub 71: slots 24..127 have pages on the Watch 3 Pro (0x169..0x1D0), the Watch Pro 2 stays at 24
        self.assertEqual(cards.with_pages(stock, [127], cards.WP3).cards[-1], View(0x1D0))
        self.assertEqual(cards.pages(Cards(False, (View(0x1D0),)), cards.WP3), [127])
        self.assertEqual(cards.pages(Cards(False, (View(0x1D1),)), cards.WP3), [])
        for bad in ([1, 1], [128], [-1]):
            with self.assertRaises(ValueError):
                cards.with_pages(stock, bad, cards.WP3)
        with self.assertRaises(ValueError):
            cards.with_pages(stock, [24], cards.WP2)
        with self.assertRaises(ValueError):
            cards.with_pages(Cards(False, (View(1),) * 7), [0, 1], cards.WP3)

    def test_stub_pages(self):
        # stub 70: the pages through PAGES, apart from the 8 cards; six of them and every slot fit
        s = FakeSession(bytes([0, 6, 1, 2, 3, 4, 5, 6]))
        self.assertEqual(asyncio.run(cards.stub_pages(s, [1, 2, 3, 4, 5, 6])), [1, 2, 3, 4, 5, 6])
        self.assertEqual(s.calls, [(cards.PAGES, bytes([1, 6, 1, 2, 3, 4, 5, 6]), cards.PAGES | 0xA000)])
        s = FakeSession(bytes([0, 2, 7, 3]))
        self.assertEqual(asyncio.run(cards.stub_pages(s)), [7, 3])
        self.assertEqual(s.calls, [(cards.PAGES, bytes([0]), cards.PAGES | 0xA000)])
        self.assertEqual(cards.encode_pages(list(range(24)))[:2], bytes([1, 24]))
        self.assertEqual(cards.encode_pages([127, 24]), bytes([1, 2, 127, 24]))  # stub 71's slots
        for bad in ([1, 1], [128], [-1], list(range(25))):
            with self.assertRaises(ValueError):
                cards.encode_pages(bad)
        with self.assertRaises(ValueError):
            cards.decode_pages(bytes([3, 1]))
        with self.assertRaises(ValueError):
            asyncio.run(cards.stub_pages(FakeSession(b"\x01")))  # an older stub: BAD_REQUEST

    def test_declared(self):
        from wp2apps import install, package
        header = b"WP2A" + bytes(package.HEADER_SIZE - 4)
        for reply, want in ((b"\0" + header + b"WP2F\x03\x02\0\0", ["widget", "page"]),
                            (b"\0" + header + bytes(8), []), (b"\0", None)):
            s = FakeSession(reply)
            self.assertEqual(asyncio.run(install.declared(s, 5)), want)
            self.assertEqual(s.calls, [(install.INFO, bytes([5, install.INFO_FEATURES]), install.INFO | 0xA000)])
        with self.assertRaises(ValueError):
            asyncio.run(install.declared(FakeSession(b"\x01"), 5))

    def test_parse_card(self):
        self.assertEqual(cards.parse_card("view:0xB2"), View(0xB2))
        self.assertEqual(cards.parse_card("widgets:0x19,64/2"), Widgets(((0x19, 0), (64, 2))))
        for bad in ("tile:1", "view:", "widgets:", "widgets:1,,2", "view:0xB2,1", "widgets:0x40/2/3"):
            with self.subTest(bad), self.assertRaises(ValueError):
                cards.parse_card(bad)

    def test_cli_set_args(self):
        args = cli.parser().parse_args(["cards", "set", "view:0xB2", "widgets:0x40/2", "--wrap", "--hci-port", "9"])
        self.assertEqual((args.action, args.card, args.wrap, args.hci_port), ("set", ["view:0xB2", "widgets:0x40/2"],
                                                                               True, 9))
        with quiet(), self.assertRaises(SystemExit):
            cli.parser().parse_args(["cards", "set", "view:0xB2"])  # no --hci-port / --address

    def test_cli_set_rejects_bad_cards_before_connecting(self):
        for card in ("view:", "widgets:0x100", "tile:1"):
            with self.subTest(card), mock.patch.object(cli, "with_watch") as watch, quiet():
                self.assertEqual(cli.main(["cards", "set", card, "--hci-port", "9"]), 1)
                watch.assert_not_called()
        with mock.patch.object(cli, "with_watch") as watch, quiet():
            self.assertEqual(cli.main(["cards", "set", *["view:1"] * 9, "--hci-port", "9"]), 1)
            watch.assert_not_called()

    def test_get_and_put_requests(self):
        s = FakeSession(bytes.fromhex("010101 02b200"))
        self.assertEqual(asyncio.run(cards.get(s)), Cards(True, (View(0xB2),)))
        self.assertEqual(s.calls, [(0x906D, b"\0", 0xA06D)])
        ok = FakeSession(b"\0")
        asyncio.run(cards.put(ok, Cards(False, (View(0xF0),))))
        self.assertEqual(ok.calls, [(0x906D, bytes.fromhex("010001 02f000"), 0xA06D)])
        with self.assertRaises(ValueError):
            asyncio.run(cards.put(FakeSession(b"\x01"), Cards(False, ())))


if __name__ == "__main__":
    unittest.main()
