import argparse
import asyncio
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import struct
import sys
import tempfile
import time
import zlib

from bleak.exc import BleakError

from . import blegatt, build, channel, firmware, h4, icon, icons, install, link, package, paths, rri


def write_packages(outputs):
    with ExitStack() as rollback:
        for path, data in outputs:
            with path.open("xb") as out:
                rollback.callback(path.unlink, missing_ok=True)
                out.write(data)
        rollback.pop_all()


def cmd_pack(args):
    if bool(args.settings) != bool(args.bundle_output):
        raise ValueError("use --settings and --bundle-output together")
    if args.settings and args.kind != "app":
        raise ValueError("only a native app can bundle settings")
    image = args.image.read_bytes()
    if args.kind == "wasm":
        write_packages([(args.output, package.pack_wasm(image, version=args.version))])
        return
    if not args.name or not args.elf:
        raise ValueError("an app or a loader needs --name and --elf")
    elf = args.elf.read_bytes()
    entry = package.check_elf(image, elf)
    kind = package.KIND_LOADER if args.kind == "loader" else package.KIND_APP
    icons = package.widget_icons_dir(args.widget_icons) if args.widget_icons else ()
    if args.widget_icons and not icons:
        raise ValueError(f"no PNG in {args.widget_icons}")
    data = package.pack(image, name=args.name, version=args.version, kind=kind, entry=entry,
                        relocs=package.relocations(elf), abi_minor=package.abi_minor(image, elf), widget_icons=icons,
                        model=args.model)
    outputs = [(args.output, data)]
    if args.settings:
        if args.bundle_output.resolve() == args.output.resolve():
            raise ValueError("--bundle-output must differ from --output")
        with args.settings.open("rb") as page:
            bundle = package.settings_bundle(data, page.read(package.SETTINGS_MAX + 1))
        outputs.append((args.bundle_output, bundle))
    write_packages(outputs)


def cmd_info(args):
    pkg = package.parse(args.package.read_bytes())
    print(json.dumps({
        "name": pkg.name, "version": pkg.version, "kind": pkg.kind, "abi": pkg.abi, "abi_minor": pkg.abi_minor,
        "relocs": len(pkg.relocs), "entry": pkg.entry,
        "image_size": len(pkg.image), "crc32": f"{zlib.crc32(pkg.image):#010x}",
        "icon": icon.parse(pkg.image) is not None, "features": package.features(pkg.image),
        "widget_icons": len(pkg.widget_icons), "model": pkg.model,
        "models": package.models(pkg.image) if pkg.kind == package.KIND_APP else [pkg.model],
    }, indent=2))


def cmd_order(args):
    data = package.set_order(args.loader.read_bytes(), args.names)
    with args.output.open("xb") as out:
        out.write(data)


def cmd_firmware(args):
    if args.motor_only and args.stub:
        raise ValueError("--motor-only takes no --stub")
    stub = args.stub.read_bytes() if args.stub else None
    if args.model == "wp3":
        if not stub or args.motor_only or args.motor != 1000:
            raise ValueError("--model wp3 takes only --stub (target/wp3-stub.bin)")
        with args.output.open("xb") as out:
            out.write(firmware.patch_wp3(paths.stock_app_wp3(), stub, label=None if args.no_label else args.label))
        return
    motor = None if args.motor == 1000 else args.motor
    data = firmware.patch(paths.stock_app(), stub, motor=motor, reserve=not args.motor_only, weak=None if args.motor_only else args.weak or None,
                          label=None if args.no_label or args.motor_only else args.label)
    with args.output.open("xb") as out:
        out.write(data)


def cmd_build(args):
    for path in build.build(args.folder, ota=args.ota, version_code=args.version_code):
        print(path)


def cmd_ota_image(args):
    wp3 = args.model == "wp3"
    name = paths.FIRMWARE_WP3 if wp3 else paths.FIRMWARE
    stock, app = paths.stock_app_wp3() if wp3 else paths.stock_app(), args.app.read_bytes()
    firmware.check_acth(app)
    if app == stock:
        raise ValueError("the app.bin is stock")
    if len(app) < len(stock):
        raise ValueError("the app.bin is shorter than stock")
    # the header does not name the board: the code at the stock's reset vector must be this model's
    if app[0x200:0x400] != stock[0x200:0x400]:
        raise ValueError(f"the app.bin is not built from {name.name}; check --model")
    with tempfile.TemporaryDirectory() as tmp:
        built = ota_image(paths.firmware(name), app, Path(tmp), args.version_code, temp_only=args.temp_only,
                          empty_res_e=args.empty_res_e)
        if paths.app_from(built) != app:
            raise ValueError("the rebuilt image does not carry this app.bin")
        print(paths.fwkit("verify", built).strip())
        with args.output.open("xb") as out, built.open("rb") as src:
            shutil.copyfileobj(src, out)
    if len(app) == len(stock):
        for a, b in firmware.changed_ranges(stock, app):
            print(f"app.bin {firmware.APP_VBASE + a:#x}..{firmware.APP_VBASE + b:#x}: {b - a} byte(s)")
    else:
        print(f"app.bin {len(stock):#x} -> {len(app):#x} bytes")


def _edit_xml(path: Path, file_name: str | None = None, **fields: int) -> None:
    path.write_bytes(firmware.ota_xml_set(path.read_bytes().decode(), file_name, **fields).encode())


# an SDFS with no files, as the stock writes one (header "sdfs.bin", count 0, size 0x40)
EMPTY_SDFS = b"sdfs.bin".ljust(16, b"\0") + struct.pack("<I", 0x40).ljust(0x30, b"\0")


def ota_image(image: Path, app: bytes, tmp: Path, version_code: int | None = None, temp_only: bool = False,
              empty_res_e: bool = False, res_e: bytes | None = None) -> Path:
    """`image` with app.bin inside TEMP.bin (outer AOTA -> TEMP.bin -> app.bin) replaced by `app`. empty_res_e: res_e
    (only Exercise reads /NAND:E) is an empty SDFS with the res_e version `app` expects (firmware.patch empty_res_e): the
    installer writes a resource file whose version differs from the running app's table, and the new app checks the
    written version against its own table at boot (docs/recon.md "Cinder: deleted stock apps"). res_e: that SDFS
    instead (firmware.sdfs, figOS), the same way."""
    outer, inner, temp, out = tmp / "outer", tmp / "inner", tmp / "TEMP.bin", tmp / "out.bin"
    paths.fwkit("unpack", image, outer)
    paths.fwkit("unpack", "--no-raw", outer / "raw/TEMP.bin.bin", inner)
    (inner / "parts/app.bin.part").write_bytes(app)
    _edit_xml(inner / "ota.xml", "app.bin", file_size=len(app), orig_size=len(app), checksum=zlib.crc32(app))
    paths.fwkit("pack", inner, temp)
    stored = firmware.xz_chunks(firmware.fix_aota_crc(temp.read_bytes()))
    (outer / "parts/TEMP.bin.part").write_bytes(stored)
    # stock: TEMP.bin's file_size, orig_size and checksum all describe the stored (compressed) bytes
    _edit_xml(outer / "ota.xml", "TEMP.bin", file_size=len(stored), orig_size=len(stored), checksum=zlib.crc32(stored))
    if version_code is not None:
        _edit_xml(outer / "ota.xml", version_code=version_code)
    if empty_res_e:
        res_e = EMPTY_SDFS
    if res_e is not None:
        # 32 KiB chunks as the stock's resources: the resource installer's XZ input buffer is 64 KiB ("XzDecode error!
        # in_bufsize 0x10000 < ..." for one 2 MiB chunk, docs/recon.md "figOS firmware, one image")
        stored = firmware.xz_chunks(res_e, 0x8000)
        (outer / "parts/res_e.bin.part").write_bytes(stored)
        xml = (outer / "ota.xml").read_text()
        block = re.search(r"<partition>(?:(?!</partition>).)*<file_name>res_e\.bin</file_name>.*?</partition>", xml, re.S)
        version = firmware.res_version(app, firmware.RES_E_ID)
        if version == int(re.search(r"<version>([^<]*)</version>", block.group()).group(1), 0):
            raise ValueError("app.bin expects the stock res_e version, so the watch would skip this res_e: "
                             "patch it with empty_res_e or res_e_version")
        # the raw size and CRC: the stock describes resource partitions by their unpacked bytes
        _edit_xml(outer / "ota.xml", "res_e.bin", file_size=len(stored), orig_size=len(res_e),
                  checksum=zlib.crc32(res_e), version=version)
    if temp_only:  # what `cmf-watch-utils emu ota` sends: entries ota.xml + TEMP.bin, no AGPS trailer
        hdr = bytearray((outer / "hdr.bin").read_bytes())
        if hdr[0x220:0x228] != b"TEMP.bin":
            raise ValueError("TEMP.bin is not the first AOTA entry after ota.xml")
        struct.pack_into("<I", hdr, 0x0C, 2)
        (outer / "hdr.bin").write_bytes(hdr)
        xml = outer / "ota.xml"
        xml.write_bytes(firmware.ota_xml_only(xml.read_bytes().decode(), "TEMP.bin").encode())
        (outer / "agps.bin").unlink()
    paths.fwkit("pack", outer, out)
    out.write_bytes(firmware.fix_aota_crc(out.read_bytes()))
    return out


def cmd_nor(args):
    data = firmware.stage_nor(args.nor.read_bytes(), args.app.read_bytes())
    with args.output.open("xb") as out:
        out.write(data)


SLOT_RANGE = ("slot must be 0..127 (8..15 from stub 8; 16..23 from stub 26 on a Watch 3 Pro, 29 on a Watch Pro 2; "
              "24..127 from stub 71 on a Watch 3 Pro)")


def slot_arg(text):
    if text.upper() == "L":
        return install.LOADER_SLOT
    if not text.isdigit() or int(text) >= install.SLOTS_MAX:
        raise argparse.ArgumentTypeError(SLOT_RANGE + " or L")
    return int(text)


def app_slot_arg(text):
    if not text.isdigit() or int(text) >= install.SLOTS_MAX:
        raise argparse.ArgumentTypeError(SLOT_RANGE)
    return int(text)


def slot_name(slot):
    return "L" if slot == install.LOADER_SLOT else str(slot)


SESSIONS = Path(os.environ.get("WP2APPS_SESSIONS") or Path.home() / ".cache/wp2apps/sessions.json")


def cached_key(target: str) -> bytes | None:
    try:
        return bytes.fromhex(json.loads(SESSIONS.read_text())[target])
    except (OSError, ValueError, KeyError):
        return None


def cache_key(target: str, key: bytes) -> None:
    # the session key is personal data (AGENTS.md): user-only file outside the repository
    try:
        known = json.loads(SESSIONS.read_text())
    except (OSError, ValueError):
        known = {}
    known[target] = key.hex()
    SESSIONS.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(SESSIONS, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as out:
        json.dump(known, out)


async def with_watch(args, action, resume: bool = False):
    """resume: reuse the cached session key of this watch (send, listen), so a running app sees no bind popup."""
    transport = blegatt.gatt_over_ble(args.address) if args.address else h4.gatt_over_h4(args.hci_port)
    target = f"ble:{args.address}" if args.address else f"hci:{args.hci_port}"
    async with transport as gatt:
        session = link.Session()
        await session.handshake(gatt, key=cached_key(target) if resume else None)
        if resume:
            cache_key(target, session.key)
        return await action(session)


def cmd_install(args):
    data = args.package.read_bytes()
    package.parse(data)  # Reject bundles and damaged packages before the BLE handshake.
    slot = asyncio.run(with_watch(args, lambda s: install.install(s, data, args.slot)))
    print(json.dumps({"installed": slot_name(slot)}))


# the cell's resting voltage at 0, 10, .. 100 %: every tenth entry of the stock's table (app.bin 1.0.0.73 + 0x1FFE16)
CELL_MV = (3390, 3641, 3700, 3740, 3775, 3830, 3900, 4000, 4102, 4215, 4312)


def battery_percent(mv: float) -> float:
    if mv >= CELL_MV[-1]:
        return 100.0
    i = max(0, sum(v <= mv for v in CELL_MV) - 1)
    return max(0.0, 10 * (i + (mv - CELL_MV[i]) / (CELL_MV[i + 1] - CELL_MV[i])))


def cmd_battery(args):
    async def read():
        transport = blegatt.gatt_over_ble(args.address) if args.address else h4.gatt_over_h4(args.hci_port)
        async with transport as gatt:
            session = link.Session()
            await session.attach(gatt)  # no key exchange, so no "Paired" popup and no lit screen
            values = []
            for _ in range(5):
                reply = await session.at("AT GETBATLV")
                if not (found := re.search(rb"GETBATLV:(\d+)mv", reply)):
                    raise ValueError(f"unexpected battery reply {reply!r}")
                values.append(int(found[1]))
                await asyncio.sleep(0.5)
            return statistics.median(values)
    now, mv = time.time(), asyncio.run(read())
    result = {"mv": mv, "percent": round(battery_percent(mv), 1)}
    if args.log:
        with args.log.open("a+") as log:
            log.write(f"{now:.0f},{mv}\n")
            log.seek(0)
            t0, mv0 = map(float, log.readline().split(","))
        hours = (now - t0) / 3600
        if hours >= 1:
            result |= {"hours": round(hours, 1),
                       "percent_per_hour": round((battery_percent(mv0) - battery_percent(mv)) / hours, 2)}
    print(json.dumps(result))


def cmd_push(args):
    if args.blob is not None:
        kind, data = install.PUSH_BLOB, bytes.fromhex(args.blob)
    elif args.title is not None:
        kind, data = install.PUSH_WIDGET, install.widget_record(args.title, args.value)
    else:
        kind, data = install.PUSH_WIDGET, b""
    asyncio.run(with_watch(args, lambda s: install.push(s, args.slot, kind, data)))
    print(json.dumps({"pushed": slot_name(args.slot), "kind": ("widget", "blob")[kind], "bytes": len(data)}))


def column_arg(text: str):
    """caption:icon:value, split from the right (a caption may be 23:00), icon an index or empty for none"""
    parts = text.rsplit(":", 2)
    if len(parts) != 3 or not (parts[1] == "" or parts[1].isdigit()):
        raise argparse.ArgumentTypeError(f"{text!r} is not caption:icon:value")
    return parts[0], int(parts[1]) if parts[1] else None, parts[2]


def cmd_widget(args):
    data = install.columns_record(args.columns)

    async def run(s):
        if (await install.stub(s)).version < install.STUB_V2:
            raise ValueError(f"columns cards need stub {install.STUB_V2}")
        await install.push(s, args.slot, install.PUSH_WIDGET, data)
    asyncio.run(with_watch(args, run))
    print(json.dumps({"pushed": slot_name(args.slot), "template": "columns", "bytes": len(data)}))


def cmd_remove(args):
    asyncio.run(with_watch(args, lambda s: install.remove(s, args.slot)))
    print(json.dumps({"removed": slot_name(args.slot)}))


def cmd_volume(args):
    print(json.dumps({"state": asyncio.run(with_watch(args, install.volume))}))
def cmd_icons(args):
    if args.action == "pack":
        entries = icons.from_dir(args.folder)
        data = icons.build(entries)
        args.output.write_bytes(data)
        print(json.dumps({"icons": len(entries), "bytes": len(data)}))
        return

    async def run(s):
        if args.action == "install":
            await icons.install(s, args.pack.read_bytes())
            return {"installed": "icons"}
        if args.action == "remove":
            await icons.remove(s)
            return {"removed": "icons"}
        return {"seen": await icons.seen(s)}
    print(json.dumps(asyncio.run(with_watch(args, run))))


def cmd_ppg(args):
    if args.action == "report":
        print(json.dumps(rri.report(args.file.read_bytes()), indent=2))
        return
    if not (args.address or args.hci_port):
        raise ValueError("needs --address or --hci-port")
    if args.action == "pull":
        if not args.file:
            raise ValueError("pull needs a FILE")
        async def pull(s):
            return await install.ppg(s, install.PPG_CUT), await install.ppg_file(s)
        with args.file.open("xb") as out:
            status, data = asyncio.run(with_watch(args, pull))
            out.write(data)
        print(json.dumps({"bytes": len(data), "clock_error": status["clock_error"]}))
        return
    if args.action == "day":
        async def day(s):
            status = await install.ppg(s, install.PPG_STATUS)
            return install.day(await install.ppg_read(s, install.PPG_DAY), status["clock_error"])
        print(json.dumps(asyncio.run(with_watch(args, day))))
        return
    op = {"status": install.PPG_STATUS, "hold": install.PPG_HOLD, "release": install.PPG_RELEASE,
          "clear": install.PPG_CLEAR}[args.action]
    print(json.dumps(asyncio.run(with_watch(args, lambda s: install.ppg(s, op)))))


def cmd_list(args):
    async def both(s):
        stub = await install.stub(s)
        return stub, await install.listing(s, install.slots(stub))

    stub, found = asyncio.run(with_watch(args, both))
    print(json.dumps({"stub": {"version": stub.version, "abi_minor": stub.abi_minor,
                               "model": install.MODEL_NAMES[stub.model]}, "slots": {slot_name(n): {"name": h.name, "version": h.version, "kind": h.kind,
                                               "abi_minor": h.abi_minor, "icon": h.icon}
                                for n, h in found.items()}}))


def cmd_send(args):
    data = bytes.fromhex(args.data) if args.hex else args.data.encode()
    asyncio.run(with_watch(args, lambda s: channel.send(s, data, args.slot, args.wait), resume=True))
    print(json.dumps({"sent": len(data)}))


def cmd_play(args):
    from . import play
    samples = play.pcm16k(args.file, args.start, args.seconds)
    title = args.title or args.file.stem
    print(json.dumps({"file": args.file.name, "seconds": round(len(samples) / play.RATE, 1)}), flush=True)
    result = asyncio.run(with_watch(args, lambda s: play.play(s, samples, title, args.volume), resume=True))
    print(json.dumps(result))


def cmd_listen(args):
    async def listen(s):
        state = await channel.ping(s)
        print(json.dumps({"running": slot_name(state.running_slot) if state.running_slot != 0xFF else None,
                          "abi_1_1": bool(state.flags & 1), "paused": bool(state.flags & 2)}), flush=True)
        loop = asyncio.get_running_loop()
        end = None if args.seconds is None else loop.time() + args.seconds
        count = 0
        while args.count is None or count < args.count:
            left = None if end is None else end - loop.time()
            if left is not None and left <= 0:
                break
            try:
                m = await channel.recv(s, 5.0 if left is None else min(left, 5.0))
            except TimeoutError:
                continue
            if args.slot not in (channel.ANY, m.slot):
                continue
            count += 1
            print(json.dumps({"seq": m.seq, "slot": m.slot, "data": m.data.hex(), "text": channel.text(m.data)}),
                  flush=True)

    asyncio.run(with_watch(args, listen, resume=True))


def cmd_chat(args):
    """Lines typed here go to the running app; what it sends back is printed (api-demo shows both in its log)."""
    async def chat(s):
        loop, lines = asyncio.get_running_loop(), asyncio.Queue()
        loop.add_reader(sys.stdin, lambda: lines.put_nowait(sys.stdin.readline()))
        print("chat: type a line and Enter; Ctrl-C ends", flush=True)
        while True:
            while not lines.empty():
                line = lines.get_nowait()
                if line == "":  # EOF
                    return
                if line.strip():
                    await channel.send(s, line.rstrip("\n").encode(), args.slot, 5.0)
            try:
                m = await channel.recv(s, 0.3)
            except TimeoutError:
                continue
            if args.slot in (channel.ANY, m.slot):
                print(f"< {channel.text(m.data)}", flush=True)

    try:
        asyncio.run(with_watch(args, chat, resume=True))
    except KeyboardInterrupt:
        pass


def cmd_herdr(args):
    from . import herdr
    return herdr.main(args)


def cmd_bridge(args):
    from . import bridge
    if not (args.address or args.hci_port):
        raise ValueError("give --address (watch) or --hci-port (emulator)")
    print(json.dumps({"listening": args.port}), flush=True)
    asyncio.run(bridge.serve(args.port, args.address, args.hci_port))


def cmd_cards(args):
    from . import cards

    if args.action == "set":  # a bad spec fails here, before the watch is touched
        new = cards.Cards(args.wrap, tuple(cards.parse_card(c) for c in args.card))
        cards.encode_set(new, cards.WP3 if args.model == "wp3" else cards.WP2)

    async def run(s):
        nonlocal new
        # the param's width is the model's: from --model, else the stub's INFO (a Watch Pro 2 without a stub when none
        # answers: stock firmware stays silent)
        if args.model:
            wire = cards.WP3 if args.model == "wp3" else cards.WP2
        else:
            try:
                wire = cards.WIRES.get((await asyncio.wait_for(install.stub(s), 10)).model, cards.WP2)
            except (TimeoutError, ValueError):
                wire = cards.WP2
        if args.action == "get":
            return await cards.get(s, wire)
        if args.action == "pages":
            if wire is cards.WP3 and (await asyncio.wait_for(install.stub(s), 10)).version >= cards.PAGE_LIST_STUB:
                return await cards.stub_pages(s, args.slots)
            new = cards.with_pages(await cards.get(s, wire), args.slots, wire)
        elif args.action != "set":
            new = cards.with_apps(await cards.get(s, wire), wire)
        await cards.put(s, new, wire)
        return await cards.get(s, wire)

    out = asyncio.run(with_watch(args, run))
    print(json.dumps({"pages": out} if isinstance(out, list) else cards.to_json(out)))


def cmd_scan(args):
    found = asyncio.run(blegatt.scan(args.timeout))
    print(json.dumps({"devices": [
        {"name": name, "rssi": rssi, "address": address if args.show_address else "<redacted>"}
        for name, rssi, address in found]}))


def parser():
    top = argparse.ArgumentParser(prog="wp2apps")
    commands = top.add_subparsers(dest="command", required=True)
    pack = commands.add_parser("pack", help="Wrap a raw app image in a WP2 app package")
    pack.add_argument("image", type=Path)
    pack.add_argument("--name", help="(not for wasm: a figOS app is named by its manifest's id)")
    pack.add_argument("--version", type=int, required=True)
    pack.add_argument("--output", type=Path, required=True)
    pack.add_argument("--elf", type=Path, help="Linked ELF: entry/length check and relocation table (not for wasm)")
    pack.add_argument("--kind", choices=("app", "loader", "wasm"), default="app",
                      help="wasm: a figOS app, the image its .wasm module (docs/figos-apps.md)")
    pack.add_argument("--model", choices=tuple(package.LOADER_MODELS), default="wp2",
                      help="the watch a loader is built for (header byte 0x38); apps run on every model")
    pack.add_argument("--widget-icons", type=Path, metavar="DIR",
                      help="40x40 RGBA PNGs, file name order = icon index (docs/app-icons.md)")
    pack.add_argument("--settings", type=Path, metavar="HTML", help="UTF-8 settings page for --bundle-output")
    pack.add_argument("--bundle-output", type=Path, metavar="FILE",
                      help="Also write a companion sideload bundle with --settings (native apps only)")
    pack.set_defaults(handler=cmd_pack)
    info = commands.add_parser("info", help="Validate a package and print its header")
    info.add_argument("package", type=Path)
    info.set_defaults(handler=cmd_info)
    order = commands.add_parser("order", help="Loader package with this Apps menu order (docs/app-order.md); "
                                "install it like any loader")
    order.add_argument("loader", type=Path)
    order.add_argument("names", nargs="*", help="package names, first row first; empty: slot order")
    order.add_argument("--output", type=Path, required=True)
    order.set_defaults(handler=cmd_order)
    fw = commands.add_parser("firmware", help="Patch the stock app.bin (heap reservation, stub, motor strength, weak vibration level)")
    fw.add_argument("--stub", type=Path)
    fw.add_argument("--model", choices=("wp2", "wp3"), default="wp2",
                    help="wp3: Watch 3 Pro 1.0.1.77, only the boot watch face guard stub (firmwares/fmc/wp3-stub)")
    fw.add_argument("--motor", type=int, default=1000, metavar="PERMILLE",
                    help="stock vibrations at this share of their strength (default 1000: stock)")
    fw.add_argument("--weak", type=int, default=350, metavar="PERMILLE",
                    help="a fourth vibration level in Settings at this share (default 350; 0: none)")
    fw.add_argument("--motor-only", action="store_true",
                    help="only the motor patch: no heap reservation, no stub, no label, stock app.bin size")
    fw.add_argument("--label", default="fmc", metavar="NAME",
                    help="Settings > About shows '<version>-NAME' (default fmc; AT GETVERSION and every other "
                         "version stay stock)")
    fw.add_argument("--no-label", action="store_true", help="keep the stock About page")
    fw.add_argument("--output", type=Path, required=True)
    fw.set_defaults(handler=cmd_firmware)
    bld = commands.add_parser("build", help="Build a firmware from its folder (firmwares/<name>/firmware.toml, "
                              "docs/firmwares.md): stub crates, patched app.bin per model")
    bld.add_argument("folder", type=Path)
    bld.add_argument("--ota", action="store_true", help="also the full firmware image per model, fw-<model>.bin")
    bld.add_argument("--version-code", type=lambda v: int(v, 0), metavar="N",
                     help="with --ota: ota.xml version_code (stock 0x10000)")
    bld.set_defaults(handler=cmd_build)
    ota = commands.add_parser("ota-image", help="Full stock firmware image carrying a patched app.bin")
    ota.add_argument("--app", type=Path, required=True)
    ota.add_argument("--model", choices=("wp2", "wp3"), default="wp2", help="wp3: Watch 3 Pro 1.0.1.77")
    ota.add_argument("--output", type=Path, required=True)
    ota.add_argument("--version-code", type=lambda v: int(v, 0), metavar="N",
                     help="ota.xml version_code (stock 0x10000)")
    ota.add_argument("--empty-res-e", action="store_true",
                     help="res_e (the Exercise videos, /NAND:E) as an empty SDFS: the watch rewrites it (Cinder)")
    ota.add_argument("--temp-only", action="store_true",
                     help="only TEMP.bin (app + sdfs), no resources or AGPS trailer: the emulator's OTA transport")
    ota.set_defaults(handler=cmd_ota_image)
    nor = commands.add_parser("nor", help="Put a patched app.bin into a NOR image")
    nor.add_argument("nor", type=Path)
    nor.add_argument("--app", type=Path, required=True)
    nor.add_argument("--output", type=Path, required=True)
    nor.set_defaults(handler=cmd_nor)
    for name, handler, help_ in (("install", cmd_install, "Install a package over BLE"),
                                 ("remove", cmd_remove, "Delete a slot and its app data"),
                                 ("list", cmd_list, "List installed packages"),
                                 ("battery", cmd_battery, "The cell's voltage and charge; with --log also the drain "
                                  "per hour (docs/battery.md)"),
                                 ("send", cmd_send, "Send one message to the running app (ABI 1.1)"),
                                 ("listen", cmd_listen, "Print the running app's messages as JSON lines"),
                                 ("play", cmd_play, "Stream an audio file to the Speaker app (16 kHz IMA ADPCM)"),
                                 ("chat", cmd_chat, "Type lines to the running app, print what it sends back"),
                                 ("push", cmd_push, "Set an app's widget text or start blob while it does not run "
                                  "(stub 8, docs/widget-push.md); no --title/--blob clears the widget")):
        sub = commands.add_parser(name, help=help_)
        if name == "install":
            sub.add_argument("package", type=Path)
            sub.add_argument("--slot", type=slot_arg)
        if name == "battery":
            sub.add_argument("--log", type=Path, help="append to this file, one file per measured mode")
        if name == "remove":
            sub.add_argument("--slot", type=slot_arg, required=True)
        if name == "push":
            sub.add_argument("--slot", type=app_slot_arg, required=True)
            what = sub.add_mutually_exclusive_group()
            what.add_argument("--title", help="widget title (<= 23 bytes); --value is the text below it")
            what.add_argument("--blob", metavar="HEX", help="start blob (<= 128 bytes); empty string removes it")
            sub.add_argument("--value", default="", help="widget value (<= 39 bytes, \\n for a second line)")
        if name in ("send", "listen", "chat"):
            sub.add_argument("--slot", type=app_slot_arg, default=channel.ANY,
                             help="only this app slot (default: whatever runs)")
        if name == "send":
            sub.add_argument("data")
            sub.add_argument("--hex", action="store_true", help="DATA is hex, not UTF-8 text")
            sub.add_argument("--wait", type=float, default=10.0, help="seconds to retry a full or paused inbox")
        if name == "play":
            sub.add_argument("file", type=Path, help="any file macOS plays (MP3, M4A, WAV, AIFF, FLAC)")
            sub.add_argument("--title", help="shown on the watch (default: the file name)")
            sub.add_argument("--volume", type=int, help="0..100 percent (default: the app's 70)")
            sub.add_argument("--start", type=float, default=0.0, help="seconds into the file")
            sub.add_argument("--seconds", type=float, help="how much to play (default: all)")
        if name == "listen":
            sub.add_argument("--count", type=int)
            sub.add_argument("--seconds", type=float)
        where = sub.add_mutually_exclusive_group(required=True)
        where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
        where.add_argument("--address", help="BLE address (CoreBluetooth UUID on macOS) of a real watch")
        sub.set_defaults(handler=handler)
    herdr = commands.add_parser("herdr", help="Daemon for the herdr-agents app (docs/herdr-agents.md)")
    where = herdr.add_mutually_exclusive_group(required=True)
    where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
    where.add_argument("--address", help="BLE address (CoreBluetooth UUID on macOS) of a real watch")
    where.add_argument("--sim", type=int, metavar="PORT", help="app in the host simulator (scripts/sim --tcp PORT)")
    herdr.add_argument("--herdr", default="herdr", help="herdr executable")
    herdr.add_argument("--period", type=float, default=1.0, help="seconds between `herdr agent list` polls")
    herdr.add_argument("-v", "--verbose", action="store_true", help="log what is sent, titles included")
    herdr.add_argument("--chat", action="store_true",
                       help="also a chat: typed lines go to the running app, its other messages are printed")
    herdr.set_defaults(handler=cmd_herdr)
    br = commands.add_parser("bridge", help="TCP hex-line bridge to the running app over the K channel "
                                           "(docs/abi-1.4.md)")
    br.add_argument("--port", type=int, default=7700)
    where = br.add_mutually_exclusive_group()
    where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
    where.add_argument("--address", help="BLE address of a real watch")
    br.set_defaults(handler=cmd_bridge)
    cards_cmd = commands.add_parser("cards", help="The cards left of the watch face (stock 0x906D, docs/recon.md "
                                                  "\"Widget cards\"); set and add-apps write to the watch")
    actions = cards_cmd.add_subparsers(dest="action", required=True)
    for name, help_ in (("get", "Print the card list"),
                        ("set", "Replace the list: view:ID (a stock view) or widgets:ID[/PARAM],... (up to 4)"),
                        ("add-apps", "Append a card with the stub's Apps widget (0x40, 0x18 on a Watch 3 Pro) unless one has it"),
                        ("pages", "The apps' pages next to the face, nearest first, by slot (several from stub 69 on a "
                                  "Watch 3 Pro, kept apart from the 8 cards from stub 70); none removes them all; the "
                                  "other cards stay")):
        sub = actions.add_parser(name, help=help_)
        if name == "pages":
            sub.add_argument("slots", nargs="*", type=int, help="app slots, the page next to the face first")
        if name == "set":
            sub.add_argument("card", nargs="*", help="up to 8 cards, in page order")
            sub.add_argument("--wrap", action="store_true", help="the pages wrap around")
        sub.add_argument("--model", choices=("wp2", "wp3"),
                         help="the card encoding (widget params are u16 on a Watch 3 Pro); default: the stub's model")
        where = sub.add_mutually_exclusive_group(required=True)
        where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
        where.add_argument("--address", help="BLE address (CoreBluetooth UUID on macOS) of a real watch")
        sub.set_defaults(handler=cmd_cards)
    widget = commands.add_parser("widget", help="An app's widget card (stub 10 templates, docs/widget-push.md)")
    actions = widget.add_subparsers(dest="action", required=True)
    sub = actions.add_parser("set", help="PUSH a columns card while the app does not run")
    sub.add_argument("slot", type=app_slot_arg)
    sub.add_argument("--columns", type=column_arg, nargs="+", required=True, metavar="CAPTION:ICON:VALUE",
                     help="1..4 columns, e.g. 'Now:0:-3°' '23:00:1:-4°'; an empty ICON shows none")
    where = sub.add_mutually_exclusive_group(required=True)
    where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
    where.add_argument("--address", help="BLE address (CoreBluetooth UUID on macOS) of a real watch")
    sub.set_defaults(handler=cmd_widget)
    ppg = commands.add_parser("ppg", help="Sensor recorder: raw heart rate sensor and accelerometer samples "
                              "(docs/recon-health.md); the file is personal data")
    ppg.add_argument("action", choices=("status", "pull", "clear", "report", "hold", "release", "day"),
                     help="clear deletes what pull got; hold keeps the sensor on until release; day: the "
                     "watch's own sleep and stress of today")
    ppg.add_argument("file", type=Path, nargs="?", help="pull writes it, report reads it")
    where = ppg.add_mutually_exclusive_group()
    where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
    where.add_argument("--address", help="BLE address (CoreBluetooth UUID on macOS) of a real watch")
    ppg.set_defaults(handler=cmd_ppg)
    vol = commands.add_parser("volume", help="State of /NAND2:, the apps' volume in res_e (Ember, Cinder)")
    where = vol.add_mutually_exclusive_group(required=True)
    where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
    where.add_argument("--address", help="BLE address (CoreBluetooth UUID on macOS) of a real watch")
    vol.set_defaults(handler=cmd_volume)
    icons_cmd = commands.add_parser("icons", help="Notification icon pack (stub 67, Watch 3 Pro, docs/notifications.md)")
    actions = icons_cmd.add_subparsers(dest="action", required=True)
    sub = actions.add_parser("pack", help="Build a pack from <app id>.png files (names from names.txt)")
    sub.add_argument("folder", type=Path)
    sub.add_argument("--output", type=Path, required=True)
    sub.set_defaults(handler=cmd_icons)
    for name, help_ in (("install", "Install a pack over BLE; the next popup shows it"),
                        ("remove", "Delete the pack: the stock icons again"),
                        ("seen", "The app ids the watch has had notifications from (personal data)")):
        sub = actions.add_parser(name, help=help_)
        if name == "install":
            sub.add_argument("pack", type=Path)
        where = sub.add_mutually_exclusive_group(required=True)
        where.add_argument("--hci-port", type=int, help="netsimd H4 TCP port (emulator)")
        where.add_argument("--address", help="BLE address (CoreBluetooth UUID on macOS) of a real watch")
        sub.set_defaults(handler=cmd_icons)
    scan = commands.add_parser("scan", help="List nearby CMF watches (read-only; address redacted by default)")
    scan.add_argument("--timeout", type=float, default=5.0)
    scan.add_argument("--show-address", action="store_true")
    scan.set_defaults(handler=cmd_scan)
    return top


def main(argv=None):
    args = parser().parse_args(argv)
    try:
        return args.handler(args) or 0
    except channel.NoApp as error:
        print(f"Error: {error}", file=sys.stderr)
        return 1
    except (OSError, ValueError, RuntimeError, ConnectionError, BleakError, struct.error) as error:
        print(f"Error: {error or type(error).__name__}", file=sys.stderr)
        return 1
    except KeyError as error:
        print(f"Error: missing {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
