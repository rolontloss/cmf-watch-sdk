"""A fake iPhone for the emulator: connects to the watch over netsim, pairs, serves ANCS and plays a script.

usage: ancs_phone.py HCI_PORT SCRIPT.json LOG
Script: list of steps, run once the watch has subscribed to Notification Source and Data Source:
  {"wait": seconds}
  {"notify": {"uid": 1, "category": 4, "flags": 2, "app": "com.apple.mobilemail", "name": "Mail",
              "title": "...", "subtitle": "...", "message": "...", "date": "20261222T091500",
              "positive": "Mark as Read", "negative": "Clear"}}
  {"modify": uid}   {"remove": uid}
Every Control Point write is logged (decoded) to LOG. Synthetic content only.
"""
import asyncio
import json
import struct
import sys
import time

from bumble.core import AdvertisingData
from bumble.device import Device
from bumble.gatt import Characteristic, CharacteristicValue, Service
from bumble.hci import Address
from bumble.pairing import PairingConfig, PairingDelegate
from bumble.transport import open_transport

ANCS = "7905F431-B5CE-4E99-A40F-4B1E122D00D0"
NS = "9FBF120D-6301-42D9-8C58-25E699A21DBD"
CP = "69D1D8F3-45E1-49A8-9821-9BBDFDAAD9D9"
DS = "22EAC6E9-24D6-4BB5-BE44-B36ACE7C7BFB"

PORT, SCRIPT, LOG = int(sys.argv[1]), sys.argv[2], sys.argv[3]
notes: dict[int, dict] = {}
log_file = open(LOG, "a", buffering=1)


def log(*a):
    print(f"{time.strftime('%H:%M:%S')}", *a, file=log_file)


def attr(aid, value: bytes, limit=None):
    if limit is not None:
        value = value[:limit]
    return struct.pack("<BH", aid, len(value)) + value


def note_attrs(n):
    return {0: n.get("app", "").encode(), 1: n.get("title", "").encode(), 2: n.get("subtitle", "").encode(),
            3: n.get("message", "").encode(), 4: str(len(n.get("message", "").encode())).encode(),
            5: (time.strftime("%Y%m%dT%H%M%S", time.gmtime()) if n.get("date", "now") == "now" else n["date"]).encode(), 6: n.get("positive", "").encode(),
            7: n.get("negative", "").encode()}


async def main():
    steps = json.load(open(SCRIPT))
    async with await open_transport(f"tcp-client:127.0.0.1:{PORT}") as (source, sink):
        device = Device.with_hci("iPhone", Address("F0:11:22:33:44:55"), source, sink)
        device.pairing_config_factory = lambda c: PairingConfig(
            sc=True, mitm=False, bonding=True,
            delegate=PairingDelegate(io_capability=PairingDelegate.IoCapability.NO_OUTPUT_NO_INPUT))
        subscribed = set()
        conn_box = {}

        def reply(chunks: bytes):
            async def send():
                c = conn_box["c"]
                mtu = c.att_mtu if hasattr(c, "att_mtu") else 23
                for i in range(0, len(chunks), mtu - 3):
                    await device.notify_subscriber(c, ds, chunks[i:i + mtu - 3])
            asyncio.get_event_loop().create_task(send())

        def on_cp(connection, value: bytes):
            cmd = value[0] if value else -1
            if cmd == 0:
                uid = struct.unpack_from("<I", value, 1)[0]
                i, want = 5, []
                while i < len(value):
                    aid = value[i]; i += 1
                    lim = None
                    if aid in (1, 2, 3):
                        lim = struct.unpack_from("<H", value, i)[0]; i += 2
                    want.append((aid, lim))
                log("CP GetNotificationAttributes uid", uid, "attrs", want)
                n = notes.get(uid)
                if n is None:
                    return
                a = note_attrs(n)
                reply(bytes([0]) + struct.pack("<I", uid) + b"".join(attr(aid, a[aid], lim) for aid, lim in want if aid in a))
            elif cmd == 1:
                end = value.index(0, 1)
                app = value[1:end].decode()
                ids = list(value[end + 1:])
                log("CP GetAppAttributes", app, ids)
                name = next((n.get("name", "") for n in notes.values() if n.get("app") == app), "")
                reply(bytes([1]) + value[1:end + 1] + b"".join(attr(i, name.encode()) for i in ids if i == 0))
            elif cmd == 2:
                uid, action = struct.unpack_from("<IB", value, 1)
                log("CP PerformNotificationAction uid", uid, "action", "positive" if action == 0 else "negative")
            else:
                log("CP unknown", value.hex())

        ns = Characteristic(NS, Characteristic.Properties.NOTIFY, Characteristic.READABLE, b"")
        cp = Characteristic(CP, Characteristic.Properties.WRITE, Characteristic.WRITEABLE, CharacteristicValue(write=on_cp))
        ds = Characteristic(DS, Characteristic.Properties.NOTIFY, Characteristic.READABLE, b"")
        for ch, name in ((ns, "NS"), (ds, "DS")):
            ch.on("subscription", lambda conn, notify, indicate, name=name: (subscribed.add(name) if notify or indicate else subscribed.discard(name), log("subscription", name, notify)))
        device.add_service(Service(ANCS, [ns, cp, ds]))
        # Apple Media Service: a real iPhone serves it too, and the watch's discovery wants it
        P = Characteristic.Properties
        device.add_service(Service("89D3502B-0F36-433A-8EF4-C502AD55F8DC", [
            Characteristic("9B3C81D8-57B1-4A8A-B8DF-0E56F7CA51C2", P.NOTIFY | P.WRITE, Characteristic.WRITEABLE, CharacteristicValue(write=lambda c, v: log("AMS remote command", v.hex()))),
            Characteristic("2F7CABCE-808D-411F-9A0C-BB92BA96C102", P.NOTIFY | P.WRITE | P.WRITE_WITHOUT_RESPONSE, Characteristic.WRITEABLE, CharacteristicValue(write=lambda c, v: log("AMS entity update", v.hex()))),
            Characteristic("C6B2F38C-23AB-46D8-A6AB-A3A870BBD5D7", P.READ | P.WRITE, Characteristic.READABLE | Characteristic.WRITEABLE, b""),
        ]))
        await device.power_on()

        found = asyncio.get_event_loop().create_future()

        def on_adv(adv):
            name = adv.data.get(AdvertisingData.COMPLETE_LOCAL_NAME) or adv.data.get(AdvertisingData.SHORTENED_LOCAL_NAME) or ""
            if isinstance(name, bytes):
                name = name.decode(errors="replace")
            if "cmf" in name.lower() and not found.done():
                log("found", name, adv.address)
                found.set_result(adv.address)
        device.on("advertisement", on_adv)
        await device.start_scanning()
        address = await asyncio.wait_for(found, 60)
        await device.stop_scanning()
        connection = await device.connect(address)
        conn_box["c"] = connection
        log("connected")
        connection.on("disconnection", lambda reason: log("disconnected", reason))
        try:
            await connection.pair()
            log("paired")
        except Exception as e:
            log("pair failed", type(e).__name__, e)
        for _ in range(300):
            if {"NS", "DS"} <= subscribed:
                break
            await asyncio.sleep(1)
        log("subscribed", sorted(subscribed))
        for step in steps:
            if "wait" in step:
                await asyncio.sleep(step["wait"])
            elif "notify" in step:
                n = step["notify"]; notes[n["uid"]] = n
                await device.notify_subscriber(connection, ns, struct.pack("<BBBBI", 0, n.get("flags", 0), n.get("category", 0), 1, n["uid"]))
                log("NS added", n["uid"])
            elif "modify" in step:
                n = notes[step["modify"]]
                await device.notify_subscriber(connection, ns, struct.pack("<BBBBI", 1, n.get("flags", 0), n.get("category", 0), 1, n["uid"]))
            elif "remove" in step:
                n = notes.pop(step["remove"], {"category": 0})
                await device.notify_subscriber(connection, ns, struct.pack("<BBBBI", 2, 0, n.get("category", 0), 0, step["remove"]))
                log("NS removed", step["remove"])
        log("script done")
        await asyncio.sleep(3600)


asyncio.run(main())
