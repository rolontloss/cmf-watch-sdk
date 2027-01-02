# Host channel 1.4: own channel key K and unsolicited app messages

Stub and loader changes for hosts that cannot bind or poll: a phone app next to Nothing X on the system's shared
BLE link. Proof in the emulator:
`tests/test_chan_key_e2e.py`. Not yet on hardware. Apps see no change; `Api` is unchanged.

## Channel key K

- `K` = the pairing secret's 16 bytes: the 32 hex chars `AT GETSECRET` returns, which the stub reads from NVRAM
  `APP_SECRET` (`docs/recon.md`, "Project 2"). Host: `link.channel_key`, `Session.open_channel`,
  `Channel(channel_key=True)`.
- Frames `0x90A0..0x90A7` (install, `MSG`, `PING`) may be sealed with `K` instead of the stock session key, in the
  same format (`plain ‖ crc32le`, PKCS7, AES-128-CBC, IV `5051…665A`). The stub tries the stock key first, then `K`.
  Replies and `EVENT`s go out under the key of the last frame.
- No bind: no "Paired" popup, the stock session (Nothing X) is untouched, `K` survives reboots.
- App messages to a `K` host need a stock session word that is not zero (a bind since the last factory reset): the
  loader checks `session_word() == host_key`. Any watch paired with Nothing X has one.
- Security: as before. Any BLE client reads the secret; the owner accepted that (`docs/recon.md`, threat model).

## Shared link

Every host on the link sees every notification. A host skips frames and `EVENT`s its key cannot open
(`link.Session.request`, `channel.recv`). Switching between a stock host and a `K` host drops the app messages
queued for the other one (as a new host key always did).

## Writing a host (a phone companion)

What a host next to Nothing X does, in order. Implementations: the Python host (`link.Session.open_channel`,
`Channel(channel_key=True)`) and WireKit in the iPhone app (`KSession`, the separate workout-companion repository), which is iOS only.

1. **Use the link the phone already has.** The watch takes one central, and on the phone it is the system's link
   that Nothing X holds. iOS: `retrieveConnectedPeripherals(withServices: [FFF0])`, else connect.
   Android: `connectGatt` to the bonded watch is expected to add a second GATT client on the same link
   (untested). A second device (a Mac while the phone is connected) does not work: that is another central.
2. **Characteristics.** Commands: write `0000FFF2-0000-1000-8000-00805F9B34FB`, notify
   `0000FFF1-0000-1000-8000-00805F9B34FB`. Shell: write `77D4FF01-2FE2-2334-0D35-9CCD078F529C`, notify
   `77D4FF02-2FE2-2334-0D35-9CCD078F529C`. Subscribe to both notifies.
3. **K.** Write `AT GETSECRET\r\n` to the shell; the reply is `GETSECRET:<32 hex>,OK`, possibly over several
   notifications. K is those 16 bytes. Cache it like a password: it is personal data (AGENTS.md, rule 2) and only
   changes with a factory reset.
4. **Frames.** `F5 ‖ len:u16be ‖ c1:u16be ‖ 00 01 ‖ 00 01 ‖ c2:u16be ‖ body`, `c1 = FFFF`, `len` = body length,
   `body = AES-128-CBC(K, IV, PKCS7(plain ‖ crc32le(plain)))`, IV `50 51 52 53 54 55 56 57 60 61 62 63 64 65 66 5A`.
   Each frame is one ATT write (write with response when over MTU−3). Opcodes and payloads: `docs/abi-1.1.md`,
   "Data channel"; the reply to `c2` is `c2 | 0xA000`.
5. **Reassemble and filter notifications.** Frames span notifications: find `F5`, wait for `11 + len` bytes. Drop
   every frame that does not open with K (bad padding or CRC): those are Nothing X's.
6. **Register with one `PING`** (`0x90A7`, payload `00`). From then on the stub sends the app's messages as `EVENT`
   (`0xB0A6`, plain `seq ‖ slot ‖ data`) without polling, if the loader is from 2026-11-13 or later; with an older
   loader, poll with `PING`.
7. **Detect the firmware.** No reply to a `K` frame: stock firmware or a stub without `K` (anything before the
   `fw-wp2.bin` of 2026-11-13); the user needs the OTA. `INFO` with slot `0xFE` tells stub versions apart
   ("Stub version" below).

The app on the watch side needs nothing new: `send`/`recv` as in `docs/app-guide.md`, section 4.

## Unsolicited app messages

- At boot the stub stores `StubRam.kick` (its `wp2_kick`) and `kick_magic = "KICK"`. The loader calls `kick` on the
  app thread right after the app's `send` queued a message, if the magic is there (an older stub leaves it unset;
  `api` stays 1 because loader 1.3 needs `api == 1`).
- With a `K` host listening, `wp2_kick` sends all queued messages at once (software AES, the stock crypto buffers are
  not used). The stock itself writes the stream from threads other than `wewear_read` (the bind popup's `0x0049`
  reply goes out from the UI thread), and the stream write has its own lock.
- `StubRam.busy` serializes the stub's frame path: `wewear_read` waits for it (`os_sleep(1)`), the kick skips when it
  is taken (`wewear_read` drains after its reply anyway).
- A stock host still polls with `PING`. A `K` host may poll too, but does not have to: 40 messages in a burst
  arrived without a host frame, none lost, `seq` contiguous (emulator).

## App order in the menu (loader of 2026-11-19, no ABI bump)

The phone sets the order of the Apps menu by installing a loader package with a `WP2ORDER` table: no new command,
any stub. Contract: `docs/app-order.md`.

## Install order

New stub (OTA, `docs/ota.md`) and new loader (`wp2apps install target/loader.wp2app`). Each works with the other's
old version: an old loader never calls `kick` (messages wait for the host's next frame), an old stub has no magic.

## Cards (loader of 2026-11-13, no ABI bump)

`FOCUS` with `icon = 0xFFFF` (`lv::FOCUS_CARDS`) gives the stock Exercise list instead of the app list: every
child is a card (`stock::focus_card`) that narrows with its distance from the centre line, 434 px in the centre and
`434 − 2·shift` further out (`lvcmd::card_width`, 370 px one row away, as in the stock list); text fades as before.
The container lays the cards out at a fixed x (`stock::focus_page` sets `PadLeft` 16 and a start-aligned flex) and
the loader centres each one with `TRANSLATE_X = shift`: a width set from `LAYOUT_CHANGED` is not laid out again, so
a flex centre lags one scroll behind. The loader owns the cards' `Width`, `TranslateX` and `TextOpa`. `ABI_MINOR`
stays 3: the stub on the watch refuses packages above its `LOADER_ABI_MINOR` (3), and raising it takes an OTA. An
older loader answers `-22` to this FOCUS, so install the loader before an app that uses it.

## Heart rate (loader of 2026-11-14, no ABI bump)

Live heart rate for an app, as the stock Strength training shows it under the clock. Stock side:
`docs/recon.md`, "Heart rate". Emulator proof: `tests/test_hr_e2e.py` (app `sdk/examples/hr-probe`, a canvas app).
Not yet on hardware, and the emulator has no PPG model: the test writes a synthetic reading into the stock cell.

### Why not a new `Api` field

The stub on the watch refuses packages above its `LOADER_ABI_MINOR` (3), and raising it takes an OTA. Options that
keep `abi_minor` 3:

1. A record on `lv_submit` (taken). The table has the field since 1.2, an older loader answers `-22` to an unknown
   op, as with `FOCUS_CARDS`.
2. Extra values on `screen_on(bool)` or `own_back(bool)`: a `bool` above 1 is undefined in Rust and mixes meanings.
3. A package flag ("uses heart rate") that the loader reads at launch: no off switch while the app runs, and an
   older loader ignores it silently.
4. The host channel (`send`): goes to the phone, not to the loader.

### The call

SDK: `Api::heart_rate(&self, on: bool) -> i32`, event kind `HEART` = 9.

- `on = true`: the loader starts the stock measurement (ux2sys property 2 = 1, as the stock heart view does; the
  stock reading is cleared first) and queues `Event { kind: HEART, x: worn, delta: bpm }` once per 1000 ms
  (`wp2_core::heart::EMIT_MS`) while the app runs in the foreground. `delta` 0 = no reading yet, or off the wrist
  (`x` 0). Queued HEART events coalesce: the app sees the latest.
- `on = false` stops it. Returns 0, or `-22` on an older loader (or `abi_minor < 2`): no heart rate there.
- The loader stops the measurement on exit, crash (`exit(-1)` from the panic handler), force stop, view delete,
  and `PAUSE`; it starts it again on `RESUME`, with the reading cleared. It keeps measuring while the panel is dark
  (AOD included): the readings keep coming, so a workout has heart rate through its rests; the watch stays out of deep
  sleep meanwhile. AOD sends no `PAUSE` since the loader of 2026-11-16: the launcher's AOD enter (`0x100677C0`)
  opens the AOD overlay as stock msgbox `0x113` (`msgbox_cache_popup`, the function the charge popup goes through),
  which sets the popup flags `0x3800FAF4`; the loader of 2026-11-14 paused on any popup flag, so every dark panel
  with AOD on paused the app, stopped the measurement and restarted it on wake (the hardware symptom: `PAUSE` and
  `RESUME` a few times a minute, no reading). Now msgbox `0x113` does not count (`events::popup_covers`), nor does
  a `DEFOCUS` after the view's own early-suspend `0x82`; a call or notification box over AOD still pauses. HEART
  events go from `next_event` straight to the app (`hr::due`), not through the event queue, whose only producer is
  the UI thread. Emulator proof: `tests/test_hr_e2e.py` `test_aod_overlay_no_pause` (the AOD msgbox state written by
  the test: the emulator cannot run AOD) and `test_long_aod` (6 min dark: no pause, one start, HEART every second,
  the HR watchdog count below 5, no return to the face). A stop while
  the app runs queues one HEART with `delta` 0: no reading while it is off. A new launch starts with it off.
- The panel keeps its own auto-sleep: the loader does not take the heart view's 25 s hold (`docs/recon.md`, "Heart
  view: screen"). A reading needs the panel lit for a few seconds; an app that wants one holds the screen itself
  (`screen_on`). The app's request is a wish
  (`fw/wp2-loader/src/hr.rs`); the UI tick does the stock calls, the rule is `wp2_core::heart::Heart::tick`.
- Exactly one start per hold, one stop at its end: the stock counts requests (`docs/recon.md`), so a repeated
  start would keep the sensor on after the app left. The background measurement uses the same count.
- A stock owner already measuring (owner byte `0x3804B30F` non-zero, e.g. a stock workout left running): the loader
  only reads and never starts or stops it.

### Wire format

A batch holding one SENSOR record, `[0x13, 2, 0, 0, sensor, on]` (sensor 1 = heart rate, on 0 or 1;
`wp2_core::lvcmd::sensor`). The loader takes it in `lv::submit` on the app thread, before LVGL: no root is made,
so a canvas app may send it. In a longer batch, and on an older loader, op `0x13` is `Malformed` (`-22`). The SDK
keeps the two records as statics (`cmf_wp2_app::HEART_ON`, `HEART_OFF`): `lv_submit` takes buffers in the app
block only.

### Privacy and battery

Heart-rate values are personal data: apps and tests never log them; the e2e test uses synthetic values. The PPG
LED runs while an app holds the measurement: ask for it only while the value is shown or recorded.

### Screen-off

The measurement keeps the watch out of deep sleep, so with the panel dark the stock "return to watch face" (30 s,
2 min or 30 min, ux2sys `0x9C`) is reached and late-resume would close the app view. The loader of 2026-11-14 holds
that return off while an app runs, as the stock does for its own workout views (`docs/recon.md`, "Return to watch
face"). No ABI change. Since the stop on a dark panel the measurement no longer holds the watch out of deep sleep;
the return stays held anyway.

## GPS (loader of 2026-11-19, no ABI bump)

The watch's own GPS for an app, as the stock outdoor workouts use it. Stock side: `docs/recon.md`, "GPS". Emulator
proof: `tests/test_gps_e2e.py` (app `sdk/examples/gps-probe`, a canvas app) with the emulator's NMEA model and a
synthetic position. Not yet on hardware.

**Loader only.** Same path as heart rate: a SENSOR record and a new record on `lv_submit`, which the table has
since 1.2. `ABI_MINOR` stays 3, the stub does not change (no stub 9, no OTA): install the new loader, then the app.
An older loader answers `-22` (op `0x18` and SENSOR value 2 are unknown there). No package flag: the loader needs
nothing at launch, the app asks at run time and the loader turns it off on every way out.

### The calls

SDK: `Api::gps(&self, on: bool) -> i32`, `Api::gps_fix(&self) -> Option<GpsFix>`, event kind `GPS` = 11.

- `gps(true)`: the loader sets ux2sys `0x63` to **1** (the stock workouts' mode) from its UI tick and queues
  `Event { kind: GPS, x: fix quality, y: satellites }` once per 1000 ms (`wp2_core::gps::EMIT_MS`) while the app runs
  in the foreground, the panel dark included (handed out from `next_event`, as HEART). `x` 0 = no fix yet.
- `gps_fix()`: the latest fix, read from the stock parser's block when called:

  | Field | Unit | Source |
  |---|---|---|
  | `lat_e7`, `lon_e7` | 1e-7 degrees, rounded | GGA, f64 in the stock |
  | `alt_dm` | decimetres above mean sea level | GGA altitude (f32 m) |
  | `ms` | the loader's `millis` at the read | loader |
  | `fix` | GGA fix quality: 0 none, 1 GPS, 2 DGPS | GGA |
  | `sats` | satellites in use | GGA |
  | `ttff_s` | seconds from the start to the first fix, 0 before it | stock |

  **No speed, course or accuracy**: the stock parses only GGA (and GSV SNRs); RMC is dropped, HDOP is read and not
  kept. An app derives speed and course from successive fixes (`gps-probe` does speed). `None` while the app has not
  asked for the GPS, and on an older loader.
- `gps(false)` turns it off and queues one GPS event with `x` 0. Returns 0, or `-22` on an older loader.
- The loader turns the GPS off (mode 0) on exit, crash, force stop, view delete and `PAUSE`, and on again on
  `RESUME`. A new launch starts with it off. One start per hold, one stop at its end (`wp2_core::gps::Hold`, the
  heart rate's rule).
- **A GPS the stock already runs is only read.** The stock keeps no request count for the GPS: one mode, and any
  `0` powers the receiver down (`docs/recon.md`, "GPS", Ownership). If the mode in force (`0x380443F5`) is non-zero
  when the app asks, the loader never writes `0x63` for that hold, so an app cannot cut a stock workout's GPS. In
  the other direction a stock workout cannot start while the app is in the foreground; on `PAUSE` the loader has
  already turned its own GPS off.

### Wire format

- SENSOR record `[0x13, 2, 0, 0, 2, on]` (sensor 2 = GPS; `cmf_wp2_app::GPS_ON`, `GPS_OFF`).
- GPS_FIX record `[0x18, 20, 0, 0, <20 bytes>]`, alone in a batch, in the app block (a `static mut`): the loader
  overwrites the 20 payload bytes with `lat_e7 i32, lon_e7 i32, alt_dm i32, ms u32, fix u8, sats u8, ttff_s u16`
  (LE) and returns 0, or `-1` while the app holds no GPS. The stock block is cleared and refilled at every GGA on
  `gps_service`; the loader copies it until two copies agree (`fw/wp2-loader/src/gps.rs`).

### Privacy and battery

- Positions are personal data: apps and tests never log or send them unasked; the loader never logs them; the e2e
  test uses a synthetic position. `gps-probe` shows them rounded to 0.001° (about 100 m).
- **The stock stores a track point every ~5 s while the GPS has a fix, workout or not** (`record_gps_data`, the
  stock GPS store that `sport_gps_data_sync` hands to the phone). An app's GPS session leaves points there, as a
  stock workout's does. Whether Nothing X shows or uploads points outside a workout is not known: the real-watch
  check below looks for it.
- The receiver is powered while an app holds it: ask only while the position is shown or recorded. The draw was not
  measured; the plan below measures it.

### First real-watch check (plan, not run)

The owner decides when, and runs it. Order: install the loader of 2026-11-19 and `gps-probe` (phone or
`wp2apps install`), nothing else changes on the watch.

1. **Baseline, no app.** Outdoors, open sky. Stock Outdoor run: note the seconds from opening the sport list until
   the GO screen shows a GPS fix. End the workout. Charge to 100 %.
2. **Time to first fix.** Leave the watch indoors ≥ 2 h (cold-ish start), go outdoors, open `gps-probe`, wait for
   `FIX n SAT TTFF s`; note `s` (`ttff_s`). Repeat warm (exit,
   reopen within 1 min) and after 30 min off. Do it once with the phone linked (aiding over BLE,
   `auxiliary_gps_request`) and once with Bluetooth off on the phone.
3. **Fix rate and quality.** Walk 10 min: the event rate (one per second expected), satellites, that the rounded
   position follows the walk, that the speed reads walking pace (4–6 km/h). Coordinates stay on the watch: report
   counts and rates, not positions.
4. **Battery per hour.** From 100 %, `gps-probe` open outdoors with a fix, panel on its own timeout, for 60 min;
   note the percent drop (`wp2apps info` or the watch) and compare with 60 min of the stock Outdoor run (step 1 day,
   same conditions) and with 60 min idle. Expect the app ≈ the stock workout minus its heart rate.
5. **Turned off afterwards.** Exit `gps-probe` with the button, then 30 min idle
   and compare the drop with idle (a receiver left on shows as several percent). Optional read-only check: `AT
   GETGPSSNR` after exit should report 0 satellites.
6. **Stock still gets GPS.** Right after the app's exit: stock Outdoor run, check the GO screen gets a fix and the
   workout records a track (Nothing X after sync). Also the other order: start the stock Outdoor run, go back to the
   face with the workout running, open `gps-probe` (it reads the workout's fix), exit it, and check the workout's track
   has no gap after that moment.
7. **The stock track store.** After step 3, sync with Nothing X and look for a stray track or points at the time of
   the app session outside any workout. If they show up, the API needs a note (or a different mode) before apps use
   it.

Abort criteria: the watch reboots, the GPS stays on after exit (step 5), or the stock workout loses its fix (step 6).

## Pager (loader of 2026-11-14, no ABI bump)

A vertical pager of full-screen pages, the stock `lv_tileview` (entries: `docs/recon-lvgl.md`, `lv_tileview`).
SDK: `stock::pager` (`docs/app-guide.md`, "Pages"). Emulator proof: `tests/test_pager_e2e.py` (ui-gallery's
"Pages"), frames `runs/pager/`.

- `CREATE` class **8 Pager**: `lv_tileview_create(parent)`. Children: class **9 Page** only, and a page only in a
  pager. A page is `lv_tileview_add_tile(pager, 0, row, LV_DIR_TOP | LV_DIR_BOTTOM)` with `row` = the pager's child
  count, so pages stack in creation order. `DEL` of a page is `BadClass` (the rows after it would leave a gap); it
  goes with its pager.
- `VALUE` on a pager: `lv_obj_set_tile_id(pager, 0, v, anim)` (`v` 0..=192, past the last page: the last).
- At `CREATE` the loader registers the crown filter (`0x2D`) on the pager, which makes it the knob object, and its
  own `VALUE_CHANGED` callback. `KNOB(pager)` takes the crown back. A crown event scrolls the current page by its
  step (`lv_obj_scroll_to_y`, no animation) while it has room in that direction (`lv_obj_get_scroll_bottom`,
  `lv_obj_get_scroll_y`); at the end it glides to the next or previous page. A drag does the same through LVGL's
  scroll chain (the tile is scrollable, the tileview snaps with `SCROLL_ONE`).
- Event: when the tileview settles (`VALUE_CHANGED`, sent by its own `SCROLL_END` handler) the app gets
  `Event { kind: LV, x: pager, y: 28, delta: index of lv_tileview_get_tile_act }`, coalesced, with no `EVENTS`
  needed. `EVENTS` `VALUE_CHANGED` on a pager adds nothing.
- The tileview scrolls vertically only, so the back swipe (`0x71`, a right swipe) reaches the loader as before.
- `ABI_MINOR` stays 3 (an OTA would be needed otherwise). An older loader answers `-22` to class 8 and 9: install the
  loader first. The golden fixture is unchanged; `lvcmd::tests::pager_holds_pages` pins the rules.

## Horizontal pager (loader of 2026-11-16, no ABI bump)

The stock workout screen (`sport1_view` `0x64`, built in `0x10079148`) is an `lv_tileview` with three tiles side by
side, `add_tile(tv, 0..2, 0, dir)` with dir 2, 3, 1. SDK: `stock::hpager` (`docs/app-guide.md`, "Horizontal
pager"). Emulator proof: `tests/test_pager_e2e.py` `test_hpager` (ui-gallery `!hpager`).

- `CREATE` class **10 PagerH**: `lv_tileview_create(parent)` and the loader's `VALUE_CHANGED` callback, no crown
  filter (the crown stays with the app: CROWN events as on the root). Its children are class 9 pages only; a page in
  a PagerH is `lv_tileview_add_tile(pager, col, 0, dir)` with `col` = the child count and the stock directions:
  the first `LV_DIR_RIGHT`, the newest `LV_DIR_LEFT`, the one before it gains `LV_DIR_RIGHT` (byte `tile + 0x2C`,
  set by the tile constructor `0x10138078`; the constructor sets the tileview's scroll direction from tile (0, 0)
  only), so three pages get 2, 3, 1 as in the stock (`lvcmd::hpage_dirs`).
- `VALUE`: `lv_obj_set_tile_id(pager, v, 0, anim)`. The page event as for the vertical pager.
- Back swipe: while any PagerH lives the loader marks key `0x71` (the right swipe) handled and queues no `BUTTON`,
  as the stock launcher skips back for the sport views 100..105 (`docs/recon.md`). The crown press stays `BUTTON`
  and keeps the escape. On the first page the right swipe does nothing.
- An older loader answers `-22` to class 10. `lvcmd::tests::hpager` pins the rules.

## Music (loader of 2026-11-16, no ABI bump)

The phone's music, as the stock music view and workout screen control it (ux2sys, getter `0x100E082C(prop, out)`,
setter `0x100E07B8`): `0x31` phone link (u32), `0x4C` media available (u32), `0x4D` playing (u32), `0x4E` command
(set, u32: 1 play, 2 pause, 3 previous, 4 next; the stock sends it only when `0x31` and `0x4C` are non-zero),
`0x4F` title `[0..0x40]` and artist `[0x41..0x81]` (NUL-terminated). Watch 3 Pro 1.0.1.77: `0x34`, `0x53`, `0x54`, `0x55`, `0x56`,
same sizes and the same command values. Reading the volume (`0x50`) is not offered; volume up and down are (MEDIA_KEY 5, 6).

- **MEDIA_KEY** record, alone in a batch: `[0x16, 1, 0, 0, cmd]`, cmd 1..=4, and since the loader after 2026-11-19 5 volume up
  and 6 volume down (the volume popup's own commands, one phone volume step each). The UI tick checks the link and
  media and sets `0x4E`; the app thread waits for it as for an LVGL batch (with the panel dark it returns once it is
  lit). `0`, `-19` without a phone link or media, `-22` for another cmd and on an older loader (the loaders of
  2026-11-16 to 2026-11-19: `-22` for 5 and 6).
- **MEDIA_BIND** record, alone in a batch: `[0x17, 5, 0, 0, on, title u16, artist u16]`. `on = 1`: from the next UI
  tick, once a second while the app runs in the foreground, the loader reads `0x4D`, `0x31`/`0x4C` and `0x4F`; it
  queues `Event { kind: MEDIA (10), x: playing, y: available }` once at the bind and on every change, and writes
  title and artist into the two labels when the text changed (handle 0 = not shown; a label deleted since is
  skipped). `on = 0` stops it; exit and force stop do too. `-22` for a handle that is not a live label, before
  the app's first LVGL batch, and on an older loader.
- Wire format and the label text cut: `lvcmd::media_key`, `media_bind`, `media_info` and their tests. SDK:
  `Api::media_key`, `Api::media_bind`, `Api::media_unbind`, `MEDIA`, `MEDIA_PLAY`…`MEDIA_NEXT`.
- Emulator: no phone media there, so `test_hpager` checks the bind (one `MEDIA`, 0/0) and `-19`; the label writes
  and a real command need the phone (not proven).

## Music tile (loader of 2026-11-16, no ABI bump)

The stock workout screen's music page (`sport1_view`, id `0x64`, its third tile) as one object: `CREATE` with class
**`Music` (11)**. The loader builds it with the stock tile's own calls, images and fonts (`fw/wp2-loader/src/music.rs`,
`docs/recon.md` "Music tile"), so it is the stock tile pixel for pixel (`tests/test_music_e2e.py`). The page dots
under it belong to the stock screen, not to the tile.

- `CREATE h Music parent`: a 466 × 466 container in `parent` (any object but a pager; a page of `stock::hpager` in
  practice) with "No music" or the track title (sans32) and artist (grey), previous / play-pause / next and volume.
  One at a time (`-22` for a second). `-5` when the scene or its images do not load. `DEL` (of it or an ancestor)
  and exit free its images, text and fonts.
- The loader refreshes it once a second while the app runs in the foreground, as the stock paint (`0x101AF03C`):
  with phone media title and artist, else "No music"; the play button grey without media, else pause while
  playing and play while paused.
- Taps: previous / play-pause / next send `0x4E` (3, 1 or 2, 4) when the phone link and media are up; play-pause
  shows the other icon at once. Every tap also reaches the app: `Event { kind: LV, x: h, y: CLICKED (7), delta }`,
  delta 0 play-pause, 1 previous, 2 next, 3 volume. With phone media volume also opens the stock volume popup
  (`0x100786DC`) over the app (on its root, so a pager does not scroll under it): the volume pill, a slider with the
  phone's volume (`0x50`, refreshed once a second), + and − send `0x4E` 5 / 6, six crown steps one way send one
  (with a buzz while the volume can move), a right swipe closes it. While it is open the right swipe is no BUTTON
  and the crown goes to it; the app gets no event from it. The stock "connect the phone" popup is left out.
- `VALUE h v`: v 1 shows pause, 0 play, until the phone's state next changes. Other values `-22`.
- MEDIA events need `MEDIA_BIND` as before (it can bind no labels: handles 0).
- SDK: `stock::music(&mut b, parent) -> Music { obj }`, `Music::event` (the button), `Music::playing(b, on)`,
  `MUSIC_PLAY`…`MUSIC_VOLUME`. An older loader answers `-22` (class 11 is `BadValue`).
- Emulator: `tests/test_music_e2e.py` compares the stock tile and ui-gallery's `!music` above the page dots, without
  phone media and with a synthetic track (the four ux2sys getters pointed at RAM stubs): 0 pixels differ. The
  volume popup over the whole screen: 0 pixels differ (volume 8 of 16 from a stub getter; the slider's alpha images
  stop the emulator, stock and loader alike, so the test draws them opaque), and +, −, the crown and the closing
  swipe are checked with a recorder on the `0x4E` setter. Real phone media and the keys reaching the phone are not
  proven.

## Escape with own_back (loader of 2026-11-16, no ABI bump)

ABI 1.3 stopped an app that owns back when a `BUTTON` stayed unread for 1000 ms. A live app that is busy longer (a
view rebuild after the first swipe, a 4 KB save) was closed by the next swipe. Now (`events::escape_due`):
an app that owns back is stopped only when it has neither read the `BUTTON` nor called `next_event` for
**5000 ms** (`HANG_MS`); other apps keep the 1000 ms. The escape is armed only when the `BUTTON` was queued (a full
queue drops it; before, that armed a timer for an event the app never got).

## Stub version (stub 2, no ABI bump)

The watch reports `1.0.0.73` (`AT GETVERSION`, `0x8006`) whatever `app.bin` it runs, and the OTA `version_code`
can't be read back. So the stub answers its own release:

- Request: `INFO` (`0x90A0`) with slot `STUB_SLOT` = `0xFE`, under the stock session or `K` like every stub frame.
- Reply (`0xB0A0`): `status` (0) ‖ `STUB_VERSION` (u32 LE) ‖ `LOADER_ABI_MINOR` (u8), 6 bytes. `STUB_VERSION` lives
  in `fw/wp2-core/src/layout.rs`; bump it with every stub change that goes out by OTA. It is not the stub header's
  `version` (the header format, which `wp2apps firmware` requires to be 1..5; 2 adds the guard's hooks, 3 the
  procedural widget, image and data source hooks, 4 the wake hook, 5 the Grid View layout).
- An older stub parses `0xFE` as a bad slot and answers `BadRequest` (1): version 1. Stock firmware has no stub and
  doesn't answer at all. One request tells the three apart: no reply, `01`, `00 …`.
- Host: `install.stub` (`wp2apps list` prints it as `stub`).
- Stub 6: `BEGIN` into the loader slot or an app page's slot is no longer `BUSY` while the page is only behind the
  face; the page reloads on its next FOCUS (`docs/app-guide.md`, install notes). Same frames, same statuses.
- Stub 7: `DELETE` of an app page's slot is no longer `BUSY` while the page is only behind the face; the stub drops
  the app's page and widgets from the cards (the stock lays the face out again, which stops the app), then unlinks.
  Every `DELETE` now takes the slot's widgets and page off the cards. `DELETE` of the loader slot stays `BUSY` while
  it is held. Same frames, same statuses (`docs/app-guide.md`, install notes).
- Stub 8: 16 app slots (next section) and `PUSH` (`0x90A8`): the phone sets an app's widget record or start blob
  while it does not run (`docs/widget-push.md`).
- Stub 10 (with the first loader released after `loader-2026-11-22-884e9a6`, no ABI bump): widget templates. v2 `.wgt` records (`text`, `columns`), `PUSH` kind
  `00` takes them (up to 128 B), the card draws `columns` with icons from the package's widget icon trailer, and `END`
  accepts a package with that trailer (`docs/widget-push.md`, `docs/app-icons.md`). The loader's op `0x14` takes
  records up to 128 B and answers `-22` for a v2 record whose template the running stub does not draw
  (`wp2_core::widget::first_stub`: `00`, `01` → stub 10) or that is malformed; `Api::widget_columns` /
  `Api::widget_v2`; the loaders up to `loader-2026-11-22-884e9a6` answer `-22` to every v2 record. Hosts strip the
  trailer for a stub before 10. An icon index below 16 that the package lacks leaves that column without an icon and
  does not cost the card (so a package stored stripped keeps its card over the OTA); 16..254 is malformed. Stub 10 is
  `0x3D38` bytes.
- Stub 11 (no ABI bump; the Watch Pro 2 and Watch 3 Pro stubs share `wp2_core::layout`): `LOADER_SIZE` is 128 KiB (was 64 KiB). The limit was a budget left from the first memory
  map's fixed reserve; the stub allocates exactly the image from `ResFbHeap` (`heap::alloc` checks the free list
  first, so a loader that does not fit is `E_NOMEM`, not a reboot), and only while the loader's view is open. A
  stub up to 10 refuses a bigger loader (`BEGIN` `BadRequest` past `64 + 2 × 64 KiB`, else `END` `Invalid`) and keeps
  the installed one. Hosts read the stub version first and install a loader over 64 KiB only on stub 11 or later
  (`install.install`). Order: the OTA (stub 11), then the loader.
- Stub 12 (no ABI bump): the Watch 3 Pro's faces run on the Watch Pro 2 (`docs/recon.md`, "Watch 3 Pro faces").
  Procedural face widget types 4..7 are drawn and an unknown one is skipped instead of taking the face down
  (`wfproc.rs`), image format 28 (ETC2) is decoded to cf 5 while the face loads (`wfimg.rs`), and data source `0x99`
  (the face's colour theme) is answered (`wfsrc.rs`). Stub header version 3 adds the hooks (fields 14..18). Order:
  the OTA (stub 12), then the loader; a loader is not needed for the faces.
- Stub 13 (no ABI bump): a type 5 face widget (Briqbot) can play its first clip again from frame 0 on every screen
  wake, out of AOD or a raise with AOD off; taps still step through the clips. Opt-in per face: byte +0x14 of the
  widget's `0x5C` payload = 1 (`wp2_core::wfproc::REPLAY_ON_WAKE`); 0, as in the stock Briqbot, keeps stub 12's
  behaviour (the clip holds its last frame). Stub header version 4 adds field 19, the
  hook on `bl 0x100C286C` at `0x1005E1B0` in the launcher's late-resume (`docs/recon.md`, "Screen wake"): it calls
  the stock and counts `StubRam::wakes`; the widget compares the count on its next 33 ms tick (`wfproc.rs`).
  The loader and the SDK do not read the field. Order: the OTA only.
- Stub 14 (no ABI bump): Grid View (Settings > App view, the stock "waterfall" style) shows the Custom Apps icon
  first; a tap opens the loader. Stub header version 5 adds field 20, the layout of the waterfall descriptor
  (slot `0x101EB190`, stock `0x1005F181`, `docs/recon.md`, "Grid View"). Order: the OTA only.
- Stub 16 (no ABI bump): a firmware can delete stock apps (Cinder). Stub header version 7 adds fields 22 and 23,
  `cards_read` (replaces `bl 0x100E096C` at `0x1009B7F8`, CardList's read of the card list) and `gone_view` (the
  proc `wp2apps firmware` gives the views in `drop_views`); both are 0 in FMC (`docs/recon.md`, "Cinder: deleted
  stock apps"). Order: the OTA only.
- Stub 17 (no ABI bump): Cinder's interactive back swipe. Stub header version 8 adds field 24, `gesture`: the address
  of a table of three callbacks (`scroll_begin`, `scroll`, `scroll_end`) that `wp2apps firmware` puts in the literal
  `0x10189144` in place of the stock table `0x101FD85C`; 0 in FMC (`docs/recon.md`, "Cinder: interactive back
  swipe"). `StubRam` grows by `swipe_*` (offsets 0xBF4..0xC03). Order: the OTA only.
- Stub 18 (no ABI bump, header unchanged): Cinder's back swipe shows the previous screen underneath, sliding in from
  a quarter of the width, and the dragged view is cut to its circle (`wp2_core::underlay`, `docs/recon.md`, "Back
  swipe: the previous screen underneath"). `StubRam` grows by `swipe_under` (offset 0xC04, 6 bytes). Order: the OTA
  only.
- Stub 19 (no ABI bump): new screens slide in (`docs/recon.md`, "Open animation"). Stub header version 9 adds field
  25, `push`: `wp2apps firmware` points the view stack's `bl 0x101891F8` at `0x101893EC` to it; 0 in FMC (the stock
  jump stays). `StubRam` grows by `open_timer`, `open_at`, `open_state` (0xC14), `open_ready` (0xC15), `open_new`,
  `open_under`, `opens` (0xC20) and `open_ms` (0xC24, e2e: the slide's length instead of 200 ms; the loader's open
  reads it too). The loader writes `open_ready = 1` once its view has its first screen up (stub version ≥ 19 only);
  apps see nothing of it. The loader's own open (an app from the Custom Apps menu) needs no stub. Order: the OTA, then
  the loader (an older loader leaves `open_ready` unset: the stub waits its 700 ms for view 240).
- Stub 21 (no ABI bump): the Watch 3 Pro's stock app list has a row per installed app (`docs/recon.md`, "Watch 3 Pro
  (1.0.1.77): a row per app"). The Watch Pro 2 stub is unchanged.
- Stub 26 (no ABI bump): the slot count is the model's: 24 on the Watch 3 Pro, still 16 on the Watch Pro 2 ("24 app
  slots on the Watch 3 Pro" below).
- Stub 27 (no ABI bump): an app as the watch face. Stub header version 13 adds `face_presenter` after
  `settings_layout`: `wp2apps firmware` puts it in the clock view's record (id 16) in place of the stock presenter
  `0x1006E3F5`. At the view's PRELOAD it reads `/NAND:/wp2apps/face` (one byte, the slot; `layout::FACE_PATH`): with
  that package there and the loader loading, the loader runs in view 16 as in a page (`StubRam::face_app`,
  `cards::page_or_face`), else every message goes to the stock presenter. A BLE `DELETE` of the face app removes the
  file. The stub's `aod` hook (`view.rs wp2_aod`) keeps the panel lit over the face app when the AOD setting is on;
  the loader sends the app `AOD` (delta 1 at screen-off, 0 at wake). The stock stops the UI timer some ms after
  screen-off, so in AOD every `present` and LVGL batch posts the loader's view a message that draws it (`display.rs`
  `wake_ui`). Emulator: `tests/test_face_app_e2e.py`.
- Stub 28 (no ABI bump): alarms for apps ("Alarms" below). No new patch site and no header change: `StubRam.alarm` is
  the stub's function, 0 on the Watch 3 Pro. Order: the OTA, then the loader; each works with the other's old version
  (`alarm` answers `-95`).
- Stub 29 (no ABI bump): 24 slots on the Watch Pro 2 as well ("24 app slots on the Watch Pro 2" below).
- Stub 30 (no ABI bump): built-in emoji (`docs/emoji.md`). Stub header version 14 adds `emoji_rom`. Order:
  the OTA only.
- The release after stub 32 (no ABI bump): emoji packs are gone. `0xFD` answers `BadRequest`, a pack left on the watch is
  deleted at boot, and the loader's `emoji_read` reads the stock font only. Order: any.
- Stub 31 (no ABI bump): an alert when the phone disconnects (a double buzz and a "Bluetooth" notification, not under
  do-not-disturb), off until the `disconn-alert` example turns it on with its file `d_on`. Stub header version 15 adds
  the three hooks of the stock's disconnect paths (`fw/wp2-stub/src/ble.rs`). Order: the OTA only.
- Stub 32 (no ABI bump): widget cards and app pages on the Watch 3 Pro
  (`docs/recon.md`, "Watch 3 Pro (1.0.1.77): widget cards and app pages"). The WP3 stub header is version 4 and
  carries the app widget's `wgt_reg` entry (id `0x18`, the Watch Pro 2's is `0x40`); its page views are
  `0x151 + slot`. PUSH answers on that model as on the Watch Pro 2 (it answered NoApp, 7, for every slot before), for
  slots `0..23`; `StubRam` grows by `widget_generation`. The loader's long-press sheet offers "Add
  widget" / "Add page" on a Watch 3 Pro only with stub 32 or later (`layout::STUB_WP3_CARDS`).
- Stub 35 (no ABI bump, no header change): a face app and an app page side by side. The page's `PRELOAD` no longer
  takes the loader from the face app (the face stayed black); of the two, the view that gets the focus loads it
  (`wp2_core::cards::turn`). The Watch 3 Pro stub is unchanged. Order: the OTA only.
- Stub 36 (no ABI bump): notifications (an archive and a vibration per app, "Notifications" below) and actions of the
  double press ("Double press" below). Stub header version 18 adds `popup` and `buzz`, the `bl` sites `0x100D7496` and
  `0x100E595A`. `StubRam` grows by `note_seen`, `note_slot` and `shortcut`. The Watch 3 Pro stub is unchanged. Order:
  the OTA, then the loader; each works with the other's old version.
- Stub 38 (no ABI bump, no header change; 37 is Ember's): `BEGIN` into the loader slot, or the slot of the running app,
  is no longer `BUSY` while the loader runs a watch face app or an app page in view. The stock's upgrade screen covers
  it with the percent until `END`, a failed write or 15 s without a frame from the host; its close restarts the view
  from the new files (`fw/wp2-stub/src/update.rs`). The Apps menu and an app opened from it stay `BUSY`, and so does
  `DELETE`. `StubRam` grows by `update_at`. Same frames, same statuses: hosts change nothing. The Watch 3 Pro stub is
  unchanged. Order: the OTA only.
- Stub 43 (no ABI bump, no header change): hiding stock apps in Cinder and Ember (`docs/firmwares.md`, "Hidden stock
  apps"). `StubRam.launch` gets two more meanings: `0x20 + i` with both high bits is a long press on stock app `i`,
  `0x3D` is the "Hidden apps" row of Settings. An older loader shows its menu for both; both firmwares carry package
  version 5, which knows them.
- Stub 44 (no ABI bump): Cinder's and Ember's screens slide on the composer (`docs/recon.md`, "Transitions on the
  composer"). Stub header version 22 adds `pop`: `wp2apps firmware` points the jump's `bl`s in the view stack's pop
  (`0x1018981E`) and reset (`0x101895DC`) at it; 0 in FMC. `StubRam` grows by `fx` (0xD58) and three `swipe_*` fields. The
  loader (package version 6) hands a back drag of its view to the stub through `fx.api` when the stub is 44 or later and
  set it. Order: any; with an older loader or stub the drag is the loader's own as before.
- Stub 46 (no ABI bump, no header change): ongoing activities, the chip on the watch face ("Ongoing activity" below).
  `StubRam.ongoing` is its function for the loader (package version 8), 0 on the Watch 3 Pro.
- Stub 66 (no ABI bump): on the Watch 3 Pro, stub header version 6 adds the crown
  hook: a crown click back the other way right after a finger scroll is no longer lost (`docs/recon.md`, "Crown
  reversal after a finger scroll"). Nothing for the loader to gate; the number tells the stubs apart. The Watch Pro 2
  stub is unchanged.
- Stub 68 (no ABI bump): face and accent together on the Watch 3 Pro (`docs/accent-color.md`, "Face and accent
  together"). Stub header version 8 adds field 25, the face editor's color hook (FMC's stub only). `StubRam` and
  `Wp3Ram` are unchanged. Ops 1 to 4 keep their records; op 2 and op 4 also set the face's color on a Watch 3 Pro, on
  any stub. The Watch Pro 2 stub is unchanged.
- Stub 72 (no ABI bump, no header change): the `code` widget record on both
  watches (a card in the app's two colors with a square code and four lines, `docs/widget-push.md`). The loader takes
  a `code` record only on stub 72 or later (`widget::first_stub`), `-22` before.

## 16 app slots (stub 8, loader of 2026-11-19, no ABI bump)

- **Which stub takes which slots.** `INFO` (`0x90A0`), `BEGIN` (`0x90A1`), `DELETE` (`0x90A4`) and `MSG` (`0x90A5`)
  accept app slots `0..15` from **stub 8** on. Stub 7 and older take `0..7` and answer `BadRequest` (1) for
  `8..15`. The host reads the stub version first (`INFO` slot `0xFE`, section above): `>= 8` → 16 slots, else 8.
  Listing = `INFO` for `0..count-1` and `0xFF`; a new app goes to the slot of the same name, else the first free one
  below `count` (`install.slots`, `install.install`). Slot numbers stay bytes; `0xFE`/`0xFF` keep their meaning.
- **Files.** `/NAND:/wp2apps/<d>.pkg|.dat|.new|.wgt|.tmp` with `<d>` the slot as one hex digit, upper case:
  `0`..`9`, `A`..`F`. Slots `0..7` keep the names of older stubs, so nothing moves on the OTA.
- **Pages.** View `0xF8 + slot`: `0xF8..0xFF` for slots 0..7 as before, `0x100..0x107` for slots 8..15 (the stock
  view ids end at 237; `wp2apps firmware` adds 17 table entries). Stub 8 with `PUSH` is `0x2F31` bytes
  and stub + table exactly `0x4000`: the stub's flash region went from `0x3000` to `0x5000` and `STUB_MAX` from
  `0x4000` to `0x6000` so the next change has room. Both are budgets of our own (the NOR app partition has ≈ 964 KiB
  free after `app.bin`, `docs/recon.md`) Stub 12 with the Watch 3 Pro faces is `0x59E8` bytes: the region went to
  `0x6000` and `STUB_MAX` to `0x7000`. Stub 14 with Grid View is `0x5CE2` bytes (Cinder's `0x6212`, over the region):
  the region went to `0x8000` and `STUB_MAX` to `0x9000`. Stub 25 with the double press and the Settings row is
  `0x81BD` bytes for Cinder (over the region, the FMC one `0x6AA4`): the region went to `0xA000` and `STUB_MAX` to
  `0xB000`. Stub 33 with Cinder's page dots is `0x9F1F` bytes (225 short of the region, and CI's compiler differs):
  the region went to `0xC000` and `STUB_MAX` to `0xD000`.
  The phone's `0x906D` view card carries the id as `u16` LE: `02 00 07 01` is slot 15's page.
- **Widgets.** `0x40` with `param_id = slot + 1`, so `1..16`.
- **Loader.** Reads the stub's release from `StubRam.stub_version` behind `version_magic = "WPSV"` (stub 8 sets both
  at boot; older stubs leave the bytes unset) and lists slots `0..15` on stub 8, `0..7` on stub 7 and older. A loader
  from before 2026-11-19 lists `0..7` on any stub: install the new loader with the OTA, or apps in `8..15` stay
  out of the menu (they still answer `INFO` and can be removed).
- **NAND space.** A package is at most `64 + 2 × 128 KiB` (`BEGIN` limit), in practice image + relocations ≈ the
  image: 16 × 128 KiB = 2 MiB, plus per slot `.dat` 4 KiB (+ `.new` 4 KiB during a save) and a 64 B `.wgt`, each
  at least one 2 KiB cluster, plus the loader (up to 128 KiB) and one `.tmp` during an install: ≈ 2.4 MiB with full-size
  apps, ≈ 4.4 MiB in the theoretical worst case. The emulator's `/NAND:` (Zephyr `statvfs` through the mount API
  `+0x44`, `tests/test_slots24_e2e.py`) is a 9.75 MiB FAT, 2 KiB clusters: 9.69 MiB free with the loader, 9.19 MiB
  after 15 × 33 KiB + 2 KiB apps. That is the emulator's NAND fixture; the real watch was not measured (read-only
  AT has no free-space query known to us), so check `statvfs` there before relying on it.
- **RES heap.** The menu with 15 icons (27.7 KiB each) open: 4.6 MiB of `ResFbHeap` free, lowest ever 1.5 MiB
  (emulator). An icon that does not fit falls back to the letter (`heap::alloc` checks first).
- **Order of updates.** OTA first (stub 8), then the loader; until the OTA the phone sees 8 slots and installs only
  there. Downgrading the stub leaves `8.pkg`..`F.pkg` on NAND unseen: remove them before.

## 24 app slots on the Watch 3 Pro (stub 26, no ABI bump)

- **Which stub takes which slots.** From stub 26 the count is the model's (`Model::app_slots`, `wp2-core` model.rs):
  the Watch 3 Pro stub accepts app slots `0..23` in `INFO`, `BEGIN`, `DELETE` and `MSG`; the Watch Pro 2 stub stays at
  `0..15` and answers `BadRequest` (1) for `16..23`. The host reads the stub version and the model byte (`INFO` slot
  `0xFE`; the Watch 3 Pro stub sends model 2): stub `>= 26` on model 2 → 24 slots, else the 16/8 rule above
  (`install.slots`). Stub 21 on a Watch 3 Pro is 16. Slot numbers stay bytes; `0xFD`, `0xFE`, `0xFF` (the old emoji pack, stub,
  loader) keep their meaning and no code treats `16..23` as special.
- **Files.** One character per slot, `layout::slot_name`: `0`..`9`, `A`..`F` for `0..15` as before, then `G H I J K
  N O P` for `16..23` (`L` is the loader, `M` the old emoji pack, `S` figOS's shell). Slots `0..15` keep their names, so nothing moves on the
  OTA.
- **No pages, no widgets, no `PUSH` on the Watch 3 Pro** (milestone M3), so the 8 new slots add no view ids, no
  `wgt_reg` params and no `StubRam` bytes: `push_at` stays 16 entries (the Watch Pro 2's), and `StubRam` keeps its
  layout and size.
- **Loader.** The Watch 3 Pro loader has 24 menu rows (`menu::ROWS` = the model's `app_slots`) and lists
  `0..StubRam::slots(model)`: 24 on stub 26, 16 on stub 8..25. An older loader lists 16 on stub 26: install the new
  loader with the OTA, or apps in `16..23` stay out of the Apps menu (the stock list's rows still show them).
- **App order.** The Watch 3 Pro loader's `WP2ORDER` table has 24 fields followed by `ORDER_END` (`docs/app-order.md`).
- **Order of updates.** The loader first (it runs on stub 25 with 16 slots), then the OTA (stub 26). Until the OTA the
  phone sees 16 slots. Downgrading the stub leaves `G.pkg`..`P.pkg` on NAND unseen: remove them first.

## 128 app slots on the Watch 3 Pro (stub 71, loader 15, no ABI bump)

- **Which stub takes which slots.** From stub 71 the Watch 3 Pro stub accepts app slots `0..127` (`Model::app_slots` =
  `layout::SLOTS_MAX`); host rule (`install.slots`): stub `>= 71` on model 2 → 128, stub 26..70 → 24. The Watch Pro 2
  stays at 24. `0xFD`, `0xFE`, `0xFF` keep their meaning.
- **Files.** Slots `0..23` keep their one-character names; `24..127` are decimal: `24.pkg`, `99.dat`, `100.pkg`, `127_d_on`
  (`layout::slot_name`). The longest path, `/NAND2:/wp2apps/127.pkg`, is 23 bytes and the NUL: it fits the 24-byte path buffers.
- **Launch.** `StubRam.launch` holds slot + 1 only below `LAUNCH_STOCK` (`0x20`), i.e. for slots `0..30`. For slots
  `31..127` the stub writes `LAUNCH_WIDE` (`0x3B`, with `LAUNCH_BACK` / `LAUNCH_SHEET` as before) and slot + 1 in
  `Wp3Ram::launch_app` (`StubRam::launch_app`); the loader resolves it with `StubRam::launch_want`. An older loader
  sees `0x3B` as no app and shows its menu.
- **`PUSH` clocks.** Slots `24..127` keep their two timestamps in a RES block the stub takes at the first `PUSH` of such
  a slot (`Wp3Ram::push_top`, `layout::PUSH_TOP_BYTES`); `StubRam` is full and does not change. No slot count is bound
  by the `0x200` bytes after `StubRam` any more.
- **Pages.** View `0x151 + slot`, now `0x151..0x1D0` (`wp2apps firmware` adds 129 entries: the menu and 128 pages; the stock views end at `0x117`, msgbox and wake ids at `0x146`). The page
  list file still holds 24 pages; any slot may be one of them.
- **Masks.** The loader's slot masks (listed, present, the named-file sweep) are `u128`, which is what bounds the count at 128. The hidden-apps mask stays the
  Watch Pro 2's 24 slots; the Watch 3 Pro hides no apps.
- **App order.** The Watch 3 Pro loader's table has 128 fields and `ORDEREND`; the stub still reads a 24-field table
  (`docs/app-order.md`). The stub keeps its installed-apps table and the order in RES blocks, not on the UI stack.
- **Memory.** The stock list and the loader's Apps menu each keep a few row objects (8 and 7) and move them as the
  list scrolls, with icons read for the rows in view only: a row object per app filled the LVGL heap at 128. The budget
  and the emulator proof are in docs/recon.md, "Watch 3 Pro (1.0.1.77): 128 app slots".
- **Order of updates.** Loader 15 first (on stub 70 it lists 24 and reads the old launch codes), then the OTA (stub 71).
  Downgrading the stub leaves `24.pkg`..`127.pkg` unseen: remove them first.

## 24 app slots on the Watch Pro 2 (stub 29, no ABI bump)

- **Which stub takes which slots.** Each model has its first 24-slot stub (`Model::slots_stub`): 26 on the Watch 3
  Pro, 29 on the Watch Pro 2. From stub 29 the Watch Pro 2 stub accepts `0..23` in `INFO`, `BEGIN`, `DELETE`, `MSG`
  and `PUSH`; stub 8..28 on it stays at `0..15`. The host rule (`install.slots`): stub `>= 29` with no model byte (the
  Watch Pro 2 stub sends none) → 24.
- **Files.** As on the Watch 3 Pro: `G H I J K N O P` for `16..23` (`layout::slot_name`).
- **Pages.** View `0xF8 + slot`, now `0xF8..0x10F`: `wp2apps firmware` adds 25 table entries (the menu and 24 pages).
  The stock view ids end at `0xED`. Msgbox ids are a separate space (msgbox 252 and 262 have shared ids with pages 4
  and 14 since stub 8), and the loader takes its wake lock with the menu's id only, so `0x108..0x10F` need no more.
  The app widget's param is `slot + 1` (1..24), and a page card `0xF8 + slot`.
- **`PUSH`.** `StubRam::push_at` keeps its 16 entries and place; slots `16..23` use `push_at_hi`, appended at the end of
  `StubRam`, so no field moves for a loader built against an older stub.
- **Loader.** The Watch Pro 2 loader has 24 menu rows and a 24-field `WP2ORDER` table followed by `ORDER_END`
  (`docs/app-order.md`). On stub 8..26 it lists 16 (`StubRam::slots`).
- **Order of updates.** The loader first, then the OTA (stub 29). An older loader on stub 29 lists 16: apps in
  `16..23` stay out of its Apps menu (the stock list, the cards and the pages show them). Downgrading the stub leaves
  `G.pkg`..`P.pkg` unseen: remove them first.

## Bitmap blit (loader of 2026-11-27, no ABI bump)

A canvas app copies RGB565 pixels from its own memory into the framebuffer in one call — baked
bitmap assets and streamed photo chunks both land here. Like `SENSOR` it travels through
`lv_submit` even for apps that never build an LVGL screen, and like `Heart rate` it is not a new
`Api` field (same reasoning above: the table keeps its size, older loaders never see the field).

### The call

SDK `Api::pixels(px: &[u16], x, y, w, h) -> i32` (app-guide.md, "Drawing"): one row-wise copy
clipped to the screen; `-1` for a side outside 1..=466 or a short `px`. The SDK submits the
record and, when the loader answers `-22` (before 2026-11-27, and in the simulator), draws the
same picture as spans of `rect` — so apps call it unconditionally and never gate on a loader
date.

### Wire format

Alone in a batch, little endian:

```text
[0x1B, 12, 0, 0, ptr u32, x i16, y i16, w u16, h u16]
```

`ptr .. ptr + 2·w·h` must lie inside the running app's image — checked in `lv_submit` next to
the batch buffer's own range check — and the loader then blits on the app thread and marks the
dirty box like `fill_rect` (one write-back of the touched rows at the next `show`). Inside a
longer batch, or on an older 1.2 loader, the opcode is unknown and the batch answers `-22`,
which is exactly the SDK's fallback trigger.

LVGL apps do not use this record: their screen replaces the framebuffer, so they show bitmaps
with an `IMAGE_SRC` batch record instead (abi-1.2.md, "Command records"). Formats, budgets and
the streaming receiver: docs/bitmap-assets.md.

## Files (loader of 2026-11-21, no ABI bump)

An app's own files on NAND, for data bigger than the 4 KiB `Api::save` blob (offline map tiles, a photo gallery).
Loader only: a FILE record on `lv_submit`. An older loader answers `-22` (op `0x16` is unknown there).

SDK: `Api::file_read(name, skip, buf)`, `Api::file_write(name, data, append)`, `Api::file_delete(name)`,
`storage::Clean` (deletes every file the app keeps, leftovers of older versions included).

- Names: 1..=`FILE_NAME_MAX` (20) of `[a-z0-9_.]`, not starting with a dot. The loader stores them as
  `/NAND:/wp2apps/<slot>_<name>`, so an app only sees its own files.
- The files belong to the app, not the slot: `<slot>.own` holds the package name of the app that has them
  (`fw/wp2-loader/src/owner.rs`). When an app starts, and when the menu lists it, a marker with another name means
  another app had the slot: its files are deleted and the marker rewritten. The same name (an update) keeps them; no
  marker (files from before markers) makes them this app's. When the menu lists the apps, a slot with a marker and
  no app (removed) loses its files and the marker. The stub's DELETE is unchanged.
- `file_write` takes at most `FILE_CHUNK` bytes and writes NAND synchronously; append more for a bigger file.
- The file a read leaves open is closed before a write and when the app ends. NAND work runs on the UI thread, as
  storage inspection does: a force stop never aborts it midway.

Wire format: FILE record `[0x16, 0, 0, 0, cmd, name_len, name…, rest…]`, alone in a batch, in the app block. `cmd` 1
read, `rest` = `skip u32` (LE) → bytes read, which land in the record itself from its first byte, up to the
record's length (the SDK sends what the caller has room for, so the loader's open file stays at the next read's
byte); 2 write (replaces), 3 append, `rest`
= the data → bytes written; 4 delete; 5 the emoji font (below).

## Emoji (loader 6, no ABI bump)

`Api::emoji_read(skip, buf)` reads the stock emoji font `/NAND:C/emoji28.font` (52 emoji, not the firmware's built-in ones,
[emoji.md](emoji.md)) from byte `skip`. FILE `cmd` 5 with the name `emoji`; `-22` on an older loader.
`cmf_wp2_ui` draws them in text and offers an emoji keyboard.

## Audio (loader of 2026-11-21, no ABI bump)

The speaker, as the stock factory speaker test drives it (`audio_track_*`, addresses in `wp2_core::stock`). Loader
only: an AUDIO record on `lv_submit`. An older loader answers `-22` (op `0x18` cmd 1..=5 unknown there).

SDK: `Api::audio_open(rate_khz)`, `audio_write(pcm)`, `audio_volume(percent)`, `audio_queued()`, `audio_close()`;
`cmf_wp2_app::adpcm` for a compressed stream from the host.

- 16-bit mono PCM at 8, 16, 24, 32 or 48 kHz. `audio_write` returns the bytes taken: 0 when the loader's 6 KiB queue
  is full (try again shortly), `-107` when not open, `-12` when the speaker could not be opened (or the queue could
  not be had: it comes from the RES heap at the first `audio_open` and goes back when the app ends), `-22` for a buffer
  outside the app block or an odd length. `pcm` must be a `static`.
- `audio_volume` is 0..=100 % of the watch's maximum (0 mutes); until the first call the system level is used.
  **On a real watch the stock track level is all or nothing** (2026-11-21): set 100 and scale the samples in the
  app (squared, so the crown's steps sound even). See [speaker-tuning.md](speaker-tuning.md).
- Plays only while the app runs in the foreground. A pause (call, alarm, notification) stops the sound and drops
  the queue, `RESUME` opens it again; exit, crash and force stop close it. While it plays the panel stays lit.

Wire format: `[0x18, n, 0, 0, cmd, …]`, alone in a batch: 1 OPEN `[rate_khz]`, 2 WRITE `[ptr u32, len u32]`, 3 CLOSE,
4 VOLUME `[percent]`, 5 STATE → bytes still queued. The simulator (64-bit) sends WRITE/READ pointers as `u64`
(`n` = 13).

- Watch 3 Pro: the same `audio_track` calls at that model's addresses (`wp2_core::model::WP3`). The stock volume
  table of the loader's stream type is flat there, so `audio_volume` scales the samples in the loader (a square law:
  50 % is -12 dB). Heard on a real watch (`sdk/examples/tone-probe`, 2026-12-23).

## Mic (loader 6, no ABI bump)

The mic, as the stock factory mic test drives it (`audio_record`, addresses in `wp2_core::stock`). Same AUDIO record.

SDK: `Api::mic_open()`, `Api::mic_read(pcm)`, `Api::mic_close()`; `cmf_wp2_app::mic::Voice` for speech (measures
whether the stream is 1 or 2 channels, downsamples to 8 kHz, automatic gain: the real watch's mic is quiet).

- 16 kHz 16-bit PCM, collected by the loader (256 ms of it) while the app runs in the foreground. **A real watch
  gives two channels** (about 63,000 B/s, 2026-11-26; the emulator gives mono, 32,000 B/s) and speech is quiet (peaks
  ~3,500-4,500, noise ~50 RMS): `mic::Voice` keeps channel 0 and applies a gain (target peak 22,000, at most x12). `mic_read` returns
  the bytes taken (0: none yet) or `-12` when the mic could not be opened. `pcm` must be a `static`.
- A pause stops it, `RESUME` starts it again; exit, crash and force stop end it. While it records the panel stays lit.
- Watch 3 Pro: the same calls at that model's addresses (`wp2_core::model::WP3`, `rec_*`), which its factory mic
  test makes in the same order. Proven in the emulator (`sdk/examples/mic-probe`: about 31,100 B/s, mono, silence) and
  heard on a real watch through the same example (2026-12-23); its level and channel count there are not measured yet.
- Privacy: an app records only while the user asked it to (a held button, a dictation screen) and sends audio only to
  its own host.

Wire format: AUDIO `cmd` 6 MIC OPEN, 7 MIC READ `[ptr u32, len u32]`, 8 MIC CLOSE.

## Status bar (loader 7, no ABI bump)

On WP2 the loader draws a top line over apps once the phone sets the clock. It follows the watch's hour
format, omits AM/PM and falls back to the original 12-hour display if the preference is unavailable.
While the app holds the GPS the bar also shows signal strength. LVGL objects over the app's image or LVGL root
(`fw/wp2-loader/src/status.rs`): the app's pixels are never touched and touches go through. It sits centred at
y = 4, about 72 px wide; apps keep their titles clear of it. Refreshed every 500 ms.

## Memory service v1

The loader grants one zeroed, 64-byte-aligned arena per running app from the shared RES/FB
heap. It remains valid through pause and resume. Release or app unload returns it to the
heap. An app that drops its arena may request another one. The loader preserves at least
1 MiB free in total and a 640 KiB contiguous block at admission, including on later loader
heap allocations while the arena is held. A TAKE offer also leaves 48 KiB
(`SERVICE_HEADROOM`) above that floor for loader buffers allocated while the arena is held:
the audio ring, the media buffer, a storage scan and a few menu thumbnails. If the free
list cannot be walked, those loader allocations fall back to the plain checked allocator.
The loader accounts for JHeap's search order, then checks the actual free blocks after a
split and rolls back a grant that violates the reserve.
These thresholds are loader policy. Both models use the same reserve policy. Probe the service at runtime and handle
allocation failure even after a successful stats query. Older Watch 3 Pro loaders return `-95`.

A standalone `lv_submit` record in the writable app image is 24 bytes. Its first eight bytes
are `[0x1D, 20, 0, 0, op, 1, 0, 0]`, followed by four little-endian `u32` words.
Unused request words are zero. On success the loader replaces the four words with the
response and returns zero. Calls run synchronously on the app thread.

| op | Request words | Response words |
|---|---|---|
| 0 CAPS | — | service version (1), alignment (64) |
| 1 STATS | — | free bytes, largest free block, grantable bytes, arena bytes |
| 2 TAKE | minimum bytes, preferred bytes | token, address, granted bytes |
| 3 RELEASE | token | — |

TAKE requires a nonzero minimum and a preferred size at least that large. Equal sizes
request an exact block. RELEASE uses the same request buffer address as TAKE. The loader
checks the token before freeing. STATS returns zero grantable bytes while an arena is held.
The SDK derives `has_arena` from the fourth word. The snapshot is advisory and TAKE checks
again before mutating the heap. One exception: JHeap serves a request of exactly the
framebuffer size (434 312 B) from the last fitting block, so `TAKE n..=434312` can answer
`-12` where a slightly smaller or larger size fits. Ask for a range instead.

Arena memory can be the pixel source of `BLIT` (copied synchronously). It cannot be an
`IMAGE_SRC` source, which LVGL keeps after the call, nor hold `lv_submit` records.

Errors are `-95` for an unsupported backend, `-22` for malformed records or stale releases,
`-12` when the minimum cannot fit while preserving the stock reserve, `-16` while the arena
is already held, and `-5` for invalid heap metadata. The SDK maps an unknown CAPS command
on an older loader to `MemoryError::Unsupported`, and a TAKE response that fails its own
checks (alignment, range, null) to `MemoryError::InvalidResponse` after releasing it.

## Accent color (loader of 2026-12-13, no ABI bump)

The active watch face and the accent color the user picked for it in the face editor, for an app to
show. Loader only: an ACCENT record on `lv_submit`, op `0x1E` (the first opcode free after the memory
service's `0x1D`). SDK: `cmf_wp2_app::accent::Accent`. Full description (what the watch stores, the wire
format, the palette and how agents should use it): [accent-color.md](accent-color.md). An older loader
answers `-22`; an older Watch 3 Pro loader `-95`.

## Hiding the status bar (next loader, no ABI bump)

A screen that needs the top of the panel (the rotary keyboard's top letter sits under the clock) hides the bar and
shows it again: `Api::status_bar(on: bool) -> i32`, `0`, or `-22` on an older loader (op 0x1F unknown there:
`Malformed`). A STATUS record alone in an `lv_submit` batch, like SENSOR:

```text
[0x1F, 1, 0, 0, on u8]   on: 0 hidden, 1 shown
```

The call only records the wish (`status::SHOWN`); the UI thread hides or shows the label and the bars on its next
tick, so a canvas app needs no LVGL. Every launch starts with the bar shown (`app::launch`).

## Touch moves (next loader, no ABI bump)

TOUCH_DOWN and TOUCH_UP alone make a drag a jump at the lift. An app that drags something under the finger (a map)
asks for the points between: `Api::touch_moves(on: bool) -> i32`, `0`, or `-22` on an older loader (op 0x20 unknown
there: `Malformed`). A MOVES record alone in an `lv_submit` batch:

```text
[0x20, 1, 0, 0, on u8]   on: 0 off (every launch), 1 TOUCH_MOVE while a finger is down
```

The loader takes LVGL's PRESSING on the image and the root: a new point is kept (`app::MOVE_AT`) and one
`TOUCH_MOVE` (kind 12) is queued unless one already waits; `next_event` fills in the latest point when the app reads
it. So a frame that takes long skips the points between instead of lagging behind the finger, and the 16-slot queue
always has room for the TOUCH_UP. TOUCH_DOWN and TOUCH_UP set the point too, and a move still queued at the lift is skipped (TOUCH_UP has the last
point), so a move never reports another touch's point.

## Motion (next loader, no ABI bump)

The accelerometer of both watches and the Watch 3 Pro's gyroscope. Stock side: `docs/recon.md`, "Motion". Emulator
proof: `tests/test_motion_e2e.py` (Watch Pro 2) with `sdk/examples/motion-probe`; the same app ran on the emulated
Watch 3 Pro, gyroscope included. On a real Watch 3 Pro `motion-probe`'s ball rolls to the low
edge, so the axes are right there; not yet tried on a real Watch Pro 2.

SDK: `Api::accelerometer(on) -> i32`, `Api::gyroscope(on) -> i32`, `Api::motion() -> Option<Motion>`, event `MOTION` = 13.

- `accelerometer(true)`: one `MOTION` event per stock batch (about five a second) while the app runs in the foreground,
  the panel dark included. `x`, `y`, `delta` = X, Y, Z of the newest sample in mg; 1000 on Z lying face up. The stock
  runs this sensor all the time, so the loader starts and stops nothing.
- `gyroscope(true)`: the same events, and `motion()` carries the turning speed. The loader sets ux2sys `0x6E` to 1 from
  its UI tick and to 0 on exit, crash, force stop, view delete and `PAUSE` (on again on `RESUME`), one start per hold.
  A gyroscope the stock's wrist gestures run is only read. `-95` on a Watch Pro 2 (docs: "Watch models").
- `motion()`: the batch behind the event, up to 5 samples at 25 a second, oldest first, `accel` in mg and `gyro` in
  0.1 °/s, the stock's axes and stored calibration. `gyro` false = those values are 0. The same `ms` twice = the same batch.
- After the gyroscope switches, half a second passes without events: the sensor changes its ranges then.
- An older loader answers `-22`. A new launch starts with both off.

### Wire format

```text
[0x13, 2, 0, 0, sensor u8, on u8]   SENSOR record: 3 accelerometer, 4 gyroscope
[0x21, 68, 0, 0, <68 bytes>]        MOTION record, alone in a batch, in the app block; the loader overwrites the payload:
    ms u32, count u8, gyro u8, 2 reserved, then 5 times ax ay az gx gy gz i16 (LE)
```

`0`, `-1` while the app holds neither sensor, `-11` with no batch yet.

## Steps (loader of 2026-12-22, no ABI bump)

SDK: `Api::steps() -> Option<Steps>` (`today`, `goal`), read when called. Proof: `tests/test_hr_e2e.py` `test_steps`
(emulator, a synthetic count); not yet on hardware. Stock side: `docs/recon.md`, "Steps".

STEPS record `[0x22, 8, 0, 0, <8 bytes>]`, alone in a batch, in the app block; the loader overwrites the payload with
today's steps and the goal (u32 LE each). It runs on the UI thread, as the stock steps tile does: the stock getter adds up
the counter with floats. So a call waits for the UI tick, and for the wake while the panel is dark (not in the face app's
always-on display). `0`; `-95` on the Watch 3 Pro (its block is not known yet); `-22` on an older loader. Steps are personal
data: apps do not log them.

## Exercise (loader of 2026-12-31, no ABI bump)

SDK: `Api::exercise_count() -> Option<u32>`, `Api::exercise_read(idx) -> Option<Exercise>` (0 = the newest),
`Api::exercise_live() -> Option<Exercise>`, `Api::exercise_write(&rec) -> i32`. Example: `sdk/examples/exercise-probe`. Proof:
`tests/test_exercise_e2e.py` (emulator: two records written, read back, and both handed out by the stock function the
phone's sync reads them with); not yet on hardware, and not with Nothing X. Stock side: `docs/recon.md`, "Exercise records".

EXERCISE record `[0x28, len, 0, 0, op, idx, payload…]`, alone in a batch, in the app block; `len` = payload + 2. Ops: 0 count
(payload 4 B, overwritten with the count), 1 read stored record `idx`, 2 read the running workout (both: payload 104 B,
overwritten), 3 store the app's 104 B as a new record. `0`; `-5` when the stock could not read or store it; `-22` malformed,
no record `idx` or an older loader; `-95` on the Watch 3 Pro (its addresses are not known yet).

A write is the stock's own save at the end of a workout: it puts the header for the phone (type, duration, calories, pulse,
the end time = now) before the summary out of the summary's fields, stores both and counts the record as not synced. The
store keeps 15 records, the oldest goes first. It writes flash, so only at a workout's end, never per frame.

The 104 bytes are the stock's (LE). Known fields; an app that writes a record leaves the others 0:

| At | Field |
|---|---|
| `+0` u32 | start, s since 1970 in local time |
| `+4` u32 | duration, s |
| `+8` u8 | sport type |
| `+0xA` u16 | the algorithm's id: 1002 for types 3 and 25, 1003 for 1, 2, 4, 26 and 27, 3001 for 5, 5001 for the rest |
| `+0xC` u8 | heart rate now |
| `+0xE` u16, `+0x10` u32 | kcal, and the same in cal |
| `+0x2C` u32 | steps |
| `+0x30` u32 | distance |
| `+0x52` u8, `+0x53` u8 | average and highest heart rate |

Workouts are personal data: the loader does not log them, and an app neither logs nor sends them unasked.

## Weather (loader of 2026-12-31, no ABI bump)

SDK: `Api::weather() -> Option<Weather>`: the forecast Nothing X pushes for the stock weather app (ux2sys `0x14`), read-only. Proof:
`tests/test_exercise_e2e.py` (emulator, a made-up block); not yet on hardware. The stock clears it at midnight until the next push.

WEATHER record `[0x29, 0xB0, 0, 0, <432 bytes>]`, alone in a batch, in the app block; the loader overwrites the payload (the
length byte has the low 8 bits of 432). `0`; `-11` without a forecast; `-22` malformed or an older loader; `-95` on the Watch 3
Pro. The block: `docs/recon-cinder-stage3.md`, "Weather" (when it came at `+0`…`+7`, current code `+0xC`, temperature in °C i32
`+0x10`, 24 hours of {i32 °C, u8 code} from `+0x98`, city `+0x158`). The city is personal data: do not log it.

## Alarms (stub 28, loader of 2026-12-22, no ABI bump)

SDK: `Api::alarm(delay_ms) -> i32`, `Api::notify(title, text) -> i32`, event `ALARM` (15). Example: `sdk/examples/timer`.
Proof: `tests/test_alarm_e2e.py` (emulator; its 8 Hz alarm never interrupts, so the test calls the driver's callback);
not yet on hardware, deep sleep above all. Stock side: `docs/recon.md`, "Period tasks".

- ALARM record `[0x23, 4, 0, 0, <delay ms, u32 LE>]`, alone in a batch, answered on the app thread. One alarm per slot,
  at most 24 days ahead; a new one replaces it, 0 drops it. `0`; `-1` too long; `-95` a stub before 28 or the Watch 3
  Pro; `-22` an older loader.
- The stub keeps the time in RAM (`StubRam.alarms`), so it outlives the app and the loader, and from stub 45 also in
  `/NAND:/wp2apps/alarm.cfg` (24 × u32 UTC seconds, 0 = none), so it outlives a reboot too. One that was due while the
  watch was off rings 20 s after the boot, once. Not after an empty battery, while the clock is not set. On an older
  stub a reboot loses it: an app saves the time with `save` and sets it again when it is opened (`timer` does).
- Due: the screen goes on for 5 s (longer: `keep_screen_on`). The app runs (in front, as the face or as the page shown):
  it gets `ALARM`. Nothing runs, or a page is behind the face: view `0xF0` opens with the app, `ALARM` is its first
  event. Another app runs: it stays, a notification with the timer app's name covers it. From loader 7 the watch buzzes
  until that is closed: for a minute, three times 5 minutes apart if nobody closes it (10 s in all when
  do-not-disturb keeps the notification away). The app is opened with `ALARM` as
  soon as the other one is gone (before stub 45 and loader 7: when the user opens it); its `x` is 1 then, the user was
  told: set the next alarm, do not ring again. A paused app gets it after `RESUME`.
- Deleting the app drops its alarm. Do-not-disturb does not hold an alarm back, as with the stock's.
- NOTIFY record `[0x24, n, 0, 0, <title length>, <title>, <text>]`: title 1..=59 B, text up to 180 B, UTF-8. Goes into
  the stock's message list with the popup of a phone message (vibration unless do-not-disturb); it covers the app
  (`PAUSE`). `0`; `-11` within 5 s of the last one; `-22` malformed or an older loader; `-95` on the Watch 3 Pro.

## Ongoing activity (stub 46, loader 8, Watch Pro 2, no ABI bump)

SDK: `Api::ongoing(Option<Ongoing>) -> i32`. Examples: `sdk/examples/timer` (a countdown), `ongoing-probe` (unknown
length). Proof: `tests/test_ongoing_e2e.py` (emulator); not yet on hardware.

An app that leaves something running shows it on the watch face after it is closed: a chip at 6 o'clock, figOS's look,
with the app's own package icon in a ring. A tap opens the app.

- Record `[0x27, 9, 0, 0, <total u32>, <left u32>, <kind u8>]`, LE, alone in a batch. `left` of `total` of the ring is
  lit. Kind 0 stands until the next call; 1 runs out by itself, both are ms (24 days at most); 2 is an arc that turns.
  `total` 0 takes the chip off. `0`; `-1` out of range; `-12` no memory; `-22` an unknown kind or an older loader; `-95` a
  stub before 46 or the Watch 3 Pro.
- It outlives the app and the loader but **not a reboot** (RAM; an alarm does from stub 45 on): set it again when the app is opened. A
  countdown goes at its end, the other two 12 hours after the last call; deleting the app takes it off.
- It is a picture only: the end makes no sound and starts nothing, that is `Api::alarm`'s.
- One per app, four at once (a fifth pushes the oldest out). The face shows the newest, and none for the app that is
  the face itself. Not in the always-on display that a face app draws.
- The ring is Ember's accent there, the stock's orange elsewhere. The turning arc is drawn 30 times a second while the
  face is lit: prefer the other two when the app knows how far it is.
- The stub (`fw/wp2-stub/src/ongoing.rs`) puts it on the stock face's LVGL screen as two images. The disc with its
  ring is drawn by `wp2_core::ongoing::draw`: the stock's `lv_arc` has no smooth edges.

## Notifications (stub 36, Watch Pro 2, no ABI bump)

The stock keeps the last ten messages in RAM. An app that writes the file `ncfg` (`Api::file_write`) has the stub do
more; the example is `sdk/examples/inbox`. One app at a time: the first slot with the file. The formats are in
`fw/wp2-core/src/notes.rs`.

- `ncfg`: `'N', flags, 0, 0`, then up to 32 rules of 12 bytes: `type u8, 0, on u16, off u16, count u16, gap u16,
  total u16` (ms, LE).
  - flags bit 0: the archive is on.
  - A rule replaces the stock's buzz for messages of that app type (`docs/recon-cinder-stage3.md`, "App types"; `0xFF`
    is every app the stock has no type for): `count` pulses of `on` ms with `off` between them, again after `gap`,
    until `total`. `total` 0 = no buzz. Out of range (`on` 20..2000, `off` and `gap` from 20, `count` 1..20, `total` up
    to 10 s) = the stock's buzz. The strength is the user's Haptic level; do-not-disturb stays silent.
- `nlog`: the archive, a ring of 512 records of 256 bytes (128 KiB when full). Record `(seq - 1) % 512` is `seq` u32
  LE from 1, then the stock's list entry: at `+5` the app type, `+8` the time u32 (seconds, local), `+12` the title and
  `+72` the text, both UTF-8 and NUL-terminated. The newest record is where `seq` stops rising (`notes::newest`, ten
  reads). A message is written when its popup opens, or at the next screen wake if none did (eco mode).

Both are the app's own files: they never leave the watch, and deleting the app deletes them. `Api::file_delete` clears
the archive. The loader keeps the last file it read open, so read another one (`ncfg`) before looking for new records.

## Double press (stub 36, next loader, Watch Pro 2, no ABI bump)

- Settings, "Double press" offers actions after "Off": Flashlight, Play / Pause, Do not disturb, Find my phone
  (`layout::DOUBLE_ACTIONS`). `dbl.cfg`'s first byte is then `0x80 + i` in place of a slot; the stub does the action
  itself (`fw/wp2-stub/src/key.rs`). The two without a screen answer with a buzz: one pulse, two for do-not-disturb off.
- An app started by a double press gets `SHORTCUT` (16) as its first event. An app with one main action can do it at
  once.

## Other apps on a face (next loader, no ABI bump)

For a watch face or a page that shows other apps' values.

- `Api::app_widget(slot) -> Option<AppWidget>`: what the app in `slot` (0..24) last put on its widget card: `name()`, the
  package name, and `value()`, (caption, value). Read from NAND at the call: once a minute, not per frame. The value is
  as old as the app's last run or the phone's last PUSH. Store the name, not the slot: a reinstall moves it.
- `Api::open_app(slot)`: opens that app, as a tap on its widget card does. Only from a face or a page (`-1`); `-95` on the
  Watch 3 Pro. The crown goes back to the face.
- Wire: `[0x25, 153, 0, 0]` with 153 payload bytes, the first one the slot; the loader overwrites them with the name (24
  bytes, NUL-padded), the record's length and the record (`docs/widget-push.md`); `-2` no app there. `[0x26, 1, 0, 0,
  slot]` opens. `-22` on an older loader.

## The back swipe off (SDK only)

`BUTTON`'s `x` tells the crown press (0) from the right swipe (`FROM_SWIPE`, 1). An app that owns back can call
`Api::swipe_back(false)`: `Api::event` then drops the swipe's BUTTON, and only the crown press is back. The loader
still sees the swipe's BUTTON read (CONSUMED), so a hung app is still stopped by it (`escape_due`).

## Back swipe that follows the finger (next loader, Watch Pro 2, no ABI bump)

The stock's back swipe (`view_gesture`, key `0x71`) fires at the end of the swipe, too late to move anything with it
(in the emulator a drag held still before the lift sends no key at all).
The loader reads the pointer indev itself every UI tick (10 ms; the indev from `lv_indev_get_next` `0x10138F81`,
`proc.state` at `+4`, `act_point` at `+8`), `fw/wp2-loader/src/swipe.rs`:

- A touch that starts within 48 px of the panel's left rim (the rim of the circle at that row) and goes right by
  16 px, more sideways than down, takes the finger (`wp2_core::swipe`). LVGL then waits for its release
  (`lv_indev_wait_release`): the app's objects get `PRESS_LOST` and nothing more; an app that got `TOUCH_DOWN` (a
  touch on the image or the root) gets `TOUCH_UP` at that point.
- The frame follows the finger: `lv_obj_set_pos` of the app's image (canvas apps and direct display alike: both draw
  into that image) or of its LVGL root, with the status bar on it. Draws while it is off 0 are invalidated at the
  shifted place (`ui::flush`).
- What the back goes to shows underneath, sliding in from a quarter of the width to the left (`docs/recon.md`, "Back
  swipe: the previous screen underneath"), and the frame is cut to its circle as on the Watch 3 Pro:
  - back to the menu (an app started from it): the menu's container is moved behind every object
    (`lv_obj_move_to_index(cont, 0)`, `0x1012C955`) and shown at `-W/4 … 0`; the frame gets `radius` circle and
    `clip_corner` (8.3 prop 23), its own values back when it springs back;
  - a back that pops the stock view stack (the menu itself, an app started from the stock list in Cinder): the
    loader's whole view moves (`view_set_drag_pos`) and the stack's previous view is made under it, as the stub's
    swipe makes it (`wp2_core::underlay`); the pop takes it over.
- The release: past a third of the width, or at 900 px/s and more, the frame slides out (180 ms, ease-out) and the
  loader goes back as the stock key would: the app gets `BUTTON` with `FROM_SWIPE` and the usual 1 s, then the menu
  shows, or with `LAUNCH_BACK` the stock list comes straight back (the frame stays out until it does). Else it
  springs back in 180 ms and the app goes on. The stock key of that swipe (and one within 500 ms after) is swallowed.
- The menu moves the same way; out, it pops to the stock app list.
- No drag where the right swipe is no plain "back" today: an app that owns back (`own_back`), a horizontal pager, the
  volume popup, the app's page next to the face. A right swipe that starts away from the rim is the stock's as
  before.
- Cost (emulator): direct-cube held mid-drag for 3 s posts 55-56 fps without the menu underneath, 42-48 with it;
  hello 9-13, lv-demo 7-13 (the whole display is drawn again each step).

## Watch models (next loader, no ABI bump)

One app package runs on every watch model: the CMF Watch Pro 2 (`wp2`, model id 1) and the CMF Watch 3 Pro (`wp3`,
model id 2). The `Api` table and the `lv_submit` records are the same on both; each model has its own loader build
(`wp2-loader`, `wp2-loader --features wp3`).

### Calls a model lacks

A loader answers every call its model does not implement with `-95` (ENOTSUP, the SDK's `E_UNSUPPORTED`), never with
`-19` or `-22`: `-22` stays "malformed or an older loader", and `-19` stays `media_key`'s "no phone link". The SDK's
typed calls map `-95` to their own `Unsupported` (`DisplayError`, `MemoryError`, `accent::UNSUPPORTED`). An app checks
for it and leaves the feature off its screen.

| Call | Watch Pro 2 | Watch 3 Pro |
|---|---|---|
| `gyroscope` | `-95` (no gyroscope) | yes |
| `steps` | yes | `-95` |
| `alarm`, `notify`, `ongoing` | yes | `-95` |
| `Class::Music` (the music tile) | yes | `-95` |
| AUDIO, MIC | yes | yes |
| FILE (`file_read`, `file_write`, `file_delete`) | yes | yes |
| `emoji_read` | yes | `-95` |
| Memory arena | yes | yes |
| Direct display | yes | RGB565 frame leases only. `present_rgb` is unsupported |
| Widget card, page, status bar | yes | no-op (nothing shows) |
| `time().millis` | yes | always 0 |

GPS, heart rate, `media_key`, accent and the accelerometer work on both. Before this change the Watch 3 Pro loader
answered `-19` for the music tile, `-22` for audio, mic and FILE, and the Watch Pro 2 loader `-19` for `gyroscope`.

### Declaring the models

An app that is useless without one model's calls says so in its `app_features!` record (`.wp2info`, after the icon,
or at image offset 0 without one):

```text
"WP2F", flags u8, models u8, 0, 0
models: bit (model id - 1): 0x01 Watch Pro 2, 0x02 Watch 3 Pro; 0 = every model
```

SDK: `app_features!(flags, cmf_wp2_app::MODEL_WP2)`; `app_features!(flags)` leaves `models` at 0. Declare a model only
when the app has nothing to show without its calls (`direct-cube` is `MODEL_WP2`); an app
that merely loses a feature stays on every model and checks for `-95`. Drop the tag once the other loader implements
the call.

- `wp2apps info` lists `"models"` (an app's from the record, a loader's from header byte 0x38).
- `wp2apps install` refuses an app whose models leave out the watch's (the stub's model byte, `StubVersion`) before
  BEGIN: `<name> runs on wp3 only; the watch is a wp2`.
- The loader refuses to start it too, for any other installer (a phone app): `app::launch` checks the loaded image
  (`wp2_core::pkg::runs_on`), frees it and the menu shows `Error -95`. The row stays, so Delete still works.
- An older loader and an older `wp2apps` ignore the byte: the app installs and runs, and its calls answer `-95` or
  `-22`.
- The package header is unchanged: its byte 0x38 names a loader's model only, and every stub refuses an app with a
  non-zero byte there.

Proof: `tests/test_models_e2e.py` (a Watch 3 Pro-only `hello` does not start on the Watch Pro 2 emulator),
`tests/test_install.py`, `tests/test_package.py`, `wp2-core` `pkg::tests::model_record`.

## Hour format

A standalone `lv_submit` record `[0x27, 0, 0, 0]` reads the current preference. It returns 12 or 24, or
-95 for an unavailable or unknown preference. It cannot be combined with drawing records. The SDK maps
all other responses to `None`. The time structure and the API table are unchanged.
See [Native hour format](hour-format.md) for examples and compatibility.

## Several pages and declarations over INFO (stub 69, loader 13, no ABI bump)

Watch 3 Pro only; the Watch Pro 2 stub is unchanged.

- **Pages.** Each app page is a card `View(0x151 + slot)` in the card list (`Cards` above, stock command `0x906D`). The
  pager shows the list from its last entry, so the last page in the list is the one next to the face. A host sets the
  order by writing the list with the pages last, nearest the face at the end (`wp2apps.cards.with_pages`). The watch
  relays out the face's neighbours on its next swipe, so no reboot is needed.
- **One app at a time.** The loader stays one instance. The stub hands it to the page that gets `FOCUS` (a `PRELOAD`,
  then the usual `LAYOUT`); the page that had it stops its app. Before its `DELETE` the stub keeps that page's last
  frame (a RES block, at most 3, while 1.5 MiB stays free) and writes it into the page view's surface buffer, so the
  page slides in with it; the loader copies it into its framebuffer at the page's `LAYOUT` and frees it.
- **Loader 13 on an older stub** keeps the one-page behaviour (`Add page` replaces): it reads the stub version
  (`StubRam.version >= 69`) before it keeps several.
- **Declarations over INFO.** `INFO` (`0x90A0`) with two bytes `[slot, 1]` answers `status ‖ header (64) ‖ record (8)`:
  the app's `"WP2F"` record from `.wp2info` (zeros when the package has none). An empty slot answers the status alone.
  Older stubs and the Watch Pro 2 stub answer `BadRequest` (1), so a host tries it only from stub 69 on a Watch 3 Pro.
  `wp2apps.install.declared(session, slot)` reads it.
- **Wp3Ram** (`layout::Wp3Ram`, StubRam + `0xE00` = `0x3871FAC0` on the Watch 3 Pro) gets
  `page_focus_at` (+0x20, ms at the page's `FOCUS`), `page_frame_at` (+0x24, ms at the app's first frame there,
  bit 0 set; their difference is the app's start time), `page_fb` (+0x28, the loader's framebuffer, 0 when none),
  `page_drawn` (+0x2C, set once a page app drew), `page_snap` (+0x30, 3 blocks, newest first) and `page_snap_slot`
  (+0x3C, their slots). StubRam itself is unchanged. A kept block is one 466 x 466 RGB565 frame.

## The page list (stub 70, loader 14, stub header v9, no ABI bump)

Watch 3 Pro only; the Watch Pro 2 stub answers `PAGES` with `BadRequest` (1).

- **Where the pages live.** The stub keeps them in a list of its own, a page per app slot at most (24), nearest the
  face first: `Wp3Ram.pages` (+0x40, `n u8` then 24 slots), read at first use from `/NAND:/wp2apps/pages` (1 + 24
  bytes) and written there on each change (`wp2_core::pagelist`). The stock card list (property `0x32`, 8 entries)
  holds no pages any more, so the stock firmware, `back` and `0x906D` see the watch's own screens and the widget cards
  only, and the pages take none of its 8.
- **How they show.** Header field 26 (`card_ids`, FMC's stub header version 9) replaces both pager builders' call to the stock `CardList`
  (`0x100949DC`, called at `0x10044D20` and `0x10044F76`). Each of the two view-group records gets a RES block of the
  stub's (`Wp3Ram.pager_ids`, +0x5C) with 33 ids (the face, the stock's 8, 24 pages) and 33 view flags; the stock
  fills its part, then the pages follow, farthest first, so the first one sits next to the face. The flags matter: the
  stock's per-index flags array (`0x1023AA0E`) has 9 bytes, and the bytes after it are a version string whose `*`
  sets the floating bit, so a 10th entry and on would not open.
- **Older stubs' pages.** Pages that stub 69 left in the stock list still show (once). The first change to the list
  moves them into the stub's list and takes them out of the stock list.
- **`PAGES` (`0x90AB`).** `[0]` reads; `[1, n, slots…]` sets the whole list (n ≤ 24, no repeats, each slot < 24),
  refused with `BadRequest` otherwise. Both reply `status ‖ n ‖ slots…`, the pages the watch shows now, nearest the
  face first, including any an older stub left in the stock list. `wp2apps.cards.stub_pages(session, slots=None)`;
  `wp2apps cards pages` uses it from stub 70.
- **Loader 14** uses the stub's list for the long-press sheet's Page row, its "Add page" and app deletion when the stub
  is 70 or later (`layout::STUB_WP3_PAGE_LIST`), and the card list before that.
- **Wp3Ram** also gets `pages_loaded` (+0x59).
