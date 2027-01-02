import struct
import unittest

from wp2apps import icons


def solid(r, g, b):
    return icons.rgb565(2, 2, bytes((r, g, b, 255)) * 4)


class IconPackTest(unittest.TestCase):
    def test_fnv1a32_vectors(self):
        self.assertEqual(icons.fnv1a32(b""), 0x811C9DC5)
        self.assertEqual(icons.fnv1a32(b"a"), 0xE40C292C)
        self.assertEqual(icons.fnv1a32(b"foobar"), 0xBF9CF968)

    def test_layout_matches_the_core(self):
        data = icons.build([("net.whatsapp.WhatsApp", "WhatsApp", solid(0, 255, 0)),
                            ("com.apple.mobilemail", "Mail", solid(0, 0, 255))])
        magic, version, count, side, fmt = icons.HEAD.unpack_from(data)
        self.assertEqual((magic, version, count, side, fmt), (b"WPIC", 1, 2, 48, 1))
        rows = [icons.ENTRY.unpack_from(data, icons.HEAD.size + i * icons.ENTRY.size) for i in range(2)]
        self.assertLess(rows[0][0], rows[1][0])
        self.assertEqual(len(data), icons.HEAD.size + 2 * icons.ENTRY.size + 2 * icons.ICON)
        by_name = {r[3][:r[2]]: r for r in rows}
        mail = by_name[b"Mail"]
        self.assertEqual(mail[0], icons.fnv1a32(b"com.apple.mobilemail"))
        self.assertEqual(struct.unpack_from("<H", data, mail[1])[0], 0x001F)

    def test_refusals(self):
        with self.assertRaisesRegex(ValueError, "share a hash"):
            icons.build([("costarring", "a", solid(1, 1, 1)), ("liquid", "b", solid(1, 1, 1))])
        with self.assertRaises(ValueError):
            icons.build([])

    def test_names_trim_on_a_character(self):
        self.assertEqual(icons.trim("x" * 30 + "\u00e9"), b"x" * 30)
        self.assertEqual(len(icons.trim("y" * 40)), 31)


if __name__ == "__main__":
    unittest.main()
