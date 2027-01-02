# AGENTS.md

## Mission

Make the CMF Watch Pro 2 run separately installable apps: a minimal stub in the stock
`app.bin`, a loader on NAND, a Rust SDK and apps installed over BLE. Firmwares here: FMC and Ember
(Watch Pro 2 and Watch 3 Pro) and Cinder (Watch Pro 2); see `firmwares/` and `docs/firmwares.md`.

figOS is a firmware of its own, built and released by the fmctools/figOS fork (`boards/wp2/`), not here. This repo
holds its stub side (the `figos` feature), `wp2apps` and figOS app packaging (`docs/figos-apps.md`).

Building an app → read `docs/app-guide.md` first; images → `docs/bitmap-assets.md` (baked `bitmaps/*.png`,
`Api::pixels`, LVGL `IMAGE_SRC`, phone streaming, limits) and `docs/emulator-windows.md` for the Windows
emulator loop.

UI, apps and our own firmware screens alike: **native components, the Storage look** (`docs/ui-style.md`, read it
before writing or changing a screen). Stock LVGL objects through `cmf_wp2_app::lv` + `cmf_wp2_app::stock`
(`stock::page` with the round scroll bar and the crown, `stock::font` plus `StockFont::F24M`, the stock colours), in
the style of the Storage app and the loader's long-press sheet: full-width 418 px pills, a 44 px glyph built of
rounded shapes, a font32M title over a grey font24M line, the accent for an "on" state. A canvas (`Surface`) only for
screens that are a drawing (games, sketching, maps, per-frame animation). Never LVGL's default font or an own palette
unless the owner asks.

## Hard rules

1. No writes to a physical watch without explicit approval from the owner. Read-only BLE
   (`scan`, `info`, known read-only AT queries) is fine. Everything is proven in the emulator first.
2. No firmware binaries, built apps or personal data in commits. Personal data:
   MAC address, serial number, pairing secret, authkey, session key, GPS tracks, notification
   contents. Placeholder MAC: `AA:BB:CC:DD:EE:FF`.
3. The stock OTA sequence is preserved (INIT2 to the OTA characteristic, mandatory end ack).
4. No code is copied from `cmf-watch-utils` (AGPL-3.0); it is used as an external tool only.
   This repository is MIT.
5. Addresses are valid for JX402 `1.0.0.73` only; other builds are re-derived.

## Layout

```text
docs/app-guide.md writing apps (start here); docs/abi-1.1..1.4.md the Api/host-channel contracts
docs/specs/   design documents (LVGL apps, widget templates, Cinder)
docs/recon*.md stock app.bin findings (addresses, LVGL, Cinder stage 3)
docs/firmwares.md how firmwares are laid out, built and added; docs/ota.md the OTA image
docs/figos-apps.md figOS (WASM) apps in a WP2A package
docs/app-order.md, docs/app-icons.md, docs/widget-push.md phone-facing contracts: menu order, icons, widget PUSH
docs/stub-hooks.md recipe for a new stub hook (patch site, header field, patcher, test)
docs/storage-inspection.md read-only storage/app-catalog service (Storage::open probes for it)
docs/ui-style.md how every screen looks and is built: native components, the Storage look
docs/accent-color.md the active watch face's accent color and the user's watch-wide accent setting (Accent::open, get/set; wire format, palette, agent notes)
docs/bitmap-assets.md bitmap assets and phone-to-watch image streaming (wire format, limits, receiver)
docs/emoji.md emoji for the stock notifications, built into the firmware (fw/emoji, ROM in flash, stub hook)
docs/notifications.md iPhone notifications on the Watch 3 Pro: the ANCS hooks, the gate, the icon pack and SEEN
docs/emulator-windows.md Windows emulator setup and the scripts/emu-demo-windows.py driver
src/wp2apps/  Python CLI: package, inspect and install apps
sdk/          Rust workspace: cmf-wp2-app crate and example apps
fw/           firmware core: wp2-core (shared no_std logic, host-tested), the stub's hooks (lib), loader
firmwares/    one folder per firmware (fmc, cinder, ember): firmware.toml and its stub crates (docs/firmwares.md)
scripts/      emulator and build wrappers
tests/        unittest suite
```

## Stock Settings: adding or changing an item

The stock Settings app is `setlist_view` (view `0x44`). The model is the "Double press" row
(`fw/wp2-stub/src/settings.rs`, stub 25). Addresses and the row layout are in `docs/recon.md`, "Settings: Double press".

- **Hook.** `wp2_settings_layout` replaces the list's layout (descriptor `0x101F1EB8 + 0xC`, header v12). Run the
  stock layout first, then add rows. One hook serves every row: add a new row to `add_row`, not a new header field.
- **New row.** Create a `vimg` in `data+4`. Make it CLICKABLE with its own CLICKED callback, background
  `data+0x12C`. Align it `OUT_BOTTOM_LEFT` below the previous row with a gap of 8. Fill it with
  `0x101B429E(row, icon, title, subtitle, data)`:
  - the icon is a stock one, `data+0x84+12i`;
  - title and subtitle are `{char *, 0}` records, and the label keeps the pointer, so their text must live in flash
    or in `StubRam` (e.g. `pick_name`), never on the stack;
  - text stays English: the Settings font has only part of the Cyrillic alphabet.
- **Value.** Keep it in a file under `/NAND:/wp2apps/` (like `layout::DOUBLE_PATH`). The loader writes it and the
  stub reads it at layout, so the subtitle is fresh after the pop back.
- **Screen to pick a value.** The callback sets `StubRam.launch` to a code (`LAUNCH_PICK` for Double press; a new
  setting gets its own code next to it) and opens `OPEN_VIEW(0xF0)`. The loader reads the code at LAYOUT (`Menu.pick`
  in `fw/wp2-loader/src/main.rs`), shows its list (`menu::lv::build`'s `pick`) and calls `back_later()` after the
  choice. Gate loader features on `stub_ram().version()`.
- **Changing a stock row.** Row `i` opens the view `0x101F1E14[i]` (u32, view id in the low half; the stock
  callback `0x100B52CD` looks it up). Titles are at `data+0x144+8i`. A subtitle is a `bl`-site hook in
  `firmware.py`, as the Haptic "Weak" one (`weak_row`, `_subtitle_hook`). Row order: 0 Watch face settings …
  7 Haptic … 12 About.
- **Test.** Copy `tests/test_double_press_e2e.py`:
  - call `harness.ready(emu)` first, or the "Paired" popup covers Settings;
  - open Settings with `emu.call(harness.OPEN_VIEW, 0x44, 0)`;
  - 12 swipes reach the end of the list, where the last row is at y ≈ 330;
  - check the screenshots.

## Environment

- macOS host. Host tools come from `nix-shell -p …`, not Homebrew.
- Windows works too: MSYS2 UCRT64 runtime, gdb-multiarch and netsimd
  (`docs/emulator-windows.md`); `scripts/emu-demo-windows.py` boots the patched NOR, installs the
  loader plus the bitmap examples and screenshots the panel.
- Python 3.12+ with uv. Rust via rustup, target `thumbv7em-none-eabi`.
- `../cmf-watch-utils` checkout with `runtime/` (QEMU + ROM), `fixtures/` (incl. `wfc-index.txt`)
  and `dumps/binaries/firmware/JX402_V1.0.0.73.bin`. Override with `CMF_WATCH_UTILS=/path`.
- The emulator viewer needs Tk 8.6+: run it under `nix-shell -p tk`; macOS `/usr/bin/wish` (8.5)
  shows a blank window.

## Verification

```bash
uv run --locked python -m unittest discover -s tests -v
(cd sdk && cargo test --target aarch64-apple-darwin)
(cd fw && cargo test -p wp2-core --target aarch64-apple-darwin)
```

Emulator e2e (minutes each, the full suite takes hours: run the ones your change touches):

```bash
nix-shell -p llvm --run "scripts/build-fw fmc"   # loader + patched app.bin
scripts/e2e tests.test_menu_delete_e2e           # sets the env (qemu runtime, own netsim instance, gdb)
```

Where a change goes: stock behaviour → stub hook (`docs/stub-hooks.md`); menu, app runtime → `fw/wp2-loader`; app API
→ `sdk/cmf-wp2-app`; packaging, install, firmware patch → `src/wp2apps`. Disassemble the stock:
`uv run python scripts/recon/thumb_dis.py ADDR [COUNT]`.

