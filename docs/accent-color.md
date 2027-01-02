# Accent color (loader of 2026-12-13; the user's setting from the loader of 2026-12-18, no ABI bump; face and accent together on the Watch 3 Pro from stub 68)

An app can read the active watch face and the accent color the user picked for it in the face editor
(long press the face -> its gear -> **Colour**). Stock side: `docs/recon.md`, "Watch face boot guard" (the
face list `WfmPara`). Emulator proof: `scripts/accent_e2e.py` on the fork, and the app
[accent-color](https://github.com/cmf-tech-community/apps/tree/main/apps/accent-color) that this service was
built for.

## What the watch stores

The accent is a **per-face index**, not an RGB value. The user's choice lives in the face list in RAM,
`WfmPara` at `0x3801AE50` (JX402 1.0.0.73), in the active style's entry at `+7` (entries are 16 B from
`0xC`). The face's own resources map the index to a color; the editor cycles the indices (swipe up = next,
down = previous, crown press sets it), 1 to 10 (`0` = not set, "Already the last colour" at 10). The stock
saves the list to NAND (data_storage type 1), so the choice survives a reboot.

Because the palette belongs to the face, no color *names* exist on the watch. `wp2_core::accent::PALETTE`
is the WP2 Activity Mood palette, sampled from the panel in the emulator (the emulator dims colors, so a
shade may read darker than on the watch).

## Watch 3 Pro

The same entry layout on 1.0.1.77, with the list at `0x38026CAC` (`wfguard::WP3`). Turning the crown in the
Duskscape editor writes 1 to 7 to `+7`: orange, grey, red, yellow, green, cream, mint
(`cmf_wp2_app::accent::PALETTE_WP3`).

The stock has them in one table here too: 7 colors at `0x10235316`, read by `0x100D2C74` (found by rolontloss, PR #105;
`wp2_core::accent::FACE_WP3`). A face has a color when its list entry's `att` has bit 0x02 (`ATT_COLOUR`): the editor then
shows a Colour page. Of the seven stock faces, Duskscape (`0x112`, att `0x0A`) and CitrusDash (`0x113`, att `0x0E`) have
one; Lumen Beam (`0x114`), Vive Lite, BriqBot, Rainbow Lollipop and DataPulse (`0x335` to `0x338`) have att `0x08` and
keep their own colors. The SDK's `PALETTE_WP3` holds the firmware table too, and `Face::color` names the color of any
face with a Colour page; the values it had before, sampled from the editor's dots, were the emulator's dimmed shades.
The emulator draws CitrusDash's tint with red and blue swapped (orange shows blue, grey stays grey), while the face
picker's preview of it is orange: an emulator quirk, not checked on a watch.

## The call

SDK: `cmf_wp2_app::accent::Accent`.

```rust
use cmf_wp2_app::accent::Accent;
let Ok(accent) = Accent::open(api) else { /* older loader: no accent service */ };
let face = accent.face()?;        // Face { count, active, att, kind, id, color }
face.color;                      // the index, e.g. 1
face.color();                    // Some(("Red", 0xA141)) from the watch's palette, None when the face is not sampled
face.kind_name();                // "Built-in" | "Album" | "Download"
```

- `Accent::open(api)` probes the service once: `Err(UNSUPPORTED)` (`-95`) on a loader without it, or when
  `abi_minor < 2`.
- `face()` returns the active face and its color index. `count()` 0 means the face list is not ready yet
  (the response is zeroed) - retry after a moment or on `RESUME`.
- The index is what the editor shows; show it even when the palette has no name for it (`Color N`).

## Wire format

A batch holding one ACCENT record, alone, `wp2_core::accent::request`:

```text
[0x1E, 0x80, 0x00, 0x00, op, index_lo, index_hi, 0, <124 bytes of response space>]
 ^ opcode  ^ payload length 128    ^ operation (0 = face)  ^ index u16 LE, 0
```

132 bytes in all (`wp2_core::accent::RECORD`). The loader fills the response space (offsets from the
record start):

| Offset | Field |
|---|---|
| 8 | magic u32 LE `0x3DAFB58D` |
| 12 | face count |
| 13 | active face index |
| 14 | active face attributes |
| 15 | active face kind (0 built-in, 1 album/photo, 2 download) |
| 16 | **accent color index** |
| 17 | model: 0 Watch Pro 2, 1 Watch 3 Pro |
| 20 | active face id u32 LE |

Returns 0 (response filled), 1 (face list not ready, response zeroed), `-22` (malformed request), `-95`
(Watch 3 Pro loader before it had the face list).

`0x1E` is the first opcode free after the memory arena's `0x1D`; an older loader answers `-22` to it.

## Setting (loader of 2026-12-18)

Before the setting, an app's accent depended on the color the face editor had set, and only two faces had a known
palette. The setting makes the accent a watch-wide choice the loader keeps:

- **Follow face** (the default, and the behavior before the setting): the face's color when its palette is known,
  else the stock accent.
- **A color** of the palette below, whatever the face shows.
- **Custom** (loader with setting version 2): any RGB565 color, set from a hex value on the phone. The watch keeps it while
  another choice is active, so Custom stays a stop on the crown once set.

The loader keeps the setting in `/NAND:/wp2apps/accent.cfg`, written as `accent.new` and renamed, so a cut write leaves
the old file. Version 2 is 10 bytes: `"WPAC"`, 2, choice (0, 1 to 8, or `0x80` Custom), its complement, 1 when a
custom color is saved (else 0), the custom RGB565 `u16` LE. The first loader wrote version 1 (the first 8 bytes, with
version 1 and a 0 in place of the flag), which the newer one still reads. No file, or a damaged one, means Follow
face; Follow face with no custom color saved deletes the file. It survives a reboot and a loader update; `wp2apps`
never writes it.

The Accent app (fmctools/apps `apps/accent`) is the picker: the crown turns through Follow face and the eight colors
with a live preview, a crown press (or a tap) sets the one shown, a right swipe leaves. The phone sets it too: the
app reads key `accent` from its storage in FMC Companion when it opens (`fmc://set?app=accent&key=accent&value=Teal`,
or typed on the app's page); the value is a color name, `Follow face` or `face`, the number 0 to 8, or a hex color
(`#22CFE0`, `#2CE`, or six digits without the `#`) for Custom. A phone value is applied once, so a later choice on
the watch stays. FMC Companion's Accent page has the palette, the system color picker and a hex field; it shows the
color as the panel draws it (RGB565 drops the low bits: `#800080` shows as `#840084`) and its contrast on black,
noting a color under 3:1 as too dark to read as text. The loader takes any value: the user decides.

### The palette

| # | Name | sRGB | RGB565 | On black |
|---|---|---|---|---|
| 1 | Orange | `#FF4419` | `0xFA23` | 6.1:1 |
| 2 | Red | `#FF4F6A` | `0xFA6D` | 6.5:1 |
| 3 | Amber | `#FFB000` | `0xFD80` | 11.6:1 |
| 4 | Green | `#3DD68C` | `0x3EB1` | 11.2:1 |
| 5 | Teal | `#22CFE0` | `0x267C` | 11.1:1 |
| 6 | Blue | `#6AA2FF` | `0x6D1F` | 8.2:1 |
| 7 | Violet | `#B892FF` | `0xBC9F` | 8.7:1 |
| 8 | Pink | `#FF7FD0` | `0xFBFA` | 9.2:1 |

Why these:

- **Orange is the stock accent** (`0xFA23`, the Settings title), so the first choice gives back the watch's own look.
- **Nothing reads worse than the stock.** Apps draw titles and active parts in the accent on black, so every color
  reads at least 6:1 on black (WCAG 2 contrast, computed on the RGB565 value the panel gets), where the stock orange
  sits at 6.1:1. Pure blue (`#0000FF`, 2.4:1) and dark reds fail that, so Blue and Red are lighter than their
  textbook shades.
- **Eight hues around the wheel, each easy to tell apart.** No two are closer than 29 (CIE76 ΔE, Blue and Violet)
  after RGB565 rounding; Lime and White were left out because they sat too close to Green and to the white body text.
- **One crown turn.** Eight colors and Follow face are nine stops, one dot each in a row that fits the round screen.
- **Text on an accent fill:** every color here takes black text (black contrasts more on all eight);
  `accent::on_accent(rgb)` picks black or white for any color, the face colors included.

`wp2_core::accent::COLORS` is the source; the SDK's copy is checked against it by a wp2-core test, and apps can ask the
loader for the palette (op 3), so a later loader can add colors without an app update.

### What Follow face draws

The face's color as RGB565 when its palette is known (`wp2_core::accent::face_rgb`): every Watch Pro 2 face, read
with the Activity Mood palette (as the SDK's `Face::color` does), and the Watch 3 Pro's with a Colour page. The Watch Pro 2
values are the stock's own table (`FACE_WP2`: 10 colors at `0x101FF59C`, one table for every face; docs/recon.md "Quick
settings, font and accent"), and so are the Watch 3 Pro's (`FACE_WP3`). Any other face, or none set: the stock accent,
reported as source 3.

### Ops 1 to 4

The same 132-byte record as op 0 (`[0x1E, 0x80, 0, 0, op, index u16 LE, 0, 124 bytes]`). Op 0 keeps its meaning.

| Op | Index | Answers |
|---|---|---|
| 1 get | 0 | the effective accent (below) |
| 2 set | 0 = Follow face, 1 to 8 a color, `0x80` the saved custom color | saves to NAND, then answers as op 1; `-5` if NAND refused, `-2` for `0x80` with no custom color saved |
| 3 color | 1 to 8 | `magic u32`, RGB565 `u16` at 4, name length at 6, ASCII name from 8 |
| 4 custom | the RGB565 color | saves it as the custom color and chooses it, then answers as op 1 (loader with setting version 2) |

Op 1, 2 and 4 response (offsets in the response space, which starts 8 bytes into the record):

| Offset | Field |
|---|---|
| 0 | magic u32 LE `0x3DAFB58D` |
| 4 | choice: 0 Follow face, 1 to 8, `0x80` Custom |
| 5 | source: 1 the user's color, 2 the face's color, 3 the stock accent |
| 6 | effective RGB565 u16 LE |
| 8 | colors in the palette |
| 9 | model: 0 Watch Pro 2, 1 Watch 3 Pro |
| 10 | the face color's RGB565 u16 LE, 0 when unknown |
| 12 | the face's color index (op 0's) |
| 13 | 1 when a custom color is saved, else 0 (always 0 on the loader of 2026-12-18) |
| 14 | the custom RGB565 u16 LE |

Any other op or index: `-22`. The loader of 2026-12-18 answers `-22` to op 4, and a loader from before the setting to
ops 1 to 4 (the SDK turns that into
`UNSUPPORTED`), a Watch 3 Pro loader before the face list `-95` to all of them.

### SDK

```rust
use cmf_wp2_app::accent::{self, Accent, Source};
let color = accent::accent_or_stock(api);  // i32 RGB565 for LVGL or the canvas: the setting, or the stock accent
let a = Accent::open(api)?;
let s = a.get()?;                           // Setting { choice, source, rgb, count, model, face_color, face_rgb, custom }
a.set(5)?;                                  // Teal; a.set(accent::FOLLOW_FACE) goes back to the face
a.color(1);                                 // Some(("Orange", 0xFA23)) from the loader
a.set_rgb(accent::rgb565(0x800080))?;       // Custom; UNSUPPORTED on the loader of 2026-12-18
a.set(accent::CUSTOM)?;                     // back to the saved custom color (s.custom)
accent::parse_hex("#22CFE0");               // Some(0x22CFE0); rgb888 turns RGB565 back into hex
accent::on_accent(s.rgb);                   // stock::BLACK or stock::WHITE for text on an accent fill
```

`accent_or_stock` works on every loader (older ones give `stock::ACCENT`); call it once per screen or on `RESUME`.

### Where the loader uses it

The Watch Pro 2's Apps menu title ("Apps") draws in the effective accent. Its red Delete button stays red: it means
danger, not the accent. On the Watch 3 Pro a pick also sets the face's color (next section).

## Face and accent together (Watch 3 Pro, stub 68, stub header version 8)

On the Watch 3 Pro the accent setting and the face's color follow each other:

- **Accent to face.** When the user picks a color in the Accent app or on FMC Companion's Accent page (op 2 or op 4
  with a color or Custom), the loader also sets the active face's color to the nearest of the seven face colors (CIE76
  ΔE on Lab, `wp2_core::accent::nearest_face_wp3`; Teal gives Mint, Amber gives Yellow, Orange and Red give
  themselves), through the stock `set_color` (`0x100D5A94`, which refuses photo faces) and the stock save of the face
  list (`WfmPara_Save`, `0x100D577C`): the same calls the editor makes (`wfguard::set_face_color`). Only when the face
  has a Colour page and its color differs, so one pick is at most one write. Follow face changes nothing on the face.
  The loader does this on any Watch 3 Pro firmware.
- **Face to accent.** When the user picks a color in the stock face editor, the FMC stub's hook on the editor's
  `set_color` call (`0x101CF128`, header version 8) sees the entry change from a set color to another and switches the
  accent setting to Follow face (one `accent.cfg` write through `accent::nand`, only if it was something else). The
  accent then is the face's color. The editor's call when it opens (with the current color, or the default when none
  was set) changes nothing. Ember's stub (header 0x10 on) does not have this hook.
- **No loop.** The loader's own face write calls `set_color` directly, not through the editor's call site, so the hook
  never sees it; the hook writes only the setting, never the face.

The stock screens themselves draw in the accent in Ember only (next section). An earlier version of this change (PR
#105) repointed the 68 `movw rN, #0xFA23` of the stock UI at stub thunks on the FMC firmware; Ember's setter, chart and
picture hooks do that job on both watches and cover the pictures too, so that part was dropped.

## Ember: the whole system

In Ember (docs/firmwares.md) the stock UI follows the same setting: the accent of the Accent app, or the face's color.
A color chosen in the app, of the palette or Custom, is drawn as it is (stub 56, loader 11), with a dark shade of it on a
fill, or white on a dark one (`Effective::ember`). Of the face's color, as in figOS, only the hue is used:
`wp2_core::accent::soft` picks the nearest of figOS's soft schemes (a light color and
a dark ink on it; a white accent gives the neutral lavender, a grey or black one a grey). Orange and red are a little
stronger than in figOS and indigo is added, so the ten face colors stay apart.

The faces follow: the stock keeps the ten colors a face can have in one table, which the editor's dots and the faces'
rings and lines read, and Ember puts the soft tones there (`FACE_SOFT`). So a dot, the face and, following it, the system are one color.
What a face has as a picture keeps its own.

The stock has one accent, the literal `0xFA23`; its danger red `0xD0C4` (delete, power off, hang up) is another color
and stays. `fw/wp2-stub/src/accent.rs` swaps the accent where it passes:

- the seven `lv_obj_set_style_*` setters that take a color, and `lv_style_set_text_color`: their last jump goes to us;
- the four chart series drawn in it;
- pictures: after the stock decodes one, `accent::repaint` redraws the accent's pixels, edges included, if the picture
  has any of exactly `0xFA23`. White on a filled button becomes the ink;
- switches and ticked circles that are on, white in the stock: `ON` in `accent.rs` lists their pictures, and
  `accent::tint` keeps only their shape, and a dark knob as it is (the Watch 3 Pro's switches).

The last choice wins: a color picked in the stock face editor, by a swipe or the crown, puts the setting back to "Follow
the face" (`wp2_face_color` in `accent.rs`, in place of the `bl` at `0x101B3CB8`; `0x101CF1E0` on the Watch 3 Pro). Only a
step to another color counts, not opening the editor. A custom color stays saved.

The activity rings do not follow it unless told to: calories, exercise and stand have the Apple Watch's colors, `#FA114F`, `#A6FF00` and
`#00FFF6`, in the Activity app and on its cards, numbers and icons included (`RINGS` in `src/wp2apps/firmware.py` and
`accent.rs`). The part of a ring still to do stays the stock's grey. On the Watch Pro 2, Settings > "Activity" > "Colors"
brings the stock's scheme back, the accent, near white and grey (`ring` in `fw/wp2-stub/src/accent.rs`): the setters above
swap the colors as they pass, so the app is not patched twice. The Watch 3 Pro's Ember has no such setting.

The Watch 3 Pro's Ember does the same with that watch's addresses, pictures (`ON` in its `stock.rs`) and seven face colors
(`FACE_SOFT_WP3`). A few orange uses there do not pass the setters and stay orange (docs/recon.md "Watch 3 Pro: Ember").

The setting is read from NAND at boot and at any message to the loader's view, so a color set in the Accent app shows on
the next stock screen. It is read on `ui_service` only: the picture hook runs on the thread that loads pictures, and a file
read there left 292 of its 1256 bytes of stack (Cinder: 548). Apps and the loader call `lv_obj_set_local_style_prop`
itself: their colors are not changed. The ACCENT service answers on Ember with the accent as the system draws it and
the face's color in its soft tone, so an app that asks draws the system's color. An
app with the stock orange (`stock::ACCENT`) written into it gets the system's color too, in texts, arcs, borders and the
filled part of a slider (`app_color` in the loader's accent.rs); an object filled with it stays orange, as the white text on it would
be lost. Colors in an app's own pictures and canvases are its own.

## For agents

- Draw in the user's accent: `accent::accent_or_stock(api)`; it already falls back.
- Read the current face accent:
  `Accent::open(api)` then `face()`; use `face.color` (index), `face.color()` (name and RGB565, if known),
  `face.kind_name()` and `face.id`.
- Do not invent color names: the watch stores only the index, and the palette is the face's
  (`wp2_core::accent::PALETTE` covers the stock WP2 face).
- The service runs on the UI thread like storage: call it from the app thread, not in a busy loop; one
  call per screen or `RESUME` is enough (the value only changes while the editor is open, and the face
  is not visible then).
- To draw the color: `lv::Prop::BgColor` with `i32::from(rgb565)`, a circle with `stock::CIRCLE`.
- Verify changes in the emulator (`scripts/accent_e2e.py` on the fork) before a watch gets anything.
