# Firmwares

A firmware is the stock `app.bin` of one or more watch models patched with a stub, labelled on the About page.
The core all firmwares share lives in `fw/` and `src/wp2apps/`; what makes a firmware itself lives in
`firmwares/<name>/`. The folder name is the firmware's name: About shows `<version>-<name>` (lowercase letters and
digits, at most 19 characters with the version).
figOS is the exception: it is built and released by the fmctools/figOS fork (`boards/wp2/firmware`, its own
release workflow), which uses this repository as a submodule and its `scripts/publish-fmc`.

```text
fw/wp2-core/        shared no_std logic (host-tested)
fw/wp2-stub/        lib: the WP2 stub's hooks and modules, StubHeader and the stock set HEADER
fw/wp2-loader/      the loader, the same for every firmware
src/wp2apps/        firmware.py (patcher, stock addresses), aboutlabel.py, build.py (reads firmware.toml)
firmwares/<name>/
  firmware.toml     the models it builds and how
  wp2-stub/         a bin crate: puts a StubHeader in .header
  wp3-stub/         Watch 3 Pro stub crate, if the firmware has that model
```

## firmware.toml

```toml
out = "target"           # optional; default target/<name>/

[wp2]                    # Watch Pro 2, stock 1.0.0.73
stub = "fmc-wp2-stub"    # cargo package of the stub binary
weak = 350               # optional: a fourth vibration level, permille
motor = 700              # optional: stock vibrations at this share
drop_views = ["calc_view"]  # optional: stock views (by name) that close themselves at once (needs gone_view)
keep_widgets = [0x19]    # optional: the only stock widgets (wgt_reg ids) left; the other slots are cleared
empty_res_e = true       # optional, with --ota: res_e (Exercise videos) as an empty SDFS, so the watch erases it
quiet_hog = true         # optional: no "run time" printk from PendSV (figOS)
blob = "target/x.bin"    # optional: a file put on NOR at blob_at, after app.bin, read in place (figOS's fonts)
blob_at = 0x10270000
nand2 = true             # optional: the rest of res_e is /NAND2:, a FAT volume the stub mounts (below)
res_e = { "L.pkg" = "target/loader.wp2app" }  # optional: files packed as SDFS into res_e, read via /NAND:E/<name> (figOS: S.pkg)
emoji = "fw/emoji/twemoji.png"  # optional: built-in emoji (docs/emoji.md)
loader = "target/loader.wp2app"  # optional: the App Loader at the end of app.bin (below)

[wp3]                    # Watch 3 Pro, stock 1.0.1.77
stub = "fmc-wp3-stub"    # with the stub of Ember also drop_views, keep_widgets, res_e and fonts
loader = "target/loader-wp3.wp2app"
```

Unknown keys are refused. A model whose stock image is missing from cmf-watch-utils is skipped with a note.

## Build

```bash
make fw FIRMWARE=<name>          # loader + firmwares/<name>: <out>/app-<model>.bin, <out>/<model>-stub.bin
make fw-ota FIRMWARE=<name>      # also <out>/fw-<model>.bin (VERSION_CODE=0x10003)
uv run --locked wp2apps build firmwares/<name> [--ota]   # the firmware alone (inside nix-shell -p llvm)
```

Cargo runs from `fw/` (`fw/.cargo/config.toml`: target, link script, `fw/target`); the workspace root is the
repository's `Cargo.toml`, so `firmwares/*/wp2-stub` and `firmwares/*/wp3-stub` are members without listing them.

## The App Loader comes with the firmware

One install is enough: every firmware has the App Loader in it, and the stub puts it in the loader's slot at the face's
first load when that is empty or holds a lower package version. One with the same or a higher version, from the store,
stays; so does everything else on the watch. The phone's app order is in the loader package
([app-order.md](app-order.md)), so FMC Companion sends it again after the firmware put its own copy in.

- FMC on both watches and Ember on the Watch 3 Pro (stub 58): `loader` in `firmware.toml`, about 100 KB at the very end of
  app.bin with a trailer `"WP2L"`, u32 size (`firmware.add_loader`, `fw/wp2-core/src/bundled.rs`). It goes out in
  `TEMP.bin`, so the stock's resources are not sent again. e2e: tests/test_bundled_loader_e2e.py.
- Cinder and Ember on the Watch Pro 2 (stub 37): `L.pkg` in res_e, which they replace anyway ("Deleted stock apps" below).
  Ember's app.bin has no room for it: with its font, the emoji and a loader it would be 25 KB over the 0x34B000 partition.

The version is `loader_version` in `scripts/build-fw`. **Raise it with every change of the loader that is to reach the
watches**: a watch keeps a loader of the same version. A host takes "the firmware has its own loader" from stub 58 on
(or, before that, from `wp2apps volume` = `mounted`) and offers the store's only when its version is higher.

## A new firmware

1. `mkdir firmwares/<name>` with a `firmware.toml`.
2. Its stub: a bin crate in `firmwares/<name>/wp2-stub` depending on `fw/wp2-stub`. The whole stub of FMC is

   ```rust
   #![no_std]
   #![no_main]

   #[unsafe(link_section = ".header")]
   #[used]
   static HEADER: wp2_stub::StubHeader = wp2_stub::HEADER;
   ```

   A firmware replaces hooks with its own code: `StubHeader { applist_layout: my_layout, ..wp2_stub::HEADER }`.
   Code more than one firmware needs goes into `fw/wp2-stub`, not next to the firmware.
3. A patch to the stock image outside the stub goes into `src/wp2apps/firmware.py` (core) and gets a key in
   `firmware.toml` (`build.KEYS`).

## Deleted stock apps (Cinder)

See [Cinder storage](cinder-storage.md) for partition sizes, QEMU results and rollback limits.

Cinder hides the stock rows outside `KEEP` and deletes those apps: `drop_views` gives every view of a deleted app the
stub's `gone_view` proc (header version 7, `view::wp2_gone_view`), which pops the view again at once whatever opened
it (a launch function, a popup, a shortcut); `keep_widgets` clears the registry slots of their widgets; and the
stub's `cards_read` (`card::wp2_cards_read`) drops those widgets and the view cards of deleted views as the pager
reads the card list, so no placeholder and no dead page shows. `res_e` ships res_e with only the App Loader in it (below): the OTA image
is 18 MB instead of 57 MB and the watch overwrites the 59 MB of Exercise videos. res_e goes out with a version made from its content (`firmware.res_e_version`) and Cinder's app.bin expects the same: app.bin checks each resource partition's version against its own table at boot, and the installer writes only a file whose version differs from the running app's table (docs/recon.md). The code of the deleted apps stays in
`app.bin`, unreachable. Findings: docs/recon.md "Cinder: deleted stock apps".

`nand2 = true` (Ember, Cinder) turns the rest of res_e into `/NAND2:`, a 48 MiB FAT volume for the apps, with nothing to do for
the user: FatFs volume 3 is named `NAND2`, and the stub (37, `nand2.rs`) mounts it at the face's first load, makes the
FAT when there is none, and moves every app slot's file (`<slot>.pkg`, `.dat`, `.wgt`, `.psh`, `.own`, `<slot>_<name>`)
from `/NAND:/wp2apps` to `/NAND2:/wp2apps`. From then on installs, data and widgets live there (`layout::apps_dir`,
`StubRam::volume`). A file is deleted only after its copy is whole, so a reset in the move costs nothing: the next boot
goes on. The loader (`L.pkg`), shell and settings files stay on `/NAND:`.

An older App Loader would look for the apps on `/NAND:`, so such a firmware carries its own (`res_e = { "L.pkg" = … }`):
the stub puts it in place of an installed one with a lower package version, or of none. That version is 11: 2 came with
the volume, 3 with the hour format, 5 with hiding stock apps, 6 with stub 44's slides (4 was a draft of them), 7 with stub 45's alarms, 8 with ongoing activities, 9 with hiding installed apps, 10 with custom vibration, 11 with a chosen accent drawn as it is (`loader_version` in `scripts/build-fw`); raise it when the firmware needs a newer loader. One with the same or a
higher version, from the store, stays.

Stub 37 was Ember's alone and 38 every other firmware's, without the volume: a loader asks `layout::has_volume(version)`
(37, or 39 and later) before it reads `StubRam::volume`.

`wp2apps volume` tells the state: `none` (no volume in this firmware), `mounted`, `blocked` (res_e's SDFS reaches past
the volume's start at 16 MiB, the stock's or FMC's videos: never touched), `blank` (it would not mount) or `pending` (a
copy failed, the next boot goes on). Flashing the stock or FMC writes the videos over the volume: the apps on it are
gone, and the next Ember or Cinder makes a new, empty one. Findings: docs/recon.md "res_e as a second FAT volume"; e2e:
tests/test_nand2_e2e.py.

## Screens slide (Cinder, Ember)

A screen opened by a tap slides in from the right over the one it leaves, which goes dark; back is the mirror. The
crown's app list comes out of the dark as the face shrinks into it, and the other way round (header field `de`), and so do
the stock's boxes over any screen (`boxes`): messages, calls, the charger. All of it moves on springs with Wear OS's
numbers, as in figOS (stub 55, `wp2_core::fx`): slides stop dead, zooms go a few px past their place and back.
A right drag that starts at the left edge moves the screen with the finger (`gesture: Some(&swipe::GESTURE)`): let go
past a third of the width, or flicked, it slides out at the finger's speed and gets the stock back key, else it slides
back. Every other gesture goes to the stock's callbacks; what those move (quick settings, messages, the face's pages)
goes on from the finger's speed on the same spring once let go (stub 57). Needs `push`, `pop`, `de` (header version 22)
and `post` together
(`fw/wp2-stub/src/fx.rs`). Findings: docs/recon.md "Transitions on the composer"; e2e: tests/test_open_anim_e2e.py,
tests/test_cinder_swipe_e2e.py.

## Charging screen (Ember, Watch Pro 2)

`charge: Some(charge::wp2_charge)` (header version 26, stub 54) puts the screen by
[@krtkygpta](https://github.com/krtkygpta) (from [cmf-flint-firmware](https://github.com/krtkygpta/cmf-flint-firmware),
MIT) in place of the stock's: the time in two rows, the day and the month beside it, the bolt and the percent, and the
charge as an arc of the accent at the rim. A tap or the crown closes it. Name the author in the release notes. Findings:
docs/recon.md "Charging screen"; e2e: tests/test_ember_charge_e2e.py.

## Stock app list

The stub's `applist::app_rows(data, keep)` (a firmware's own `applist_layout`, as Cinder's) puts a row per installed
app at the top of the stock list and hides the stock rows whose index is not in `keep`. A tap starts the app through
the loader (`StubRam.launch` with `LAUNCH_BACK`); when it ends the loader pops back to the list. The 25 stock rows,
1.0.0.73, in order:

0 Exercise, 1 Exercise Records, 2 Heart Rate, 3 Blood Oxygen, 4 Active Score, 5 Activity, 6 Sleep, 7 Stress,
8 Cycles, 9 World clock, 10 Reminder, 11 Phone Call, 12 Music, 13 Camera Remote, 14 Weather, 15 Breathing,
16 Voice Assistant, 17 Stopwatch, 18 Timers, 19 Alarms, 20 Calculator, 21 Calendar, 22 Flashlight, 23 Find My Phone,
24 Settings.

Grid View (Settings > App view, the stock waterfall style) has the same 25 icons in the same order:
`applist::grid_apps(data, keep)` (a firmware's own `applist_grid_layout`) puts an icon per installed app first and
hides the stock icons not in `keep`.

### Hidden apps

Cinder and Ember: the stock apps from stub 43, the installed ones from stub 48 with the App Loader inside it (package
version 9 or later). A long press on a row or icon of the list opens the loader's sheet: "Hide" takes the app off the
list and the grid. "Hidden apps", the last row of the stock Settings, says how many there are and lists them; a tap on
one shows it again, a long press opens its sheet, with "Show" in place of "Hide" (an installed app's widget, page, watch
face and delete are there too). Settings itself cannot be hidden. Only the list changes: the app's widget cards and
pages stay, nothing is deleted, and the double press still starts it.

The state is a u64 in `/NAND:/wp2apps/hide.cfg` (`wp2_core::hidden`): a bit per stock row, from bit 32 on a bit per app slot
(stubs 43 to 47 read and write only the first four bytes). The loader writes it, the stub reads it at every layout of the
list. An update of an app keeps it hidden; when it is deleted, or another app takes its slot, the bit goes (`ble.rs`
`drop_data`, the loader's Delete). There is no new hook: `app_rows` and `grid_apps` leave the hidden ones out, and a firmware
takes the Settings row with `settings_layout: Some(settings::wp2_settings_layout_hidden)`. The loader takes the stock icons
and names (in the watch's language) from the stock list's own scene. FMC and the Watch 3 Pro do not have it. e2e:
tests/test_hidden_apps_e2e.py.

Watch 3 Pro (FMC, stub 21): the List style always shows a row per installed app first, with its package icon and its
name as a title (`word-guess` as "Word Guess"), in the phone's order (`docs/app-order.md`), then the "Apps" row (the
loader's menu), then every stock row but the voice Recorder (stub 71, `applist::FMC_KEEP`). A tap starts the app and
its end comes back to the list as above (a loader with the Watch 3 Pro back pop, `model.view_pop`; an older one leaves
the app's last frame until a right swipe). The rows follow installs, removes and order changes at the next open of the
list. Grid View keeps the single "Apps" icon and drops the Recorder's, so Apps has a place even with all three optional
stock entries shown (`docs/recon.md`, "Watch 3 Pro (1.0.1.77): a row per app"). Up to 128 apps from stub 71
(`docs/abi-1.4.md`, "128 app slots on the Watch 3 Pro"): the list then keeps 8 app rows and moves them to the rows it
scrolls to, so the number of apps costs no LVGL heap.

Release: FMC and Cinder go through `.github/workflows/fmc-release.yml` and `scripts/publish-fmc`. Cinder is the model
`cinder` there, firmware only (it carries the Watch Pro 2 App Loader): one FMC record of kind `custom` (FMC Companion
offers only the newest `patched` record, so FMC users are never offered Cinder), its id in the repository variable
`FMC_LIVE_PATCHED_CINDER`, tags `cinder-stub-vN`, a concurrency group of its own.

## Ember

A copy of Cinder (the same deleted stock apps except Phone Call (both watches) and Exercise and Exercise Records
(Watch Pro 2 only), which stay, app rows, back swipe, slides, page dots) with figOS's look on the stock LVGL,
without figOS's own renderer. Exercise returns without its 19 `.ajs` animation videos (59 MB): `res_e` still carries
only the fonts and the App Loader, `sport_prepartion_view` finds no `/NAND:E/<n>.ajs` and carries on, and `/NAND2:`
keeps its space. Three hooks of header version 19, one each of 20, 21
and 25, two of 24:

- `shade: Some(shade::wp2_shade)`: our quick settings are view 1 in place of the stock control centre. The stock still
  pulls the view down and puts it away. Tiles: brightness (five levels, then automatic), flashlight, do not disturb,
  find my phone, always-on display, settings. A tap on the battery turns power saving on (the stock asks first) or off.
  Taps move as in figOS, through LVGL's own transitions and animations: 100 ms down, 250 ms to the new state, for the
  corners, the colors, the brightness level and the line of text. Only the tile that changes is drawn again.
- `font_open: Some(font::wp2_font_open)` and `fonts = "fw/fonts"` in `firmware.toml`: the stock's text fonts
  (`font18M` to `font48R`, those the stock opens, and `sans32`, messages) in Google Sans, for the stock, the App Loader and apps alike.
  The build takes the stock's files out of the stock image, puts our letters into them (`src/wp2apps/bitfont.py`) and
  ships them as res_e, where Cinder has nothing and the stock its Exercise videos; the hook opens a font there first and
  the stock's file when there is none. Google Sans Flex has the Latin letters, Google Sans (both SIL OFL 1.1) Cyrillic,
  Greek, Hebrew, Thai and what else Flex lacks. The digits of the widgets (`num18M`, `num24M`, `num28M`, `num36L`,
  `num36M`) are ours too, a pixel higher in the line where they need it. Arabic, Devanagari, Chinese, Japanese, Korean
  and the other digits (`num*`, `nm*`: stopwatch, timer) stay the stock's. `scripts/font-bake FIGOS GOOGLESANS` draws `fw/fonts` and the quick settings' own font and icons again.
- `accent: Some(&accent::HOOKS)`: the stock's orange is the user's accent, or the face's color in figOS's soft tones (docs/accent-color.md
  "Ember: the whole system"). The App Loader answers apps in the same tones.
- `ppg: Some(ppg::wp2_ppg)` (Watch Pro 2, Ember and Cinder, stub 62, header 29; the stock's sleep and stress and the fast read stub 63; its background checks stub 64; activity, goals and SpO2 stub 65): Settings > Continuous tracking and its
  sensor recorder (docs/recon-health.md "Beat intervals").
- The same picture hook puts our icons over the stock's (Watch Pro 2, stubs 51 and 60): in the app list and the Grid,
  by "Icon type" in Settings (`icon_menu.rs`, stub 60; one byte in `/NAND:/wp2apps/icons.cfg`, no file = FMC):
  Accent, Hugeicons Stroke Rounded glyphs tinted by the system accent (`fw/icons/mine`;
  `accent::paint_accent` blends each ink step between the accent's disc and stroke, one hue: the disc
  desaturated and dark, the stroke saturated and light);
  FMC (the default), figOS's Material Symbols on dark discs (`fw/icons/apps`, stub 51's set); or Stock, the stock's own
  pictures (the repaint still recolors their accent). In Settings the rows' glyphs are plain white ones, a little
  larger than the stock's, in Accent and FMC; Stock restores them, ours included. Our own rows there have theirs too
  (`settings.rs` `own_icon`). Sources and rules: `fw/icons/README.md`; `scripts/icon-bake` packs them (19 KB a set).
  e2e: tests/test_ember_icons_e2e.py.
- `scroll_bar: Some(&scrollbar::HOOKS)`: figOS's scroll bar at 3 o'clock (`fw/wp2-core/src/scrollbar.rs`) in place of
  the look of the stock's `jx_scroll_bar`, so every list has it: the stock's, the App Loader's and the apps'. It fades in
  and out, and the thumb gets shorter when a list is pulled past its end. The widget itself stays the stock's
  (docs/recon-lvgl.md `jx_scroll_bar`).
- `slot_frame: Some(frame::wp2_slot_frame)`: in the watch face editor ("Function") a slot has figOS's dashes in the
  accent in place of the face's own red frame, a circle or a rectangle as that frame is (`fw/wp2-core/src/dashes.rs`,
  docs/recon.md "Face slots"). A frame of another shape (a half disc) stays the stock's.
- `music: Some(music::wp2_music)`: our player is the music view (`0x90`), opened from the lists or as a page next to the
  face, with the stock's own phone link: title and artist, previous, play or pause, next, two volume buttons and the
  level. The crown turns the volume in the stock popup's steps, and the Quick Gestures (on the Watch 3 Pro the user's
  button too) work as on the stock screen. The volume popup is gone. e2e: tests/test_player_e2e.py.
- `music_widget: Some(&music_widget::WIDGET)`: the same in the music widget on the cards (`0x5C`, 344 x 166): title,
  artist, previous, play or pause, next; a tap past the buttons opens the player. The Watch 3 Pro has no music widget:
  its music card is a view of its own (`0x10A`), which gets the player.
- `activity: Some(activity::wp2_activity)` (Watch Pro 2, header version 25): the first screen of Activity (`0x79`)
  after the Watch 3 Pro's: three rings, calories, exercise and stand, and today's steps; or three arcs, calories,
  exercise and steps, and stand in a segment for each hour of its goal, with their numbers (on the Watch 3 Pro's card
  the segments are the steps). The pages next to it (steps, calories, exercise, stand) stay the stock's. e2e:
  tests/test_activity_e2e.py.
- `ring_widget: Some(activity::wp2_ring_widget)` (header version 25 too): the grey calories, exercise and stand widgets on
  the cards have their icons in the rings' colors. The ones filled with the accent stay as they are.
- "Activity" in the stock Settings (`settings::wp2_settings_layout_activity`) opens our screen with the settings of the
  two above (`activity_menu.rs`): "View", rings or arcs, and "Colors", the Apple Watch's or the accent
  (docs/accent-color.md). It lives in the place of a deleted view, `0x8F`, which is why `gone_view` is
  `icon_menu::wp2_icon_gone_view` here (it dispatches `0x8C` to "Icon type" and the rest to Activity's). One byte
  in `/NAND:/wp2apps/rings.cfg`: bit 0 arcs, bit 1 accent.

On the Watch 3 Pro (`wp3-stub`, stub header 0x12) it is FMC's Watch 3 Pro stub plus the quick settings, the player, the accent, the
scroll bar, the page dots, the slot frame and the text fonts, out of the same sources as on the Watch Pro 2:
`fw/wp2-stub/src/{shade,music,accent,scrollbar,dots,frame,font}.rs` take everything that differs between the watches from the
stub's own `stock.rs`. `[wp3]` in `firmware.toml` takes `drop_views`, `keep_widgets`, `res_e` and `fonts` as `[wp2]` does.
What is different there:

- The same stock apps are deleted, but the Recorder stays: on this watch the app API has no files (docs/abi-1.4.md
  "Watch models"), so no app could take its place; Exercise is deleted here. Left are Heart Rate, Blood Oxygen, Active
  Score, Activity, Sleep, Stress, Recorder, Phone Call, Music, Stopwatch, Timers, Alarms, Find My Phone and Settings, in
  the List and in the Grid, where the installed apps have their icons too (`KEEP` in the stub, `applist::app_rows` and
  `app_grid` in FMC's).
- Messages are in `sans36` at 2 bits a pixel, made of `font36`'s letters.
- No `/NAND2:`: this watch has 31 MB for apps already, and its stock has a `/NAND2:` of its own, the Recorder's. No
  loader in res_e: it is at the end of app.bin.
- Opening and going back are the stock's own animations.

Findings: docs/recon.md "Watch 3 Pro: Ember"; e2e: tests/test_ember_wp3_e2e.py.

Release: as Cinder's, with the model `ember`, the variable `FMC_LIVE_PATCHED_EMBER` and tags `ember-stub-vN`;
a push to main drafts it too. The Watch 3 Pro's is the model `ember-wp3` (`FMC_LIVE_PATCHED_EMBER_WP3`, `ember-wp3-stub-vN`; the App Loader is the wp3 one). Findings: docs/recon.md "Quick
settings"; e2e: tests/test_ember_e2e.py.

## Page dots (Cinder)

While the face and its card pages move, and 2 s after, a dot per page shows at 6 o'clock over them (header version 16,
`post: Some(dots::wp2_post)`), as figOS's `fig_page_indicator`: a dark band along the rim, faint dots, a bright one that
stretches between two pages. `wp2apps firmware` points the view manager's one call of the composer's post at the stub,
which adds a layer. With one page (no cards) there are none. Findings: docs/recon.md "Page dots"; e2e:
tests/test_cinder_dots_e2e.py.
