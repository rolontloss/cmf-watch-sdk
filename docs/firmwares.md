# Firmwares

A firmware is the stock `app.bin` of one or more watch models patched with a stub, labelled on the About page.
The core all firmwares share lives in `fw/` and `src/wp2apps/`; what makes a firmware itself lives in
`firmwares/<name>/`. The folder name is the firmware's name: About shows `<version>-<name>` (lowercase letters and
digits, at most 19 characters with the version).
figOS is the exception: it is built in the fmctools/figOS fork (`boards/wp2/firmware`, pinned here as
`third_party/figOS`), which uses this repository as a submodule; the release workflow builds it from there.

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
res_e = { "L.pkg" = "target/loader.wp2app" }  # optional: files packed as SDFS into res_e, read via /NAND:E/<name> (figOS: S.pkg)

[wp3]                    # Watch 3 Pro, stock 1.0.1.77
stub = "fmc-wp3-stub"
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

Cinder hides the stock rows outside `KEEP` and deletes those apps: `drop_views` gives every view of a deleted app the
stub's `gone_view` proc (header version 7, `view::wp2_gone_view`), which pops the view again at once whatever opened
it (a launch function, a popup, a shortcut); `keep_widgets` clears the registry slots of their widgets; and the
stub's `cards_read` (`card::wp2_cards_read`) drops those widgets and the view cards of deleted views as the pager
reads the card list, so no placeholder and no dead page shows. `empty_res_e` ships res_e as an empty SDFS (the release workflow: `ota-image --empty-res-e`): the OTA image
is 18 MB instead of 57 MB and the watch overwrites the 59 MB of Exercise videos. res_e goes out as version 6 and Cinder's app.bin expects 6: app.bin checks each resource partition's version against its own table at boot, and the installer writes only a file whose version differs from the running app's table (docs/recon.md). The code of the deleted apps stays in
`app.bin`, unreachable. Findings: docs/recon.md "Cinder: deleted stock apps".

## Interactive back swipe (Cinder)

In Cinder a right drag that starts at the left edge moves the stock view with the finger (header version 8,
`gesture: Some(&swipe::GESTURE)`): let go past 130 px and the view slides out and gets the stock back key, else it
slides back. `wp2apps firmware` points the literal the stock registers its gesture callbacks with at the stub's
table; every other gesture goes to the stock's callbacks. A right flick from mid-screen still pops at once, as in the
stock. Findings: docs/recon.md "Cinder: interactive back swipe"; e2e: tests/test_cinder_swipe_e2e.py.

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

Watch 3 Pro (FMC, stub 21): the List style always shows a row per installed app first, with its package icon and its
name as a title (`word-guess` as "Word Guess"), in the phone's order (`docs/app-order.md`), then the "Apps" row (the
loader's menu), then every stock row; no stock row is hidden. A tap starts the app and its end comes back to the list
as above (a loader with the Watch 3 Pro back pop, `model.view_pop`; an older one leaves the app's last frame until a
right swipe). The rows follow installs, removes and order changes at the next open of the list. Grid View keeps the
single "Apps" icon (`docs/recon.md`, "Watch 3 Pro (1.0.1.77): a row per app").

Release: FMC and Cinder go through `.github/workflows/fmc-release.yml` and `scripts/publish-fmc`. Cinder is the model
`cinder` there, firmware only (it takes the Watch Pro 2 App Loader): one FMC record of kind `custom` (FMC Companion
offers only the newest `patched` record, so FMC users are never offered Cinder), its id in the repository variable
`FMC_LIVE_PATCHED_CINDER`, tags `cinder-stub-vN`, a concurrency group of its own.
